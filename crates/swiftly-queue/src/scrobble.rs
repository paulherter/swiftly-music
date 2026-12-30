//! When a song counts as heard, and how long it was really heard. Port of `Scrobbleregel.swift`
//! (`Scrobbleregel`, `Hoerzeit`).
//!
//! After half of it or after four minutes, whichever comes first: the Last.fm rule, which
//! Navidrome's count follows as well.

/// Four minutes.
pub const AT_MOST: f64 = 240.0;

/// The threshold for a song of this length; without a known length the four minutes apply.
pub fn threshold(duration: Option<f64>) -> f64 {
    match duration {
        Some(d) if d > 0.0 => AT_MOST.min(d / 2.0),
        _ => AT_MOST,
    }
}

pub fn reached(heard: f64, duration: Option<f64>) -> bool {
    heard >= threshold(duration)
}

/// The really heard time of one song.
///
/// Not the position: whoever seeks to the end did not hear the song. Only what passes between
/// two measurements while running counts, and only in small steps: a jump forward or back drops
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ListenTime {
    heard: f64,
    last: Option<f64>,
}

impl ListenTime {
    /// Larger than this is no progress but a jump. The measurement comes twice a second; three
    /// seconds leave room for a stalling main loop.
    pub const LARGEST_STEP: f64 = 3.0;

    pub fn new() -> Self {
        Self::default()
    }

    /// Seconds heard so far.
    pub fn heard(&self) -> f64 {
        self.heard
    }

    /// A new position. Counts only while playing.
    pub fn measure(&mut self, position: f64, playing: bool) {
        let last = self.last.replace(position);
        if !playing {
            return;
        }
        let Some(last) = last else { return };
        let step = position - last;
        if step > 0.0 && step <= Self::LARGEST_STEP {
            self.heard += step;
        }
    }

    /// After a jump: measure anew from here.
    pub fn jumped_to(&mut self, position: f64) {
        self.last = Some(position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_or_four_minutes_whichever_comes_first() {
        assert_eq!(threshold(Some(300.0)), 150.0);
        assert_eq!(threshold(Some(600.0)), 240.0);
        assert_eq!(threshold(None), 240.0);
        assert_eq!(threshold(Some(0.0)), 240.0);
        assert!(!reached(149.0, Some(300.0)));
        assert!(reached(150.0, Some(300.0)));
        assert!(reached(240.0, Some(3600.0)));
    }

    /// Whoever seeks to the end did not hear the song.
    #[test]
    fn listen_time_counts_heard_time_no_jump_and_no_pause() {
        let mut h = ListenTime::new();
        h.measure(0.0, true);
        h.measure(0.5, true);
        h.measure(1.0, true);
        assert_eq!(h.heard(), 1.0);
        // A jump forward does not count.
        h.measure(200.0, true);
        assert_eq!(h.heard(), 1.0);
        h.measure(200.5, true);
        assert_eq!(h.heard(), 1.5);
        // In a pause nothing counts.
        h.measure(201.0, false);
        assert_eq!(h.heard(), 1.5);
        // Seeking back does not count either, afterwards it goes on.
        h.jumped_to(10.0);
        h.measure(10.5, true);
        assert_eq!(h.heard(), 2.0);
    }

    #[test]
    fn a_step_of_exactly_three_seconds_counts_more_does_not() {
        let mut h = ListenTime::new();
        h.measure(0.0, true);
        h.measure(3.0, true);
        assert_eq!(h.heard(), 3.0);
        h.measure(6.5, true);
        assert_eq!(h.heard(), 3.0);
        h.measure(6.0, true);
        assert_eq!(h.heard(), 3.0);
    }
}
