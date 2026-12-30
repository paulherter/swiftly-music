//! Audio engine of the Swiftly Music core.
//!
//! - [`source`]: `Read + Seek` over HTTP `Range` requests with read-ahead and retries.
//! - decode (private): Symphonia (FLAC, ALAC, MP3, AAC, Vorbis, WAV, AIFF, PCM; Opus through libopus
//!   with the `opus` feature) into interleaved `f32`.
//! - [`pcm`]: one lock-free sample ring for the whole queue; items follow each other sample by sample
//!   (gapless), seeks flush by epoch.
//! - [`engine`]: [`RustEngine`] implements the core's `AudioEngine` seam; platforms add a [`PcmSink`].

mod decode;
pub mod engine;
pub mod eq;
mod mp4edit;
pub mod pcm;
mod pieces;
mod pipeline;
mod progressive;
pub mod source;

pub use engine::{EngineConfig, EventSink, PcmSink, RustEngine};
pub use pcm::{PcmChunk, PcmFormat, PcmReader, PullInfo, PullStatus};
#[cfg(feature = "net")]
pub use source::TransportFetcher;
pub use source::{
    ByteStream, Chunk, FetchError, FileFetcher, Patience, RangeBody, RangeFetcher, RangeSource,
    SchemeFetcher, SourceConfig, SourceStatus,
};
pub use swiftly_queue::player::{AudioEngine, AudioEvent, FailKind};

/// What the threads tell the event controller (private; the controller turns them into [`AudioEvent`]s).
pub(crate) enum Notice {
    Opened {
        epoch: u64,
        duration: Option<f64>,
        format: PcmFormat,
    },
    Failed {
        epoch: u64,
        kind: FailKind,
    },
    PreloadFailed {
        kind: FailKind,
    },
    Advanced {
        epoch: u64,
        item: u64,
    },
    Ended {
        epoch: u64,
    },
    Starved {
        epoch: u64,
    },
    Flowing {
        epoch: u64,
    },
    Pause,
    Stopped {
        epoch: u64,
    },
    Quit,
}
