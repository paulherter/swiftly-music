//! The PCM stream between the decoder thread and the sink: one lock-free sample ring plus a ring of
//! markers that say where an item (or a format) starts. The reader side ([`PcmReader`]) is what a
//! platform sink pulls from.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};

use rtrb::{Consumer, Producer, RingBuffer};

use swiftly_queue::equalizer::{EQ_BANDS, EqGains};

use crate::Notice;
use crate::eq::Equalizer;

/// Native format of the samples. Samples are always interleaved `f32`; `bits` is the bit depth of
/// the source file (0 when unknown), for sinks that want to open the device at the file's depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
}

/// What a pull found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullStatus {
    /// `frames > 0`.
    Data,
    /// The engine is paused: nothing was taken from the ring.
    Paused,
    /// Playing, but the decoder has not delivered yet (network or a seek in progress).
    Buffering,
    /// Nothing is loaded, or the last item has ended.
    Idle,
}

/// Where a pulled block lies. `frames == 0` for every status but `Data`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PullInfo {
    pub frames: usize,
    pub format: PcmFormat,
    /// Flush generation: bumped by every load, seek and stop. A sink drops queued blocks of an older one.
    pub track_epoch: u64,
    /// Running number of the item (grows by one for every item that starts).
    pub item: u64,
    /// Position in the item of the first frame of the block.
    pub start_frame: u64,
    pub status: PullStatus,
}

/// An owned block of interleaved samples.
#[derive(Debug, Clone, PartialEq)]
pub struct PcmChunk {
    pub samples: Vec<f32>,
    pub format: PcmFormat,
    pub track_epoch: u64,
    pub item: u64,
    pub start_frame: u64,
    pub status: PullStatus,
}

impl PcmChunk {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.format.channels.max(1))
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum MarkerKind {
    /// An item (or a new format inside an item) starts with the next sample.
    Start {
        epoch: u64,
        item: u64,
        format: PcmFormat,
        gain: f32,
        start_frame: u64,
        /// The engine went on with the prepared item by itself.
        advanced: bool,
        /// The item starts inside a crossfade: the samples that follow already hold the outgoing song
        /// scaled by (its gain / this gain), so the gain applies at once without a ramp.
        crossfade: bool,
    },
    /// The item before this point was the last one.
    End { epoch: u64 },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Marker {
    /// Samples written to the ring before this marker.
    pub at: u64,
    pub kind: MarkerKind,
}

/// The place of the reader inside its item.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub epoch: u64,
    pub frame: u64,
    pub rate: u32,
    /// Seconds of the item before that lie in front of this one as long as its end is still to be heard.
    pub before: Option<f64>,
}

impl Place {
    fn seconds(&self) -> f64 {
        self.frame as f64 / f64::from(self.rate.max(1))
    }
}

/// State shared by the engine, the decoder thread and the reader.
pub(crate) struct Shared {
    pub epoch: Arc<AtomicU64>,
    /// Bumped by `load` and `stop`: a read of the decoder thread that waits for the network ends.
    pub abort: Arc<AtomicU64>,
    pub playing: std::sync::atomic::AtomicBool,
    /// Gain (f32 bits) of the running item.
    pub gain: AtomicU32,
    /// Where the reader is.
    pub place: Mutex<Place>,
    /// Number of the item that is heard (0 before the first). After a change by itself it follows only once the sink has
    /// played what it still held of the item before.
    pub heard_item: AtomicU64,
    /// Items up to this number that the engine went on with by itself are not wanted any more: the reader skips them.
    pub dropped: AtomicU64,
    /// Number of the item a crossfade leads into (0: none on the way).
    pub fading_into: AtomicU64,
    /// Length of the fade into the prepared item in milliseconds (0 = gapless).
    pub crossfade_ms: AtomicU32,
    /// Bumped by every new equalizer curve.
    pub eq_version: AtomicU64,
    /// The equalizer curve in dB.
    pub eq_gains: Mutex<EqGains>,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            epoch: Arc::new(AtomicU64::new(0)),
            abort: Arc::new(AtomicU64::new(0)),
            playing: std::sync::atomic::AtomicBool::new(false),
            gain: AtomicU32::new(1.0f32.to_bits()),
            place: Mutex::new(Place {
                epoch: u64::MAX,
                frame: 0,
                rate: 1,
                before: None,
            }),
            heard_item: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            fading_into: AtomicU64::new(0),
            crossfade_ms: AtomicU32::new(0),
            eq_version: AtomicU64::new(0),
            eq_gains: Mutex::new([0.0; EQ_BANDS]),
        }
    }
    pub fn set_eq(&self, gains: EqGains) {
        *self.eq_gains.lock().unwrap_or_else(PoisonError::into_inner) = gains;
        self.eq_version.fetch_add(1, Ordering::AcqRel);
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }
    pub fn set_gain(&self, g: f32) {
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }
    fn place(&self) -> std::sync::MutexGuard<'_, Place> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Seconds into the item that is heard while the sink still holds `buffered` seconds, if the reader is in the current
    /// epoch.
    pub fn heard_s(&self, buffered: f64) -> Option<f64> {
        let place = *self.place();
        (place.epoch == self.epoch())
            .then(|| (place.before.unwrap_or(0.0) + place.seconds() - buffered).max(0.0))
    }
    /// Seconds until the item the reader is in is heard; 0 or less: it is.
    pub fn until_heard(&self, buffered: f64) -> f64 {
        buffered - self.place().seconds()
    }
    /// The item the reader is in is heard now.
    pub fn now_heard(&self, item: u64) {
        self.place().before = None;
        self.heard_item.store(item, Ordering::Release);
    }
}

/// Producer half, owned by the decoder thread.
pub(crate) struct PcmWriter {
    samples: Producer<f32>,
    markers: Producer<Marker>,
    written: u64,
}

impl PcmWriter {
    /// Less than `seconds` of sound are left for the reader.
    pub fn runs_dry(&self, format: PcmFormat, seconds: f64) -> bool {
        let held = self.samples.buffer().capacity() - self.samples.slots();
        (held as f64) < seconds * f64::from(format.rate) * f64::from(format.channels.max(1))
    }
    pub fn marker_space(&self) -> bool {
        self.markers.slots() > 1
    }
    /// The reader has come past every marker.
    pub fn all_told(&self) -> bool {
        self.markers.slots() == self.markers.buffer().capacity()
    }
    /// Pushes a marker at the current write position. The caller checked [`Self::marker_space`].
    pub fn marker(&mut self, kind: MarkerKind) {
        let _ = self.markers.push(Marker {
            at: self.written,
            kind,
        });
    }
    /// Writes as many of `data` as fit and returns how many.
    pub fn write(&mut self, data: &[f32]) -> usize {
        let n = data.len().min(self.samples.slots());
        if n == 0 {
            return 0;
        }
        if let Ok(mut chunk) = self.samples.write_chunk(n) {
            let (a, b) = chunk.as_mut_slices();
            let split = a.len();
            a.copy_from_slice(&data[..split]);
            b.copy_from_slice(&data[split..n]);
            chunk.commit_all();
            self.written += n as u64;
            n
        } else {
            0
        }
    }
}

struct Segment {
    epoch: u64,
    item: u64,
    format: PcmFormat,
    start_frame: u64,
    /// Frames of this segment handed out so far.
    frames: u64,
    /// The engine went on with this item by itself.
    advanced: bool,
}

struct ReaderCore {
    samples: Consumer<f32>,
    markers: Consumer<Marker>,
    read: u64,
    seg: Option<Segment>,
    applied_gain: f32,
    eq: Equalizer,
    eq_gains: EqGains,
    eq_seen: u64,
    flowing: bool,
    starved: bool,
    ended: bool,
    shared: Arc<Shared>,
    notices: Sender<Notice>,
}

/// The sink's end of the pipeline. Cheap to clone; only one thread pulls at a time (the lock is never
/// contended in normal use).
#[derive(Clone)]
pub struct PcmReader {
    core: Arc<Mutex<ReaderCore>>,
}

pub(crate) fn pipe(
    ring_samples: usize,
    shared: Arc<Shared>,
    notices: Sender<Notice>,
) -> (PcmWriter, PcmReader) {
    let (sp, sc) = RingBuffer::new(ring_samples.max(4096));
    let (mp, mc) = RingBuffer::new(64);
    let writer = PcmWriter {
        samples: sp,
        markers: mp,
        written: 0,
    };
    let core = ReaderCore {
        samples: sc,
        markers: mc,
        read: 0,
        seg: None,
        applied_gain: 1.0,
        eq: Equalizer::new(),
        eq_gains: [0.0; EQ_BANDS],
        eq_seen: 0,
        flowing: false,
        starved: false,
        ended: true,
        shared,
        notices,
    };
    (
        writer,
        PcmReader {
            core: Arc::new(Mutex::new(core)),
        },
    )
}

/// `pull` allocates room for this many channels.
const MAX_CHANNELS: usize = 8;

const IDLE_FORMAT: PcmFormat = PcmFormat {
    rate: 0,
    channels: 0,
    bits: 0,
};

impl PcmReader {
    /// The newest flush generation (bumped by every load, seek and stop), before any block of it was pulled.
    pub fn epoch(&self) -> u64 {
        self.core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shared
            .epoch()
    }

    /// Takes up to `max_frames` frames (never across an item or format boundary) into a new buffer.
    pub fn pull(&self, max_frames: usize) -> PcmChunk {
        let mut samples = vec![0.0; max_frames * MAX_CHANNELS];
        let info = self.pull_into(&mut samples, max_frames);
        samples.truncate(info.frames * usize::from(info.format.channels));
        PcmChunk {
            samples,
            format: info.format,
            track_epoch: info.track_epoch,
            item: info.item,
            start_frame: info.start_frame,
            status: info.status,
        }
    }

    /// Takes up to `max_frames` frames into `out` (which must hold `max_frames * channels` samples of
    /// the current format; a shorter `out` limits the frames). Never crosses an item or format boundary.
    pub fn pull_into(&self, out: &mut [f32], max_frames: usize) -> PullInfo {
        self.core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pull(out, max_frames)
    }
}

impl ReaderCore {
    fn info(&self, frames: usize, status: PullStatus) -> PullInfo {
        match &self.seg {
            Some(s) => PullInfo {
                frames,
                format: s.format,
                track_epoch: s.epoch,
                item: s.item,
                start_frame: s.start_frame + s.frames.saturating_sub(frames as u64),
                status,
            },
            None => PullInfo {
                frames: 0,
                format: IDLE_FORMAT,
                track_epoch: self.shared.epoch(),
                item: 0,
                start_frame: 0,
                status,
            },
        }
    }

    fn notice(&self, n: Notice) {
        let _ = self.notices.send(n);
    }

    fn drop_samples(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        if let Ok(chunk) = self.samples.read_chunk(n) {
            chunk.commit_all();
            self.read += n as u64;
        }
    }

    fn pull(&mut self, out: &mut [f32], max_frames: usize) -> PullInfo {
        let want = self.shared.epoch();
        // Stale segment (a seek or load happened): forget it, the data behind it is dropped below.
        if self.seg.as_ref().is_some_and(|s| s.epoch != want) {
            self.seg = None;
            self.flowing = false;
            self.eq.reset();
        }
        let dropped = self.shared.dropped.load(Ordering::Acquire);
        if self
            .seg
            .as_ref()
            .is_some_and(|s| s.advanced && s.item <= dropped)
        {
            self.seg = None;
        }
        loop {
            let avail = self.samples.slots();
            // Markers at the read position take effect now.
            match self.markers.peek().ok().copied() {
                Some(m) if m.at <= self.read => {
                    let _ = self.markers.pop();
                    match m.kind {
                        MarkerKind::Start { advanced, item, .. } if advanced && item <= dropped => {
                            self.seg = None;
                        }
                        MarkerKind::Start {
                            epoch,
                            item,
                            format,
                            gain,
                            start_frame,
                            advanced,
                            crossfade,
                        } if epoch == want => {
                            self.seg = Some(Segment {
                                epoch,
                                item,
                                format,
                                start_frame,
                                frames: 0,
                                advanced,
                            });
                            self.ended = false;
                            {
                                let mut place = self.shared.place();
                                let before = (advanced && place.epoch == epoch)
                                    .then(|| place.before.unwrap_or(0.0) + place.seconds());
                                *place = Place {
                                    epoch,
                                    frame: start_frame,
                                    rate: format.rate,
                                    before,
                                };
                            }
                            if advanced {
                                self.shared.set_gain(gain);
                                if crossfade {
                                    self.applied_gain = gain;
                                }
                                self.notice(Notice::Advanced { epoch, item });
                            } else {
                                self.shared.heard_item.store(item, Ordering::Release);
                                // A load or a seek: the gain applies at once, without a ramp, and the
                                // equalizer starts from silence.
                                self.applied_gain = self.shared.gain();
                                self.eq.reset();
                            }
                        }
                        MarkerKind::End { epoch } if epoch == want => {
                            self.seg = None;
                            self.flowing = false;
                            self.ended = true;
                            self.notice(Notice::Ended { epoch });
                        }
                        _ => self.seg = None,
                    }
                    continue;
                }
                _ => {}
            }
            let limit = match self.markers.peek() {
                Ok(m) => usize::try_from(m.at - self.read)
                    .unwrap_or(usize::MAX)
                    .min(avail),
                Err(_) => avail,
            };
            let Some(format) = self.seg.as_ref().map(|s| s.format) else {
                // No current item: whatever is in front of the next marker is stale.
                self.drop_samples(limit);
                if limit > 0 {
                    continue;
                }
                return self.info(0, PullStatus::Idle);
            };
            if !self.shared.playing.load(Ordering::Acquire) {
                self.flowing = false;
                self.starved = false;
                return self.info(0, PullStatus::Paused);
            }
            let ch = usize::from(format.channels.max(1));
            let frames = (limit / ch).min(max_frames).min(out.len() / ch);
            if frames == 0 {
                if limit > 0 && limit < ch {
                    // A partial frame can only be a broken stream; drop it.
                    self.drop_samples(limit);
                    continue;
                }
                if !self.starved {
                    self.starved = true;
                    self.flowing = false;
                    self.notice(Notice::Starved { epoch: want });
                }
                return self.info(0, PullStatus::Buffering);
            }
            let n = frames * ch;
            if let Ok(chunk) = self.samples.read_chunk(n) {
                let (a, b) = chunk.as_slices();
                out[..a.len()].copy_from_slice(a);
                out[a.len()..n].copy_from_slice(b);
                chunk.commit_all();
            }
            self.read += n as u64;
            let target = self.shared.gain();
            self.apply_gain(&mut out[..n], ch, format.rate, target);
            self.apply_eq(&mut out[..n], ch, format.rate);
            if let Some(s) = self.seg.as_mut() {
                s.frames += frames as u64;
                let pos = s.start_frame + s.frames;
                let mut place = self.shared.place();
                (place.epoch, place.frame, place.rate) = (s.epoch, pos, s.format.rate);
            }
            if !self.flowing {
                self.flowing = true;
                self.starved = false;
                self.notice(Notice::Flowing { epoch: want });
            }
            return self.info(frames, PullStatus::Data);
        }
    }

    /// The equalizer, after the gain. Without a curve it does not touch the samples.
    fn apply_eq(&mut self, buf: &mut [f32], ch: usize, rate: u32) {
        let version = self.shared.eq_version.load(Ordering::Acquire);
        if version != self.eq_seen {
            self.eq_seen = version;
            self.eq_gains = *self
                .shared
                .eq_gains
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.eq.configure(&self.eq_gains, rate, ch);
        self.eq.process(buf);
    }

    /// Multiplies by the gain only when it is not 1.0; a change ramps over 10 ms.
    fn apply_gain(&mut self, buf: &mut [f32], ch: usize, rate: u32, target: f32) {
        if self.applied_gain.to_bits() == 1.0f32.to_bits() && target.to_bits() == 1.0f32.to_bits() {
            return;
        }
        let ramp_frames = (f64::from(rate) * 0.010).max(1.0) as f32;
        let step = (target - self.applied_gain) / ramp_frames;
        let mut g = self.applied_gain;
        for frame in buf.chunks_exact_mut(ch) {
            if g != target {
                g += step;
                if (step > 0.0 && g > target) || (step < 0.0 && g < target) || step == 0.0 {
                    g = target;
                }
            }
            for s in frame {
                // Raised songs are limited by their peak already; a wrong tag must not wrap or
                // click, so a boosted sample is held at full scale.
                *s = if g > 1.0 {
                    (*s * g).clamp(-1.0, 1.0)
                } else {
                    *s * g
                };
            }
        }
        self.applied_gain = g;
    }
}
