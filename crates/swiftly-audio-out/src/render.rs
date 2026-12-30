//! The last step to the device: the callback side of the ring. No locks, no allocation, no waiting in
//! [`Renderer::render`]; everything the other threads want to say is in the atomics of [`Link`].

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::convert::Shape;

/// Why the running stream is no use any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamError {
    /// The device went away.
    Lost,
    /// The stream must be built again (another default device, a changed device format).
    Rebuild,
}

/// State shared by the callback, the feeder thread and the engine's threads. Lives as long as the sink;
/// the counters start over with every new ring ([`Link::ring`]).
pub struct Link {
    /// Sound may run. Closed: the callback takes nothing and renders silence.
    gate: AtomicBool,
    /// Samples written to the ring, counted by the feeder.
    written: AtomicU64,
    /// Samples taken from the ring, counted by the callback.
    read: AtomicU64,
    /// Everything before this count is stale (a seek) and is skipped by the callback.
    discard_to: AtomicU64,
    /// The last callback was filled completely.
    flowing: AtomicBool,
    /// Time from the callback to the speaker.
    latency_us: AtomicU64,
    /// Length of the last callback's block.
    block_us: AtomicU64,
    /// Audio that waits in front of the ring.
    upstream_us: AtomicU64,
    /// Counts callbacks, so the feeder sees a device that has fallen asleep.
    beats: AtomicU64,
    /// How often the sound broke off although more should have followed.
    dry: AtomicU64,
    /// The feeder expects the ring to run empty: a song ends, a seek or another format begins.
    gap_ok: AtomicBool,
    volume: AtomicU32,
    /// 0 none, 1 lost, 2 rebuild.
    error: AtomicU8,
    rate: AtomicU32,
    channels: AtomicU32,
    /// The callback's half while no stream owns it. Locked only when a stream is opened or closed.
    parked: Mutex<Option<RenderCore>>,
}

impl Link {
    pub fn new(volume: f32) -> Self {
        Self {
            gate: AtomicBool::new(false),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            discard_to: AtomicU64::new(0),
            flowing: AtomicBool::new(false),
            latency_us: AtomicU64::new(0),
            block_us: AtomicU64::new(0),
            upstream_us: AtomicU64::new(0),
            beats: AtomicU64::new(0),
            dry: AtomicU64::new(0),
            gap_ok: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
            error: AtomicU8::new(0),
            rate: AtomicU32::new(0),
            channels: AtomicU32::new(0),
            parked: Mutex::new(None),
        }
    }

    pub fn set_gate(&self, open: bool) {
        self.gate.store(open, Ordering::Release);
    }

    /// Linear amplitude, 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        let v = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.volume.store(v.to_bits(), Ordering::Relaxed);
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    pub fn beats(&self) -> u64 {
        self.beats.load(Ordering::Relaxed)
    }

    pub fn dry(&self) -> u64 {
        self.dry.load(Ordering::Relaxed)
    }

    /// An empty ring is no dropout from here on (or is one again).
    pub fn set_gap_ok(&self, ok: bool) {
        self.gap_ok.store(ok, Ordering::Release);
    }

    /// Time from the last callback until its last frame has been heard.
    pub fn tail(&self) -> Duration {
        self.latency() + Duration::from_micros(self.block_us.load(Ordering::Relaxed))
    }

    /// Time from the last callback until its first frame is heard.
    pub fn latency(&self) -> Duration {
        Duration::from_micros(self.latency_us.load(Ordering::Relaxed))
    }

    pub fn set_upstream(&self, seconds: f64) {
        self.upstream_us
            .store((seconds.max(0.0) * 1e6) as u64, Ordering::Relaxed);
    }

    /// Called from the device's thread.
    pub fn report(&self, error: StreamError) {
        let code = match error {
            StreamError::Lost => 1,
            StreamError::Rebuild => 2,
        };
        self.error.store(code, Ordering::Release);
    }

    pub fn take_error(&self) -> Option<StreamError> {
        match self.error.swap(0, Ordering::AcqRel) {
            0 => None,
            1 => Some(StreamError::Lost),
            _ => Some(StreamError::Rebuild),
        }
    }

    /// No stream runs: nothing is on its way to a speaker, old errors belong to the closed stream.
    pub fn closed(&self) {
        self.flowing.store(false, Ordering::Relaxed);
        self.latency_us.store(0, Ordering::Relaxed);
        self.block_us.store(0, Ordering::Relaxed);
        self.error.store(0, Ordering::Release);
    }

    /// Samples in the ring that will still be played.
    pub fn queued(&self) -> u64 {
        let gone = self
            .read
            .load(Ordering::Acquire)
            .max(self.discard_to.load(Ordering::Acquire));
        self.written.load(Ordering::Acquire).saturating_sub(gone)
    }

    pub fn queued_seconds(&self) -> f64 {
        let per_second = u64::from(self.rate.load(Ordering::Relaxed))
            * u64::from(self.channels.load(Ordering::Relaxed));
        if per_second == 0 {
            0.0
        } else {
            self.queued() as f64 / per_second as f64
        }
    }

    /// Everything between the engine's reader and the speaker.
    pub fn buffered_seconds(&self) -> f64 {
        let device = if self.gate.load(Ordering::Relaxed) && self.flowing.load(Ordering::Relaxed) {
            self.latency().as_secs_f64()
        } else {
            // Paused or dry: the device has played what it was given.
            0.0
        };
        self.queued_seconds() + self.upstream_us.load(Ordering::Relaxed) as f64 / 1e6 + device
    }

    /// A new, empty ring of `seconds` for frames of `shape`; its reading half is parked. Only while no
    /// stream is open.
    pub fn ring(&self, shape: Shape, seconds: f64) -> Feed {
        let channels = usize::from(shape.channels.max(1));
        let frames = (f64::from(shape.rate) * seconds) as usize;
        // A whole number of frames, so a frame never lies across the ring's end.
        let (producer, consumer) = RingBuffer::new(frames.max(1024) * channels);
        self.rate.store(shape.rate, Ordering::Relaxed);
        self.channels
            .store(u32::from(shape.channels.max(1)), Ordering::Relaxed);
        self.discard_to.store(0, Ordering::Release);
        self.read.store(0, Ordering::Release);
        self.written.store(0, Ordering::Release);
        *self.parked.lock().unwrap_or_else(PoisonError::into_inner) = Some(RenderCore {
            consumer,
            read: 0,
            shaper: Shaper::new(shape.rate, channels, self.volume()),
        });
        Feed {
            producer,
            channels,
            written: 0,
        }
    }

    /// The reading half, if no stream owns it.
    pub fn unpark(self: &Arc<Self>) -> Option<Renderer> {
        let core = self
            .parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()?;
        Some(Renderer {
            core: Some(core),
            link: Arc::clone(self),
        })
    }
}

/// The writing half of the ring, owned by the feeder thread.
pub struct Feed {
    producer: Producer<f32>,
    channels: usize,
    written: u64,
}

impl Feed {
    /// Writes as many whole frames as fit and returns the number of samples taken.
    pub fn push(&mut self, link: &Link, samples: &[f32]) -> usize {
        let room = self.producer.slots().min(samples.len()) / self.channels * self.channels;
        if room == 0 {
            return 0;
        }
        let Ok(mut chunk) = self.producer.write_chunk(room) else {
            return 0;
        };
        let (a, b) = chunk.as_mut_slices();
        let split = a.len();
        a.copy_from_slice(&samples[..split]);
        b.copy_from_slice(&samples[split..room]);
        chunk.commit_all();
        self.written += room as u64;
        link.written.store(self.written, Ordering::Release);
        room
    }

    /// Makes everything written so far stale.
    pub fn discard(&self, link: &Link) {
        link.discard_to.store(self.written, Ordering::Release);
    }
}

/// Volume and click protection. A cut in the sound (pause, seek, a dry ring) would be a step in the
/// signal; the difference to the last sample is added and faded out over 3 ms instead. Nothing else
/// touches the samples: at full volume an uninterrupted stream leaves bit for bit as it came.
struct Shaper {
    volume: f32,
    volume_step: f32,
    last: Vec<f32>,
    offset: Vec<f32>,
    fade_len: u32,
    fade: u32,
    /// The next frame does not follow the last one.
    jump: bool,
    /// Sound stopped in the middle of a wave.
    cut: bool,
    running: bool,
}

impl Shaper {
    fn new(rate: u32, channels: usize, volume: f32) -> Self {
        Self {
            volume,
            volume_step: 1.0 / (rate as f32 * 0.010).max(1.0),
            last: vec![0.0; channels],
            offset: vec![0.0; channels],
            fade_len: (rate * 3 / 1000).max(1),
            fade: 0,
            jump: false,
            cut: false,
            running: false,
        }
    }

    /// The next device starts from silence.
    fn reopened(&mut self) {
        self.last.fill(0.0);
        self.fade = 0;
        self.jump = false;
        self.cut |= self.running;
        self.running = false;
    }

    fn frame<T>(
        &mut self,
        input: Option<&[f32]>,
        out: &mut [T],
        target: f32,
        convert: &impl Fn(f32) -> T,
    ) {
        if self.volume.to_bits() != target.to_bits() {
            let step = (target - self.volume).clamp(-self.volume_step, self.volume_step);
            self.volume += step;
            if (target - self.volume).abs() < self.volume_step * 0.5 {
                self.volume = target;
            }
        }
        let volume = self.volume;
        let sample = |c: usize| {
            let s = input.map_or(0.0, |f| f[c]);
            if volume.to_bits() == 1.0f32.to_bits() {
                s
            } else {
                s * volume
            }
        };
        if self.jump {
            self.jump = false;
            self.fade = self.fade_len;
            for (c, offset) in self.offset.iter_mut().enumerate() {
                *offset = self.last[c] - sample(c);
            }
        }
        let share = self.fade as f32 / (self.fade_len + 1) as f32;
        for (c, o) in out.iter_mut().enumerate() {
            let mut s = sample(c);
            if self.fade > 0 {
                s += self.offset[c] * share;
            }
            self.last[c] = s;
            *o = convert(s);
        }
        self.fade = self.fade.saturating_sub(1);
    }
}

/// The reading half of the ring with what belongs to its sound.
struct RenderCore {
    consumer: Consumer<f32>,
    read: u64,
    shaper: Shaper,
}

/// What a device callback owns. Dropping it (the stream is closed or could not be opened) parks the
/// ring in the [`Link`] again: what was not played yet waits there for the next stream.
pub struct Renderer {
    core: Option<RenderCore>,
    link: Arc<Link>,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if let Some(mut core) = self.core.take() {
            core.shaper.reopened();
            *self
                .link
                .parked
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(core);
        }
    }
}

impl Renderer {
    pub fn link(&self) -> Arc<Link> {
        Arc::clone(&self.link)
    }

    /// Fills `out` (whole frames). `latency` is the time until its first frame is heard.
    pub fn render<T>(&mut self, out: &mut [T], latency: Duration, convert: impl Fn(f32) -> T) {
        let Some(core) = &mut self.core else { return };
        let link = &*self.link;
        let RenderCore {
            consumer,
            read,
            shaper,
        } = core;
        let channels = shaper.last.len();
        link.beats.fetch_add(1, Ordering::Relaxed);
        link.latency_us.store(
            u64::try_from(latency.as_micros()).unwrap_or(0),
            Ordering::Relaxed,
        );
        let block = (out.len() / channels) as u64 * 1_000_000;
        let rate = u64::from(link.rate.load(Ordering::Relaxed).max(1));
        link.block_us.store(block / rate, Ordering::Relaxed);
        let stale = link
            .discard_to
            .load(Ordering::Acquire)
            .saturating_sub(*read);
        if stale > 0 {
            let n = usize::try_from(stale)
                .unwrap_or(usize::MAX)
                .min(consumer.slots());
            if let Ok(chunk) = consumer.read_chunk(n) {
                chunk.commit_all();
                *read += n as u64;
            }
            shaper.jump |= shaper.running;
        }
        let open = link.gate.load(Ordering::Acquire);
        let volume = link.volume();
        let frames = out.len() / channels;
        let ready = if open {
            (consumer.slots() / channels).min(frames)
        } else {
            0
        };
        let (sound, silence) = out.split_at_mut(ready * channels);
        if ready > 0 {
            if !shaper.running {
                shaper.running = true;
                shaper.jump = std::mem::take(&mut shaper.cut);
            }
            if let Ok(chunk) = consumer.read_chunk(ready * channels) {
                let (a, b) = chunk.as_slices();
                let input = a.chunks_exact(channels).chain(b.chunks_exact(channels));
                for (frame, o) in input.zip(sound.chunks_exact_mut(channels)) {
                    shaper.frame(Some(frame), o, volume, &convert);
                }
                chunk.commit_all();
                *read += (ready * channels) as u64;
            }
        }
        link.read.store(*read, Ordering::Release);
        if !silence.is_empty() {
            if shaper.running {
                shaper.running = false;
                shaper.jump = true;
                shaper.cut = true;
                if open && !link.gap_ok.load(Ordering::Acquire) {
                    link.dry.fetch_add(1, Ordering::Relaxed);
                }
            }
            for o in silence.chunks_mut(channels) {
                shaper.frame(None, o, volume, &convert);
            }
        }
        link.flowing.store(ready == frames, Ordering::Relaxed);
    }

    /// Takes what was not played out of the ring (its format is about to change).
    pub fn take_unplayed(mut self) -> Vec<f32> {
        let Some(mut core) = self.core.take() else {
            return Vec::new();
        };
        let stale = self
            .link
            .discard_to
            .load(Ordering::Acquire)
            .saturating_sub(core.read);
        let mut out = Vec::new();
        let n = core.consumer.slots();
        if let Ok(chunk) = core.consumer.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            chunk.commit_all();
        }
        out.drain(..usize::try_from(stale).unwrap_or(usize::MAX).min(n));
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::mix::ChannelOrder;

    const LATENCY: Duration = Duration::from_millis(20);

    fn setup(rate: u32, channels: u16) -> (Arc<Link>, Feed, Renderer) {
        let link = Arc::new(Link::new(1.0));
        let feed = link.ring(
            Shape {
                rate,
                channels,
                order: ChannelOrder::Wave,
            },
            0.5,
        );
        let renderer = link.unpark().unwrap();
        link.set_gate(true);
        (link, feed, renderer)
    }

    fn pull(r: &mut Renderer, samples: usize) -> Vec<f32> {
        let mut out = vec![9.0f32; samples];
        r.render(&mut out, LATENCY, |s| s);
        out
    }

    #[test]
    fn an_uninterrupted_stream_leaves_bit_for_bit() {
        let (link, mut feed, mut r) = setup(1000, 2);
        let input: Vec<f32> = (0..4000).map(|n| (n as f32 * 0.37).sin()).collect();
        let (mut sent, mut got) = (0, Vec::new());
        while got.len() < input.len() {
            sent += feed.push(&link, &input[sent..]);
            let want = (input.len() - got.len()).min(2 * 77);
            got.extend(pull(&mut r, want));
        }
        assert_eq!(got, input);
        assert_eq!(link.queued(), 0);
        assert_eq!(link.dry(), 0);
    }

    #[test]
    fn silence_when_there_is_nothing() {
        let (link, _feed, mut r) = setup(1000, 2);
        assert_eq!(pull(&mut r, 64), vec![0.0; 64]);
        assert_eq!(link.dry(), 0);
        assert!(link.buffered_seconds().abs() < 1e-9);
    }

    #[test]
    fn a_pause_is_silent_at_once_and_loses_nothing() {
        let (link, mut feed, mut r) = setup(10_000, 1);
        let input: Vec<f32> = (0..3000).map(|n| 0.5 + n as f32 * 1e-4).collect();
        assert_eq!(feed.push(&link, &input), 3000);
        assert_eq!(pull(&mut r, 1000), input[..1000]);
        link.set_gate(false);
        let quiet = pull(&mut r, 1000);
        // 3 ms (30 frames) without a step, then exact silence.
        assert!((quiet[0] - input[999]).abs() < 0.03);
        assert!(quiet.windows(2).all(|w| (w[0] - w[1]).abs() < 0.03));
        assert!(quiet[30..].iter().all(|s| *s == 0.0));
        assert_eq!(link.queued(), 2000);
        assert!((link.buffered_seconds() - 0.2).abs() < 1e-9);
        link.set_gate(true);
        let on = pull(&mut r, 2000);
        assert!(on[0].abs() < 0.03);
        assert_eq!(on[30..], input[1030..]);
    }

    #[test]
    fn a_seek_drops_what_was_queued() {
        let (link, mut feed, mut r) = setup(10_000, 1);
        feed.push(&link, &vec![0.5; 2000]);
        pull(&mut r, 500);
        feed.discard(&link);
        assert_eq!(link.queued(), 0);
        feed.push(&link, &vec![-0.5; 1000]);
        assert_eq!(link.queued(), 1000);
        let out = pull(&mut r, 1000);
        assert!((out[0] - 0.5).abs() < 0.05, "no step at the cut");
        assert!(out[30..].iter().all(|s| *s == -0.5));
    }

    #[test]
    fn a_dry_ring_is_counted_and_does_not_click() {
        let (link, mut feed, mut r) = setup(10_000, 1);
        feed.push(&link, &vec![0.8; 100]);
        let out = pull(&mut r, 400);
        assert_eq!(out[..100], vec![0.8; 100]);
        assert!(out.windows(2).all(|w| (w[0] - w[1]).abs() < 0.05));
        assert!(out[130..].iter().all(|s| *s == 0.0));
        pull(&mut r, 400);
        assert_eq!(link.dry(), 1);
    }

    #[test]
    fn volume_ramps_and_mute_starts_muted() {
        let (link, mut feed, mut r) = setup(10_000, 1);
        feed.push(&link, &vec![1.0; 3000]);
        pull(&mut r, 100);
        link.set_volume(0.25);
        let out = pull(&mut r, 1000);
        assert!(out.windows(2).all(|w| (w[0] - w[1]).abs() <= 0.0101));
        assert!((out[999] - 0.25).abs() < 1e-6);
        let muted = Arc::new(Link::new(0.0));
        let shape = Shape {
            rate: 10_000,
            channels: 1,
            order: ChannelOrder::Wave,
        };
        let mut feed = muted.ring(shape, 0.5);
        muted.set_gate(true);
        feed.push(&muted, &vec![1.0; 100]);
        assert_eq!(pull(&mut muted.unpark().unwrap(), 100), vec![0.0; 100]);
        assert_eq!(muted.queued(), 0, "a muted output still keeps time");
    }

    #[test]
    fn a_closed_stream_hands_the_rest_on() {
        let (link, mut feed, mut r) = setup(10_000, 2);
        let input: Vec<f32> = (0..2000).map(|n| n as f32 / 4000.0).collect();
        feed.push(&link, &input);
        pull(&mut r, 500);
        assert!(link.unpark().is_none(), "owned by the stream");
        drop(r);
        let r = link.unpark().unwrap();
        assert_eq!(r.take_unplayed(), input[500..]);
    }

    #[test]
    fn position_counts_ring_upstream_and_device() {
        let (link, mut feed, mut r) = setup(10_000, 1);
        feed.push(&link, &vec![0.1; 3000]);
        pull(&mut r, 1000);
        link.set_upstream(0.05);
        assert!((link.buffered_seconds() - (0.2 + 0.05 + 0.02)).abs() < 1e-6);
    }
}
