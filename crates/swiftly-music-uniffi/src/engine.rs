//! **The engine's events.** The Rust engine (`swiftly-audio`) runs inside the core and reports what
//! happens as [`AudioEvent`]s straight to the player; the host only supplies the PCM sink
//! (`audio.rs`). The events are exported for tests and for hosts that report their own.

use swiftly_music_vm as vm;

/// Why an item cannot be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FailKind {
    /// The network failed.
    Network,
    /// The file cannot be decoded.
    Decode,
    /// The server has no such file.
    NotFound,
    /// Anything else.
    Other,
}

impl From<FailKind> for vm::FailKind {
    fn from(kind: FailKind) -> Self {
        match kind {
            FailKind::Network => Self::Network,
            FailKind::Decode => Self::Decode,
            FailKind::NotFound => Self::NotFound,
            FailKind::Other => Self::Other,
        }
    }
}

impl From<vm::FailKind> for FailKind {
    fn from(kind: vm::FailKind) -> Self {
        match kind {
            // One sentence for both on the screen; the difference is the player's.
            vm::FailKind::Network | vm::FailKind::Unreachable => Self::Network,
            vm::FailKind::Decode => Self::Decode,
            vm::FailKind::NotFound => Self::NotFound,
            vm::FailKind::Other => Self::Other,
        }
    }
}

/// What the engine reports back (`PlayerVm::engine_event`).
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AudioEvent {
    /// The loaded item is ready to play; `duration` in seconds if the engine knows it.
    Loaded {
        /// Length in seconds.
        duration: Option<f64>,
    },
    /// Sound is running.
    Playing,
    /// The engine stands (after `pause`, or by itself, for example the system paused it).
    Paused,
    /// Playing, but waiting for data.
    Buffering,
    /// The position in seconds, about twice a second while playing.
    Position {
        /// Seconds into the item.
        seconds: f64,
    },
    /// The running item played to its end and there was nothing prepared.
    ItemEnded,
    /// The running item ended and the engine went on with the prepared one by itself.
    AdvancedToPreloaded,
    /// The running item cannot be played.
    Failed {
        /// Why.
        kind: FailKind,
    },
    /// The prepared item cannot be played (the running one is not affected).
    PreloadFailed {
        /// Why.
        kind: FailKind,
    },
}

impl From<AudioEvent> for vm::AudioEvent {
    fn from(event: AudioEvent) -> Self {
        match event {
            AudioEvent::Loaded { duration } => Self::Loaded { duration },
            AudioEvent::Playing => Self::Playing,
            AudioEvent::Paused => Self::Paused,
            AudioEvent::Buffering => Self::Buffering,
            AudioEvent::Position { seconds } => Self::Position(seconds),
            AudioEvent::ItemEnded => Self::ItemEnded,
            AudioEvent::AdvancedToPreloaded => Self::AdvancedToPreloaded,
            AudioEvent::Failed { kind } => Self::Failed(kind.into()),
            AudioEvent::PreloadFailed { kind } => Self::PreloadFailed(kind.into()),
        }
    }
}
