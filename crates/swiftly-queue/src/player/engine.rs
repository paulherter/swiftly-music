//! The engine seam of the audio player: the [`AudioEngine`] trait, the [`EngineCommand`]s the
//! state machine emits for it, and the [`AudioEvent`]s a host feeds back.
//!
//! No implementation lives here. Hosts implement the trait later (Apple: AVFoundation, desktop:
//! libmpv with `vid=no`, Android: decided in the Android port). Like the video
//! `PlaybackEngine`, every command returns at once and results come back as events.
//!
//! Contract an engine keeps, so the state machine can stay simple:
//! - `load` replaces the running item and drops a preloaded one. The engine starts paused and
//!   answers [`AudioEvent::Loaded`] when it is ready (also after a load that failed to start:
//!   then [`AudioEvent::Failed`]). A `load` of the url that is already preloaded may reuse the
//!   buffered item (a manual "next" is then as quick as a gapless one).
//! - `preload_next` prepares one item behind the running one for a gapless change. When the
//!   running item ends and a preloaded one exists, the engine plays it at once and sends
//!   [`AudioEvent::AdvancedToPreloaded`]; without one it sends [`AudioEvent::ItemEnded`].
//! - When only the line failed it plays what it still has, then reports the last position and the failure,
//!   and keeps its output open: a new `load` of the same place follows, or a `stop`.
//! - It never delivers events of an item that a newer `load` or `stop` replaced, and after a
//!   `seek` no position from before the jump.

/// Why an item failed, as far as the engine can tell. The machine skips a failed item (at most three
/// in a row), except after [`FailKind::Unreachable`]: it stays at that one and loads it again after a while.
/// The kind is also for the message the shell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// The server answered with a failure of its own (a file it cannot convert). The engine has asked again
    /// already, and other songs may be fine.
    Network,
    /// The server gave no answer at all (no network, refused, dropped, or nothing in time), or its gateway
    /// answered for it (502, 503, 504). Every other song
    /// of it would fail the same way, so only songs on the device are worth a try.
    Unreachable,
    Decode,
    NotFound,
    Other,
}

/// What the machine tells the engine to do.
pub trait AudioEngine: Send + Sync {
    /// Opens the item at `start_s` (paused) with the volume `gain` (0..4: loudness levelling and
    /// user volume already applied; above 1 only for a song with a known peak).
    fn load(&self, url: &str, start_s: f64, gain: f32);
    /// Prepares the item that follows the running one.
    fn preload_next(&self, url: &str, gain: f32);
    /// Drops the prepared item (the next one changed or is not wanted any more).
    fn clear_preload(&self);
    fn play(&self);
    fn pause(&self);
    /// Seeks in the running item, exactly (seconds).
    fn seek(&self, seconds: f64);
    /// New volume of the running item (0..1).
    fn set_gain(&self, gain: f32);
    /// Stops and drops everything (running and prepared item).
    fn stop(&self);
    /// Length in seconds of the fade from the running item into the prepared one at the natural end
    /// of the running item; 0 = exact gapless (the default). It applies to the next change only as
    /// far as the engine has not started it yet, so the host sends it before each `preload_next`.
    /// A manual skip never fades. An engine without crossfade ignores it.
    fn set_crossfade(&self, _seconds: f32) {}
    /// The equalizer curve in dB for [`crate::equalizer::EQ_FREQS_HZ`]; all zero = bypassed, the
    /// samples then stay bit-exact. An engine without equalizer ignores it.
    fn set_equalizer(&self, _gains_db: crate::equalizer::EqGains) {}
}

/// One call on an [`AudioEngine`] as a value, so the machine stays pure and tests can read it.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineCommand {
    Load {
        url: String,
        start_s: f64,
        gain: f32,
    },
    PreloadNext {
        url: String,
        gain: f32,
    },
    ClearPreload,
    Play,
    Pause,
    Seek(f64),
    SetGain(f32),
    Stop,
}

impl EngineCommand {
    /// Performs the command on a real engine.
    pub fn apply(&self, engine: &dyn AudioEngine) {
        match self {
            EngineCommand::Load { url, start_s, gain } => engine.load(url, *start_s, *gain),
            EngineCommand::PreloadNext { url, gain } => engine.preload_next(url, *gain),
            EngineCommand::ClearPreload => engine.clear_preload(),
            EngineCommand::Play => engine.play(),
            EngineCommand::Pause => engine.pause(),
            EngineCommand::Seek(s) => engine.seek(*s),
            EngineCommand::SetGain(g) => engine.set_gain(*g),
            EngineCommand::Stop => engine.stop(),
        }
    }
}

/// What the engine tells the machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioEvent {
    /// The loaded item is ready to play; `duration` in seconds if the engine knows it.
    Loaded { duration: Option<f64> },
    /// Sound is running.
    Playing,
    /// The engine stands (after `pause`, or by itself, for example the system paused it).
    Paused,
    /// Playing, but waiting for data.
    Buffering,
    /// The position in seconds, about twice a second while playing.
    Position(f64),
    /// The running item played to its end and there was nothing prepared.
    ItemEnded,
    /// The running item ended and the engine went on with the prepared one by itself.
    AdvancedToPreloaded,
    /// The running item cannot be played.
    Failed(FailKind),
    /// The prepared item cannot be played (the running one is not affected).
    PreloadFailed(FailKind),
}
