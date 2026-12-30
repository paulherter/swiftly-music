//! When to ask, and when a speaker counts as not starting (`Sonosmodell`, `Sonosanlauf`).

use super::rules::{Status, Transport};

/// Poll pace while the app is in front (seconds).
pub const POLL_FOREGROUND: f64 = 1.0;
/// Poll pace in the background, where only the silent loop keeps the app awake: enough for a song
/// change on the lock screen, kind to battery and network (seconds).
pub const POLL_BACKGROUND: f64 = 5.0;
/// The group list while the sheet is open (seconds).
pub const TOPOLOGY_EVERY: f64 = 2.5;
/// How long a speaker may take to start (seconds).
pub const START_TIMEOUT: f64 = 12.0;

/// The pace of the playback poll.
pub fn poll_every(foreground: bool) -> f64 {
    if foreground {
        POLL_FOREGROUND
    } else {
        POLL_BACKGROUND
    }
}

/// **Does the speaker reach the server?** One notices only when playing: it accepts the address,
/// tries, and stands still after a few seconds. If it does not play after [`START_TIMEOUT`], that
/// was it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StartWatch {
    since: Option<f64>,
}

impl StartWatch {
    /// A watch that waits for nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Playing was asked for (`now` in seconds).
    pub fn started(&mut self, now: f64) {
        self.since = Some(now);
    }

    /// Pause or letting go: stop waiting.
    pub fn end(&mut self) {
        self.since = None;
    }

    /// Whether it is waiting.
    pub fn waiting(&self) -> bool {
        self.since.is_some()
    }

    /// `true` once, if the speaker does not play after the timeout; then it is quiet.
    pub fn failed(&mut self, status: &Status, now: f64) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        if status.state == Transport::Playing && status.position > 0.0 {
            self.since = None;
            return false;
        }
        if now - since < START_TIMEOUT {
            return false;
        }
        self.since = None;
        status.state != Transport::Playing
    }
}
