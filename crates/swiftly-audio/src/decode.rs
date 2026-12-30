//! Opening an item (probe + decoder) and pulling decoded, trimmed, interleaved `f32` blocks out of it.

use std::io::ErrorKind;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock};

use swiftly_queue::player::FailKind;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_MP3};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use swiftly_queue::progressive::{self, SeekMode as Restarts};

use crate::pcm::PcmFormat;
use crate::progressive::ProgressiveSource;
use crate::source::{RangeFetcher, RangeSource, SourceConfig, SourceStatus};

/// A forward jump this short (seconds) in a stream that the server can restart is decoded and dropped
/// instead of asking for a new stream.
const DISCARD_AHEAD_S: f64 = 12.0;

/// Frames of silence in front of an MP3 stream without a gapless tag: LAME's encoder delay plus the decoder delay.
const MP3_DELAY: u64 = 1105;

/// An MP3 has no index: the exact place of a time is only found by reading every frame up to it. On a server that means
/// loading all of it, so a jump over more than this many bytes goes to the place the time has in the file by its length
/// instead. With a constant bit rate that is the same place.
const FAR: f64 = 8.0 * 1024.0 * 1024.0;

/// How a progressive item starts its stream again for a seek.
struct Restart {
    fetcher: Arc<dyn RangeFetcher>,
    /// The address without the mark.
    url: String,
    mode: Restarts,
    config: SourceConfig,
    abort: Arc<AtomicU64>,
    asked: Arc<AtomicU64>,
}

/// Asks for the stream of an item anew, from `start` seconds. Runs on a thread of its own.
pub(crate) struct NewLine {
    fetcher: Arc<dyn RangeFetcher>,
    address: String,
    config: SourceConfig,
    abort: Arc<AtomicU64>,
    asked: Arc<AtomicU64>,
    start: u64,
}

/// A stream that was asked for anew.
pub(crate) struct Fresh {
    item: Item,
    start: u64,
}

/// Why there is no new stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Miss {
    Failed(FailKind),
    /// The server answered, but there is no sound in it.
    Empty,
}

impl NewLine {
    pub fn open(self) -> Result<Fresh, Miss> {
        let (source, status) = ProgressiveSource::open(&self.fetcher, &self.address, self.config)
            .map_err(|e| Miss::Failed(e.kind))?;
        let source = source.with_abort(self.abort, self.asked);
        let item = Item::from_source(Box::new(source), status.clone(), None, true, None, None)
            .map_err(|_| status.error().map_or(Miss::Empty, |e| Miss::Failed(e.kind)))?;
        Ok(Fresh {
            item,
            start: self.start,
        })
    }
}

fn codecs() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        #[cfg(feature = "opus")]
        registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        registry
    })
}

/// One opened item: container reader, decoder and the bookkeeping for gapless and exact seek.
pub(crate) struct Item {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    status: SourceStatus,
    /// Native format; changes if the stream changes its format in the middle.
    pub fmt: PcmFormat,
    pub fmt_changed: bool,
    pub duration_s: Option<f64>,
    /// Valid frames of the item when the container says so (caps decoders that cannot trim padding).
    num_frames: Option<u64>,
    mp3: bool,
    /// Bytes per frame of an MP3 that lies on a server (see [`FAR`]).
    weight: Option<f64>,
    /// The position is an estimate after a long jump: the sound ends where the file ends.
    rough: bool,
    /// The length of an MP3 without a gapless tag may be a guess from its first frames, and there is no padding known
    /// that would have to be cut: the sound ends where the file ends.
    guessed: bool,
    /// Encoder delay in frames that no decoder trims (AAC in MP4): the timeline starts this early.
    offset: u64,
    /// Frames of the next block that lie before the valid start and are dropped.
    lead_skip: u64,
    /// Item position (frames) of the next frame to hand out.
    pos: u64,
    /// After a seek: frames before this item position are dropped.
    target: Option<u64>,
    /// The next packet sets `pos` from its timestamp (after open or seek).
    resync: bool,
    scratch: Vec<f32>,
    bad_packets: u32,
    /// Set for a progressive item (a body that arrives while it plays): how its stream starts again.
    restart: Option<Box<Restart>>,
    /// Item position (frames) where the current stream starts (a stream that began at a time).
    base: u64,
    /// Length of a progressive item in frames, when the address says it.
    length: Option<u64>,
    /// The stream of a progressive item is gone or stands elsewhere: a new one has to be asked for.
    lost: Option<FailKind>,
    /// Where the stream was lost last, and whether it ended there as if it were complete.
    lost_at: Option<u64>,
    clean: bool,
    /// New streams since the item last got on.
    joins: u32,
    /// Nothing more comes: this is the end, whatever the length says.
    over: bool,
}

fn extension(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let name = path.rsplit('/').next()?;
    let (_, ext) = name.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 5).then(|| ext.to_ascii_lowercase())
}

/// A line that failed says so in the status. Any other error is the file's own, also one of the reader (a
/// file that is cut off): told as a network failure, the player would wait for it in vain.
fn why(status: &SourceStatus) -> FailKind {
    status.error().map_or(FailKind::Decode, |e| e.kind)
}

impl Item {
    pub fn open(
        fetcher: Arc<dyn RangeFetcher>,
        url: &str,
        config: SourceConfig,
        abort: Arc<AtomicU64>,
        asked: Arc<AtomicU64>,
    ) -> Result<Self, FailKind> {
        if let Some((clean, mode)) = progressive::parse(url) {
            let (source, status) =
                ProgressiveSource::open(&fetcher, &clean, config).map_err(|e| e.kind)?;
            let mut item = Self::from_source(
                Box::new(source.with_abort(Arc::clone(&abort), Arc::clone(&asked))),
                status,
                None,
                true,
                progressive::length_ms(url),
                None,
            )?;
            item.length =
                progressive::length_ms(url).map(|ms| (ms * u64::from(item.fmt.rate) + 500) / 1000);
            item.restart = Some(Box::new(Restart {
                fetcher,
                url: clean,
                mode,
                config,
                abort,
                asked,
            }));
            return Ok(item);
        }
        let mut config = config;
        if url.starts_with("file:") {
            // A song on the device needs no store in memory.
            config.far_ahead = config.read_ahead;
        }
        let (source, status) = RangeSource::open(fetcher, url, config).map_err(|e| e.kind)?;
        let mut source = source.with_abort(abort, asked);
        // Symphonia does not read MP4 edit lists: take the gapless information out of the file first.
        let edit = crate::mp4edit::read_edit(&mut source);
        std::io::Seek::seek(&mut source, std::io::SeekFrom::Start(0))
            .map_err(|_| FailKind::Network)?;
        let bytes = symphonia::core::io::MediaSource::byte_len(&source);
        let mut item =
            Self::from_source(Box::new(source), status, extension(url), false, None, edit)?;
        if item.mp3 && !url.starts_with("file:") {
            item.weight = bytes
                .zip(item.num_frames.filter(|n| *n > 0))
                .map(|(bytes, frames)| bytes as f64 / frames as f64);
        }
        Ok(item)
    }

    /// Probes the container behind `source` and makes the decoder. `progressive`: the length is
    /// unknown (the stream has no end to look at), so the item has no duration and no frame count.
    fn from_source(
        source: Box<dyn symphonia::core::io::MediaSource>,
        status: SourceStatus,
        ext: Option<String>,
        progressive: bool,
        length_ms: Option<u64>,
        edit: Option<crate::mp4edit::Edit>,
    ) -> Result<Self, FailKind> {
        let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = ext {
            hint.with_extension(&ext);
        }
        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|_| why(&status))?;
        let smpb = itunes_gapless(format.as_mut());
        let track = format
            .default_track(TrackType::Audio)
            .or_else(|| format.first_track(TrackType::Audio))
            .ok_or(FailKind::Decode)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(FailKind::Decode)?;
        let decoder = codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| FailKind::Decode)?;
        let rate = params.sample_rate.ok_or(FailKind::Decode)?;
        let channels = params
            .channels
            .as_ref()
            .map_or(2, symphonia::core::audio::Channels::count);
        let fmt = PcmFormat {
            rate,
            channels: u16::try_from(channels).unwrap_or(2),
            bits: params
                .bits_per_sample
                .map_or(0, |b| u16::try_from(b).unwrap_or(0)),
        };
        let aac = params.codec == CODEC_ID_AAC;
        let mp3 = params.codec == CODEC_ID_MP3;
        // AAC in MP4: the decoder does not trim, the container ignores the edit list. Use the iTunes
        // gapless tag when there is one, then the edit list of the file, else the standard decoder delay of AAC-LC.
        let (offset, num_frames) = if progressive {
            // A header at the start of a stream that has no end cannot be trusted (it says 0 or a guess).
            // A converted MP3 stream carries no gapless tag at its start: the encoder delay (576) plus the
            // decoder delay (529) is silence in front of the song, and the last frame is padded, so the
            // song is cut at its real length (when the address says it).
            if params.codec == CODEC_ID_MP3 {
                let frames = length_ms.map(|ms| (ms * u64::from(rate) + 500) / 1000);
                // A server that writes the tag all the same (Jellyfin) names the delay, and it is cut already.
                let delay = if track.delay.is_some() { 0 } else { MP3_DELAY };
                (delay, frames)
            } else {
                (0, None)
            }
        } else if aac {
            match (smpb, edit) {
                (Some((delay, total)), _) => (delay, Some(total)),
                (None, Some(e)) => (e.delay, Some(e.frames)),
                (None, None) => (1024, track.num_frames.map(|n| n.saturating_sub(1024))),
            }
        } else {
            (0, track.num_frames)
        };
        let guessed = mp3 && !progressive && track.padding.is_none();
        let duration_s = if progressive {
            None
        } else {
            num_frames
                .or_else(|| track.duration.map(|d| d.get()))
                .map(|f| f as f64 / f64::from(rate))
        };
        Ok(Self {
            track_id: track.id,
            format,
            decoder,
            status,
            fmt,
            fmt_changed: false,
            duration_s,
            num_frames,
            mp3,
            weight: None,
            rough: false,
            guessed,
            offset,
            lead_skip: 0,
            pos: 0,
            target: None,
            resync: true,
            scratch: Vec::new(),
            bad_packets: 0,
            restart: None,
            base: 0,
            length: None,
            lost: None,
            lost_at: None,
            clean: false,
            joins: 0,
            over: false,
        })
    }

    /// The length of the item in frames, when the container says so.
    pub fn total_frames(&self) -> Option<u64> {
        self.duration_s
            .map(|d| (d * f64::from(self.fmt.rate)).round().max(0.0) as u64)
    }

    /// The length for a fade into this item: what the container says, else what the address says.
    pub fn told_frames(&self) -> Option<u64> {
        self.total_frames().or(self.length)
    }

    /// Where a fade out of this item ends. A progressive item says so only once the rest of it is here: a
    /// line that broke inside the fade would cut the song off while it is still loud.
    pub fn fade_end(&self) -> Option<u64> {
        if self.restart.is_some() && !self.status.is_whole() {
            return None;
        }
        self.told_frames()
    }

    /// Repositions to `seconds` (accurate: the frames before it are dropped while decoding).
    pub fn seek(&mut self, seconds: f64) -> Result<(), FailKind> {
        if self.restart.is_some() {
            self.seek_progressive(seconds);
            return Ok(());
        }
        let rate = f64::from(self.fmt.rate.max(1));
        let shifted = seconds.max(0.0) + self.offset as f64 / rate;
        let time = Time::try_from_secs_f64(shifted).ok_or(FailKind::Decode)?;
        let track_id = Some(self.track_id);
        let want = (seconds.max(0.0) * rate) as u64;
        let from_start = want < self.pos;
        let way = if from_start { want } else { want - self.pos };
        let jumped = if self.weight.is_some_and(|w| way as f64 * w > FAR) {
            self.format
                .seek(SeekMode::Coarse, SeekTo::Time { time, track_id })
                .ok()
        } else {
            None
        };
        let seeked = if let Some(seeked) = jumped {
            self.rough = true;
            seeked
        } else {
            let seeked = self
                .format
                .seek(SeekMode::Accurate, SeekTo::Time { time, track_id })
                .map_err(|_| why(&self.status))?;
            // Counted from the start again, or as before from where it stood.
            self.rough &= !from_start;
            seeked
        };
        self.decoder.reset();
        let shift = self.offset as i64;
        let required = (seeked.required_ts.get() - shift).max(0) as u64;
        self.pos = (seeked.actual_ts.get() - shift).max(0) as u64;
        self.target = Some(required);
        self.resync = true;
        Ok(())
    }

    /// A seek in a body that arrives while it plays. Ahead (a server that cannot be asked: any distance,
    /// one that can: a short jump): decode and drop up to the target, on the same stream. Otherwise
    /// the stream starts again (at the time when the server takes one, else from the beginning): the item
    /// is only moved here, and lost until [`Self::join`].
    fn seek_progressive(&mut self, seconds: f64) {
        let rate = f64::from(self.fmt.rate.max(1));
        let want = seconds.max(0.0);
        let target = (want * rate).round() as u64;
        let Some(restart) = self.restart.as_ref() else {
            return;
        };
        let here = self.pos as f64 / rate;
        let ahead = self.lost.is_none()
            && want >= here
            && match restart.mode {
                Restarts::Discard => true,
                Restarts::TimeOffset => want - here <= DISCARD_AHEAD_S,
            };
        self.lost_at = None;
        self.clean = false;
        self.joins = 0;
        self.over = false;
        self.target = Some(target);
        if !ahead {
            self.pos = target;
            self.lost = Some(FailKind::Unreachable);
        }
    }

    /// Fetches the rest of the song far ahead, or only the near window again.
    pub fn fetch_far(&self, far: bool) {
        self.status.fetch_far(far);
    }

    /// Where the sound is cut, when the position is known well enough for it.
    fn end(&self) -> Option<u64> {
        self.num_frames.filter(|_| !self.rough && !self.guessed)
    }

    /// The stream is gone; [`Self::new_line`] asks for a new one.
    pub fn is_lost(&self) -> bool {
        self.lost.is_some()
    }

    /// Why the stream is gone, when `most` new ones in a row brought nothing more.
    pub fn given_up(&self, most: u32) -> Option<FailKind> {
        self.lost.filter(|_| self.joins >= most)
    }

    /// The item position of the next sound.
    fn place(&self) -> u64 {
        self.target.unwrap_or(self.pos)
    }

    /// At most two seconds are missing (lengths are often told in whole seconds).
    fn near_end(&self) -> bool {
        self.length
            .is_some_and(|n| n.saturating_sub(self.place()) <= 2 * u64::from(self.fmt.rate))
    }

    /// How to ask for the stream anew at the place where the item stands.
    pub fn new_line(&self) -> Option<NewLine> {
        let restart = self.restart.as_ref()?;
        let start = match restart.mode {
            Restarts::TimeOffset => self.place() / u64::from(self.fmt.rate.max(1)),
            Restarts::Discard => 0,
        };
        Some(NewLine {
            fetcher: Arc::clone(&restart.fetcher),
            address: progressive::start_at(&restart.url, restart.mode, start as f64),
            config: restart.config,
            abort: Arc::clone(&restart.abort),
            asked: Arc::clone(&restart.asked),
            start,
        })
    }

    /// Goes on with a new stream at the very sample where the old one was lost.
    pub fn join(&mut self, fresh: Fresh) {
        let place = self.place();
        let Fresh { item: fresh, start } = fresh;
        self.format = fresh.format;
        self.decoder = fresh.decoder;
        self.track_id = fresh.track_id;
        self.offset = fresh.offset;
        self.status = fresh.status;
        self.base = start * u64::from(self.fmt.rate);
        self.pos = self.base;
        self.target = Some(place);
        self.resync = true;
        self.lead_skip = 0;
        self.bad_packets = 0;
        self.lost = None;
        self.joins += 1;
    }

    /// The server has no sound for the place of the lost stream. True: the item ends here then.
    pub fn nothing_follows(&mut self) -> bool {
        self.over = self.near_end() || self.clean;
        self.over
    }

    /// No new stream came. True: the item counts as played to its end all the same.
    pub fn ends_here(&mut self, kind: FailKind) -> bool {
        self.over = self.near_end() || (self.clean && kind != FailKind::Unreachable);
        self.over
    }

    /// The stream of a progressive item stopped: at the end of the song, or it is lost. `broke`: with an
    /// error, else as if it were complete.
    fn stream_stopped(&mut self, broke: Option<FailKind>) -> Result<Option<u64>, FailKind> {
        let rate = u64::from(self.fmt.rate);
        let place = self.place();
        let left = self.length.map(|n| n.saturating_sub(place));
        let no_further = self.lost_at.is_some_and(|at| place < at + rate / 2);
        let end = left.is_some_and(|l| l < rate / 10)
            || match broke {
                None => left.is_none() || self.near_end() || (no_further && self.clean),
                // Only a new stream that came as far as the place can say that nothing follows.
                Some(_) => self.near_end() && no_further && self.pos + rate / 2 >= place,
            };
        if end {
            self.over = true;
            return Ok(None);
        }
        if !no_further {
            self.joins = 0;
        }
        self.lost_at = Some(place);
        self.clean = broke.is_none();
        let kind = broke.unwrap_or(FailKind::Network);
        self.lost = Some(kind);
        Err(kind)
    }

    /// Decodes the next block into `out` (cleared first) and returns the item position of its first
    /// frame; `None` at the end of the item. The block is empty only while a progressive item is on its
    /// way to the place of a seek. After an error [`Self::is_lost`] says whether a new stream helps.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<u64>, FailKind> {
        out.clear();
        if self.over || self.end().is_some_and(|n| self.pos >= n) {
            return Ok(None);
        }
        if let Some(kind) = self.lost {
            return Err(kind);
        }
        let got = self.read_block(out);
        if self.restart.is_none() {
            return got;
        }
        match got {
            Ok(None) => self.stream_stopped(None),
            Err(kind) if self.status.error().is_some_and(|e| e.retry) => {
                self.stream_stopped(Some(kind))
            }
            other => other,
        }
    }

    fn read_block(&mut self, out: &mut Vec<f32>) -> Result<Option<u64>, FailKind> {
        loop {
            if self.end().is_some_and(|n| self.pos >= n) {
                return Ok(None);
            }
            let mut packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                Err(SymError::ResetRequired) => return Ok(None),
                Err(SymError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => {
                    return self.status.error().map_or(Ok(None), |e| Err(e.kind));
                }
                Err(_) => return Err(why(&self.status)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            if self.mp3 && (self.restart.is_some() || self.end().is_none()) {
                // The reader cuts at the length in the header. That one is a guess here, and in a stream it is 0: a song
                // Jellyfin converts would stay silent.
                packet.trim_end = Default::default();
            }
            let block_dur = packet.block_dur().get();
            let (dur, trim_start, trim_end) = (
                packet.dur.get(),
                packet.trim_start.get(),
                packet.trim_end.get(),
            );
            let pts = packet.pts.get();
            let buf = match self.decoder.decode(&packet) {
                Ok(b) => b,
                Err(SymError::DecodeError(_)) => {
                    self.bad_packets += 1;
                    if self.bad_packets > 64 {
                        return Err(FailKind::Decode);
                    }
                    continue;
                }
                Err(_) => return Err(why(&self.status)),
            };
            self.bad_packets = 0;
            let spec = buf.spec();
            let fmt = PcmFormat {
                rate: spec.rate(),
                channels: u16::try_from(spec.channels().count()).unwrap_or(2),
                bits: self.fmt.bits,
            };
            if fmt.rate != self.fmt.rate || fmt.channels != self.fmt.channels {
                self.fmt = fmt;
                self.fmt_changed = true;
            }
            let frames = buf.frames();
            if frames == 0 {
                continue;
            }
            buf.copy_to_vec_interleaved(&mut self.scratch);
            let ch = usize::from(self.fmt.channels.max(1));
            // Trim fields the decoder did not apply itself (its output is then the full block).
            let (mut head, mut tail) = (0usize, 0usize);
            if trim_start + trim_end > 0 && frames as u64 == block_dur && block_dur > dur {
                head = trim_start as usize;
                tail = trim_end as usize;
            }
            if self.resync {
                self.resync = false;
                // `pts` is where the decoded block starts on the timeline; the valid start is after
                // the trimmed head and after the encoder delay.
                let first_valid = pts + trim_start as i64 - self.offset as i64;
                self.pos = self.base + first_valid.max(0) as u64;
                self.lead_skip = (-first_valid).max(0) as u64;
                if self.offset == 0 {
                    self.lead_skip = 0;
                }
            }
            if self.lead_skip > 0 {
                let skip = (self.lead_skip as usize).saturating_sub(head).min(frames);
                head += skip;
                self.lead_skip -= skip as u64;
            }
            let mut valid_end = frames.saturating_sub(tail);
            if let Some(n) = self.end() {
                valid_end = valid_end.min(head + n.saturating_sub(self.pos) as usize);
            }
            let mut from = head.min(valid_end);
            if let Some(t) = self.target {
                let n = (valid_end - from) as u64;
                if self.pos + n <= t {
                    // The whole block lies before the target.
                    self.pos += n;
                    if self.restart.is_some() {
                        // The way may be long: commands are looked at in between.
                        return Ok(Some(self.pos));
                    }
                    continue;
                }
                let drop = t.saturating_sub(self.pos);
                from += drop as usize;
                self.pos += drop;
                self.target = None;
            }
            if from >= valid_end {
                continue;
            }
            let start = self.pos;
            out.extend_from_slice(&self.scratch[from * ch..valid_end * ch]);
            self.pos += (valid_end - from) as u64;
            return Ok(Some(start));
        }
    }
}

/// Reads the iTunes gapless tag (`iTunSMPB`): encoder delay and the number of valid frames.
fn itunes_gapless(format: &mut dyn FormatReader) -> Option<(u64, u64)> {
    let meta = format.metadata();
    let rev = meta.current()?;
    let tag = rev
        .media
        .tags
        .iter()
        .find(|t| t.raw.key.to_ascii_lowercase().contains("itunsmpb"))?;
    let text = tag.raw.value.to_string();
    let f: Vec<u64> = text
        .split_whitespace()
        .filter_map(|h| u64::from_str_radix(h, 16).ok())
        .collect();
    (f.len() >= 4 && f[3] > 0).then(|| (f[1], f[3]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use std::process::Command;

    use super::*;
    use crate::source::{FetchError, FileFetcher, RangeBody};

    /// A file as a server hands it out, with the bytes it gave.
    struct Counting(String, AtomicU64);

    impl RangeFetcher for Counting {
        fn fetch(&self, _url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
            let body = FileFetcher.fetch(&self.0, start, len)?;
            self.1
                .fetch_add(body.data.len() as u64, std::sync::atomic::Ordering::SeqCst);
            Ok(body)
        }
    }

    #[test]
    fn an_mp3_without_a_length_plays_to_its_end() {
        let dir = std::env::temp_dir().join(format!("swiftly-guess-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("vbr.mp3");
        // Two seconds of noise, then a quiet tone: the first frames are far bigger than the rest, the guess is too short.
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("aevalsrc='if(lt(t,2),random(0)-0.5,0.1*sin(2*PI*t*300))':s=44100:d=22")
            .args(["-c:a", "libmp3lame", "-q:a", "2", "-write_xing", "0"])
            .arg(&file)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("SKIP: ffmpeg not found");
            return;
        }
        let mut item = Item::open(
            Arc::new(FileFetcher),
            &format!("file://{}", file.display()),
            SourceConfig::default(),
            Arc::default(),
            Arc::default(),
        )
        .expect("open");
        let guess = item.num_frames.expect("a guess");
        assert!(guess < 44_100 * 18, "the guess is short: {guess}");
        let (mut frames, mut block) = (0, Vec::new());
        while item.next_block(&mut block).expect("sound").is_some() {
            frames += block.len() / usize::from(item.fmt.channels);
        }
        assert!(frames >= 44_100 * 22, "only {frames} frames");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The pitch of the next half second.
    fn pitch(item: &mut Item) -> f64 {
        let (ch, rate) = (usize::from(item.fmt.channels), f64::from(item.fmt.rate));
        let (mut all, mut block) = (Vec::new(), Vec::new());
        while all.len() < item.fmt.rate as usize / 2 * ch {
            item.next_block(&mut block).expect("sound").expect("more");
            all.extend_from_slice(&block);
        }
        let left: Vec<f32> = all.iter().step_by(ch).copied().collect();
        let up = left.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        up.count() as f64 * rate / left.len() as f64
    }

    #[test]
    fn a_long_jump_in_an_mp3_loads_only_the_place_it_goes_to() {
        let dir = std::env::temp_dir().join(format!("swiftly-far-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("long.mp3");
        // Ten minutes whose pitch says the time: 200 Hz at the start, two more every second.
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("aevalsrc='0.5*sin(2*PI*t*(200+t))':s=44100:d=600")
            .args(["-c:a", "libmp3lame", "-b:a", "320k"])
            .arg(&file)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("SKIP: ffmpeg not found");
            return;
        }
        let fetcher = Arc::new(Counting(
            format!("file://{}", file.display()),
            AtomicU64::new(0),
        ));
        let given = || fetcher.1.load(std::sync::atomic::Ordering::SeqCst);
        let mut item = Item::open(
            Arc::clone(&fetcher) as Arc<dyn RangeFetcher>,
            "http://server/long.mp3",
            SourceConfig::default(),
            Arc::default(),
            Arc::default(),
        )
        .expect("open");
        let before = given();
        item.seek(500.0).expect("seek");
        let there = pitch(&mut item);
        assert!((there - 1200.5).abs() < 3.0, "at 500 s: {there} Hz");
        // Everything up to there would be 20 MB; some is read ahead at the new place.
        let loaded = given() - before;
        assert!(loaded < 10_000_000, "{loaded} bytes for the jump");
        // Far back, and a short way on from there.
        item.seek(300.0).expect("back");
        let there = pitch(&mut item);
        assert!((there - 800.5).abs() < 3.0, "at 300 s: {there} Hz");
        item.seek(310.0).expect("on");
        let there = pitch(&mut item);
        assert!((there - 820.5).abs() < 3.0, "at 310 s: {there} Hz");
        // Near the start the place is exact again, and the end of the song is where it was.
        item.seek(10.0).expect("start");
        assert!(item.end().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
