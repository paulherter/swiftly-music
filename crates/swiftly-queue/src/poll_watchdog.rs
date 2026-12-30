//! When a repeated query counts as disturbed, so a placeholder does not stand forever when the
//! server is gone. Port of `Abfragewache.swift`.
//!
//! The device sheet asks for other devices at a steady pace and showed placeholders until the
//! first answer; when the server never answered they stayed for good. After [`TIMEOUT`] without
//! an answer the waiting is over. Failures in a row count as well: after [`FAILURES`] it counts
//! as disturbed even when a list was there before, because that list would be stale.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// No answer yet, the timeout runs.
    Loading,
    /// The last query arrived.
    Present,
    /// Timeout passed or failed too often.
    Disturbed,
}

/// Twelve seconds like the watchdog of the player: longer looks broken even on success.
pub const TIMEOUT: Duration = Duration::from_secs(12);
pub const FAILURES: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollWatchdog {
    state: State,
    in_a_row: u32,
}

impl Default for PollWatchdog {
    fn default() -> Self {
        Self {
            state: State::Loading,
            in_a_row: 0,
        }
    }
}

impl PollWatchdog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn answered(&mut self) {
        self.in_a_row = 0;
        self.state = State::Present;
    }

    pub fn failed(&mut self) {
        self.in_a_row += 1;
        if self.in_a_row >= FAILURES {
            self.state = State::Disturbed;
        }
    }

    /// The timeout is over. Counts only while nothing came at all.
    pub fn timeout_passed(&mut self) {
        if self.state == State::Loading {
            self.state = State::Disturbed;
        }
    }

    /// Wait from the start: "try again", or a fresh look at the sheet.
    pub fn restart(&mut self) {
        self.in_a_row = 0;
        self.state = State::Loading;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_an_answer_disturbed_after_the_timeout_an_answer_resets() {
        let mut w = PollWatchdog::new();
        assert_eq!(w.state(), State::Loading);
        w.failed();
        assert_eq!(w.state(), State::Loading);
        w.timeout_passed();
        assert_eq!(w.state(), State::Disturbed);
        w.answered();
        assert_eq!(w.state(), State::Present);
        w.timeout_passed();
        assert_eq!(w.state(), State::Present);
    }

    #[test]
    fn three_failures_in_a_row_even_after_an_answer() {
        let mut w = PollWatchdog::new();
        w.answered();
        w.failed();
        w.failed();
        assert_eq!(w.state(), State::Present);
        w.failed();
        assert_eq!(w.state(), State::Disturbed);
        w.restart();
        assert_eq!(w.state(), State::Loading);
        w.failed();
        assert_eq!(w.state(), State::Loading);
    }

    #[test]
    fn an_answer_in_between_resets_the_count() {
        let mut w = PollWatchdog::new();
        w.failed();
        w.failed();
        w.answered();
        w.failed();
        w.failed();
        assert_eq!(w.state(), State::Present);
    }

    #[test]
    fn the_timeout_is_twelve_seconds() {
        assert_eq!(TIMEOUT, Duration::from_secs(12));
        assert_eq!(FAILURES, 3);
    }
}
