//! The position per frame, not per report. Port of `Stellenuhr.swift`.
//!
//! The player reports its position only every half second, another device even less often.
//! If the display hung on that, track and handle would move in jerks. The clock calculates in
//! between (last report plus rate times elapsed time) and the reports only correct:
//!
//! - **Small deviations glide** (below [`JUMP_THRESHOLD`]): the difference decays over
//!   [`GLIDE`] seconds, never so fast that the display would run backwards while playing.
//! - **Large deviations jump**: a jump in the song, a song change, or a far-away device.
//! - **A pause stops at once**: the display stays where it is.
//!
//! Time comes from outside (`now`, monotonic, seconds), so the clock needs no real ticker.

/// Above this a deviation jumps instead of gliding.
pub const JUMP_THRESHOLD: f64 = 1.0;
/// A small deviation glides out over at least this many seconds.
pub const GLIDE: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionClock {
    /// The reported position and when it held.
    anchor: f64,
    anchor_time: f64,
    /// 0 in a pause and while buffering, else the playback rate (mostly 1).
    rate: f64,
    /// How far the display was off at the last report; decays.
    deviation: f64,
    decay: f64,
}

impl Default for PositionClock {
    fn default() -> Self {
        Self {
            anchor: 0.0,
            anchor_time: 0.0,
            rate: 0.0,
            deviation: 0.0,
            decay: GLIDE,
        }
    }
}

impl PositionClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn anchor(&self) -> f64 {
        self.anchor
    }

    pub fn anchor_time(&self) -> f64 {
        self.anchor_time
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// The position shown now.
    pub fn position(&self, now: f64) -> f64 {
        let dt = (now - self.anchor_time).max(0.0);
        let rest = self.deviation * (1.0 - dt / self.decay).max(0.0);
        (self.anchor + self.rate * dt + rest).max(0.0)
    }

    /// A report from the player: the position and the rate it runs at (0 = standing). Small
    /// deviations glide, large ones jump.
    pub fn report(&mut self, reported: f64, new_rate: f64, now: f64) {
        let shown = self.position(now);
        let difference = shown - reported;
        self.anchor = reported.max(0.0);
        self.anchor_time = now;
        self.rate = new_rate.max(0.0);
        if difference.abs() < JUMP_THRESHOLD && difference != 0.0 {
            self.deviation = difference;
            // Never backwards: when the display catches up it may lag at most half as fast as
            // it runs. Standing, it glides in the shortest time.
            self.decay = if self.rate > 0.0 {
                GLIDE.max(difference.abs() * 2.0 / self.rate)
            } else {
                GLIDE
            };
        } else {
            self.deviation = 0.0;
        }
        if self.rate == 0.0 && difference.abs() < JUMP_THRESHOLD {
            // In a pause the display stays where it was; the next play catches the small
            // deviation up softly. A jump in the song counts in a pause too.
            self.anchor = shown;
            self.deviation = 0.0;
        }
    }

    /// Stop: stand at once, at the place that is visible right now.
    pub fn stop(&mut self, now: f64) {
        self.anchor = self.position(now);
        self.anchor_time = now;
        self.rate = 0.0;
        self.deviation = 0.0;
    }

    /// Set: a jump, a new song; without gliding there.
    pub fn set(&mut self, position: f64, new_rate: f64, now: f64) {
        self.anchor = position.max(0.0);
        self.anchor_time = now;
        self.rate = new_rate.max(0.0);
        self.deviation = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 120 frames per second.
    const FRAME: f64 = 1.0 / 120.0;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn between_two_reports_it_extrapolates_frame_by_frame() {
        let mut clock = PositionClock::new();
        clock.set(10.0, 1.0, 100.0);
        assert!(near(clock.position(100.25), 10.25));
        assert!(near(clock.position(100.5), 10.5));
        // Double rate, twice as far.
        clock.set(10.0, 2.0, 100.0);
        assert!(near(clock.position(100.5), 11.0));
    }

    #[test]
    fn reports_every_half_second_no_jump_never_backwards() {
        let mut clock = PositionClock::new();
        clock.set(0.0, 1.0, 0.0);
        // The player reports every 0.5 s, sometimes 60 ms behind, sometimes 40 ms ahead.
        let errors = [0.06, -0.04, 0.05, -0.02, 0.0, 0.08, -0.06];
        let mut last = 0.0;
        let mut largest_step: f64 = 0.0;
        let mut t = 0.0;
        for round in 0..28 {
            let report_time = (round + 1) as f64 * 0.5;
            while t + FRAME <= report_time {
                t += FRAME;
                let s = clock.position(t);
                assert!(s >= last - 1e-9, "backwards at {t}: {s} < {last}");
                largest_step = largest_step.max(s - last);
                last = s;
            }
            let before = clock.position(report_time);
            clock.report(report_time - errors[round % errors.len()], 1.0, report_time);
            // The report itself does not move the display.
            assert!(near(clock.position(report_time), before));
        }
        // Per frame at most one and a half times the usual step.
        assert!(largest_step <= FRAME * 1.5 + 1e-9, "step {largest_step}");
    }

    #[test]
    fn a_small_deviation_is_fully_caught_up_after_gliding() {
        let mut clock = PositionClock::new();
        clock.set(5.0, 1.0, 0.0);
        clock.report(5.3, 1.0, 0.0); // reported 0.3 s ahead
        assert!(near(clock.position(0.0), 5.0));
        assert!(near(clock.position(2.0), 7.3));
    }

    #[test]
    fn a_jump_in_the_song_jumps_at_once_in_a_pause_too() {
        let mut clock = PositionClock::new();
        clock.set(30.0, 1.0, 0.0);
        clock.report(90.0, 1.0, 1.0);
        assert!(near(clock.position(1.0), 90.0));
        clock.report(90.2, 0.0, 1.2);
        clock.report(10.0, 0.0, 2.0);
        assert!(near(clock.position(5.0), 10.0));
    }

    #[test]
    fn a_pause_stands_at_once_where_the_display_is() {
        let mut clock = PositionClock::new();
        clock.set(20.0, 1.0, 0.0);
        clock.stop(1.0);
        assert!(near(clock.position(1.0), 21.0));
        assert!(near(clock.position(9.0), 21.0));
        // The report of the pause is 50 ms off: the display stands.
        clock.report(20.95, 0.0, 1.1);
        assert!(near(clock.position(3.0), 21.0));
        // On: from there, softly towards the report.
        clock.report(20.95, 1.0, 3.0);
        assert!(near(clock.position(3.0), 21.0));
        assert!(near(clock.position(5.0), 22.95));
    }

    #[test]
    fn never_below_zero() {
        let mut clock = PositionClock::new();
        clock.set(0.1, 1.0, 0.0);
        clock.report(0.0, 1.0, 0.05);
        assert!(clock.position(0.05) >= 0.0);
    }
}
