//! **The PCM output seam.** The Rust engine (`swiftly-audio`) decodes and keeps one gapless stream of
//! samples; the host only plays them. It implements [`PcmSink`] and pulls blocks from the
//! [`PcmReader`] it is handed on `start` (Apple: AVSampleBufferAudioRenderer; Android:
//! `AudioTrack`, module `Android/music-audio`; Windows and Linux: crate `swiftly-audio-out`).

use std::sync::Arc;

use swiftly_audio as audio;

/// The format of a block: samples are interleaved `f32` at the file's own rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PcmFormat {
    /// Frames per second.
    pub rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Bit depth of the source file (0 unknown), for opening a device at the file's depth.
    pub bits: u16,
}

impl From<audio::PcmFormat> for PcmFormat {
    fn from(f: audio::PcmFormat) -> Self {
        Self {
            rate: f.rate,
            channels: f.channels,
            bits: f.bits,
        }
    }
}

/// What a pull found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PullStatus {
    /// The block holds frames.
    Data,
    /// The engine is paused; nothing was taken.
    Paused,
    /// Playing, but the decoder has not delivered yet.
    Buffering,
    /// Nothing is loaded or the last item has ended.
    Idle,
}

impl From<audio::PullStatus> for PullStatus {
    fn from(s: audio::PullStatus) -> Self {
        match s {
            audio::PullStatus::Data => Self::Data,
            audio::PullStatus::Paused => Self::Paused,
            audio::PullStatus::Buffering => Self::Buffering,
            audio::PullStatus::Idle => Self::Idle,
        }
    }
}

/// One pulled block. `samples` is empty unless `status` is `Data`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PcmBlock {
    /// Interleaved samples, `frames * format.channels` of them.
    pub samples: Vec<f32>,
    /// Number of frames.
    pub frames: u32,
    /// Format of this block (a block never crosses a format or item boundary).
    pub format: PcmFormat,
    /// Flush generation: a block older than the newest one seen is stale and must be dropped.
    pub track_epoch: u64,
    /// Running number of the item (grows by one per item that starts).
    pub item: u64,
    /// Frame position in the item of the block's first frame.
    pub start_frame: u64,
    /// What the pull found.
    pub status: PullStatus,
}

/// The sink's end of the stream. Cheap to share; pull from one thread at a time.
#[derive(uniffi::Object)]
pub struct PcmReader {
    inner: audio::PcmReader,
}

#[uniffi::export]
impl PcmReader {
    /// The newest flush generation. After a load or seek it is ahead of the `track_epoch` of the
    /// blocks already handed out.
    pub fn epoch(&self) -> u64 {
        self.inner.epoch()
    }

    /// Takes up to `max_frames` frames; never blocks.
    pub fn pull(&self, max_frames: u32) -> PcmBlock {
        let chunk = self.inner.pull(usize::try_from(max_frames).unwrap_or(0));
        PcmBlock {
            frames: u32::try_from(chunk.frames()).unwrap_or(0),
            samples: chunk.samples,
            format: chunk.format.into(),
            track_epoch: chunk.track_epoch,
            item: chunk.item,
            start_frame: chunk.start_frame,
            status: chunk.status.into(),
        }
    }
}

/// One pulled block with its samples as bytes: little-endian `f32`, ready for an `AudioTrack` or a sample buffer.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PcmByteBlock {
    /// Interleaved samples, `frames * format.channels` of them, four bytes each.
    pub samples: Vec<u8>,
    /// Number of frames.
    pub frames: u32,
    /// Format of this block (a block never crosses a format or item boundary).
    pub format: PcmFormat,
    /// Flush generation: a block older than the newest one seen is stale and must be dropped.
    pub track_epoch: u64,
    /// Running number of the item (grows by one per item that starts).
    pub item: u64,
    /// Frame position in the item of the block's first frame.
    pub start_frame: u64,
    /// What the pull found.
    pub status: PullStatus,
}

#[uniffi::export]
impl PcmReader {
    /// `pull` for the apps: the samples cross as one byte array instead of one by one.
    pub fn pull_bytes(&self, max_frames: u32) -> PcmByteBlock {
        let chunk = self.inner.pull(usize::try_from(max_frames).unwrap_or(0));
        PcmByteBlock {
            frames: u32::try_from(chunk.frames()).unwrap_or(0),
            samples: bytes(&chunk.samples),
            format: chunk.format.into(),
            track_epoch: chunk.track_epoch,
            item: chunk.item,
            start_frame: chunk.start_frame,
            status: chunk.status.into(),
        }
    }
}

/// `samples` as little-endian bytes, four each.
fn bytes(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 4);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// What the platform implements: a thin output for the PCM stream. Calls arrive on engine threads.
///
/// - `start`: an item opened and the sink is not running. Keep `reader`, pull from the render
///   callback or a feeder.
/// - A format that differs from the previous block: drain, reconfigure (a tiny gap is accepted).
///   A block whose `track_epoch` is older than the newest seen is dropped.
/// - Paused: `pull` returns `Paused` and takes nothing.
#[uniffi::export(with_foreign)]
pub trait PcmSink: Send + Sync {
    /// Begins a session with the first item's format.
    fn start(&self, format: PcmFormat, reader: Arc<PcmReader>);
    /// Ends the session (stop, end of the last item, failed item).
    fn stop(&self);
    /// The engine plays or pauses.
    fn set_playing(&self, playing: bool);
    /// A load or seek happened: drop audio that was already handed to the output.
    fn flush(&self);
    /// Seconds of audio between the last pull and the speaker (subtracted from positions).
    fn buffered_seconds(&self) -> f64;
}

/// The host's sink as the engine's.
pub(crate) struct SinkBridge(pub(crate) Arc<dyn PcmSink>);

impl audio::PcmSink for SinkBridge {
    fn start(&self, format: audio::PcmFormat, reader: audio::PcmReader) {
        self.0
            .start(format.into(), Arc::new(PcmReader { inner: reader }));
    }
    fn stop(&self) {
        self.0.stop();
    }
    fn set_playing(&self, playing: bool) {
        self.0.set_playing(playing);
    }
    fn flush(&self) {
        self.0.flush();
    }
    fn buffered_seconds(&self) -> f64 {
        self.0.buffered_seconds()
    }
}

/// The Rust engine as the view model's engine seam.
pub(crate) struct EngineBridge(pub(crate) audio::RustEngine);

impl swiftly_music_vm::AudioEngine for EngineBridge {
    fn load(&self, url: &str, start_s: f64, gain: f32) {
        audio::AudioEngine::load(&self.0, url, start_s, gain);
    }
    fn preload_next(&self, url: &str, gain: f32) {
        audio::AudioEngine::preload_next(&self.0, url, gain);
    }
    fn clear_preload(&self) {
        audio::AudioEngine::clear_preload(&self.0);
    }
    fn play(&self) {
        audio::AudioEngine::play(&self.0);
    }
    fn pause(&self) {
        audio::AudioEngine::pause(&self.0);
    }
    fn seek(&self, seconds: f64) {
        audio::AudioEngine::seek(&self.0, seconds);
    }
    fn set_gain(&self, gain: f32) {
        audio::AudioEngine::set_gain(&self.0, gain);
    }
    fn stop(&self) {
        audio::AudioEngine::stop(&self.0);
    }
    fn set_crossfade(&self, seconds: f32) {
        audio::AudioEngine::set_crossfade(&self.0, seconds);
    }
    fn set_equalizer(&self, gains_db: [f32; swiftly_queue::equalizer::EQ_BANDS]) {
        audio::AudioEngine::set_equalizer(&self.0, gains_db);
    }
}
