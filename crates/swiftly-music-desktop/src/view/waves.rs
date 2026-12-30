//! The waves beside the song that plays: the symbol `audio-lines`, moving while music is heard. The numbers are the same on
//! every system (`PlayingWaves` on Android and Apple).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use swiftly_ui::lines::Lines;

const GRID: f32 = 24.0;
const STROKE: f32 = 1.9;
/// From rest to the full movement and back.
const BLEND_MS: f64 = 300.0;
/// Thirty pictures a second.
const STEP_MS: f64 = 33.0;

/// `[x, middle, length at rest, shortest, longest, seconds of a wave, where it starts]` on the grid.
const LINES: [[f32; 7]; 6] = [
    [2.0, 11.5, 3.0, 2.0, 7.0, 0.90, 0.0],
    [6.0, 11.5, 11.0, 5.0, 14.0, 1.10, 2.1],
    [10.0, 12.0, 18.0, 8.0, 18.0, 0.82, 4.0],
    [14.0, 11.5, 7.0, 4.0, 13.0, 1.02, 1.0],
    [18.0, 11.5, 13.0, 6.0, 16.0, 0.88, 5.1],
    [22.0, 11.5, 3.0, 2.0, 7.0, 1.16, 3.0],
];

/// The lines `seconds` into the movement; `moving` 0 is the symbol at rest, 1 the whole wave.
fn lines(seconds: f64, moving: f32) -> [[f32; 3]; 6] {
    LINES.map(|[x, middle, rest, low, high, period, phase]| {
        let turn = (seconds / f64::from(period)).fract() as f32 * std::f32::consts::TAU + phase;
        let wave = low + (high - low) * (0.5 + 0.5 * turn.sin());
        [
            x / GRID,
            middle / GRID,
            (rest + (wave - rest) * moving) / GRID,
        ]
    })
}

/// One clock for every mark in the window.
#[derive(Clone)]
pub(crate) struct Waves {
    lines: Rc<Lines>,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    seconds: f64,
    moving: f32,
    runs: bool,
    last: Option<f64>,
}

impl Default for Waves {
    fn default() -> Self {
        Self {
            lines: Rc::new(Lines {
                at: Cell::new(lines(0.0, 0.0)),
                width: STROKE / GRID,
                color: Cell::new(swiftly_ui::components::color(super::kit::accent())),
                seen: Cell::new(false),
            }),
            state: Rc::default(),
        }
    }
}

impl Waves {
    /// Before the picture at `now`: `runs` while music is heard and things may move.
    pub(crate) fn follow(&self, now: f64, runs: bool) {
        let mut s = self.state.borrow_mut();
        // The time while nobody saw them does not count.
        let step = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 100.0));
        s.runs = runs;
        let way = (step / BLEND_MS) as f32;
        s.moving = if runs { s.moving + way } else { s.moving - way }.clamp(0.0, 1.0);
        s.seconds += step / 1000.0;
        s.last = (runs || s.moving > 0.0).then_some(now);
        self.lines.at.set(lines(s.seconds, s.moving));
        self.lines
            .color
            .set(swiftly_ui::components::color(super::kit::accent()));
        self.lines.seen.set(false);
    }

    /// When the next picture is due; `None` while they rest or stand outside the window.
    pub(crate) fn next(&self, now: f64) -> Option<f64> {
        let s = self.state.borrow();
        (self.lines.seen.get() && (s.runs || s.moving > 0.0)).then_some(now + STEP_MS)
    }

    pub(crate) fn lines(&self) -> Rc<Lines> {
        Rc::clone(&self.lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_they_are_the_symbol_and_ask_for_nothing() {
        let w = Waves::default();
        w.follow(0.0, false);
        w.lines.seen.set(true);
        assert_eq!(w.next(0.0), None);
        assert_eq!(w.lines.at.get()[2], [10.0 / GRID, 0.5, 18.0 / GRID]);
    }

    #[test]
    fn they_move_only_where_they_are_seen_and_come_back_to_rest() {
        let w = Waves::default();
        for i in 0..20 {
            w.follow(f64::from(i) * STEP_MS, true);
        }
        assert_eq!(w.next(700.0), None, "outside the window");
        w.lines.seen.set(true);
        assert_eq!(w.next(700.0), Some(700.0 + STEP_MS));
        assert_ne!(w.lines.at.get(), lines(0.0, 0.0));
        for i in 20..40 {
            w.follow(f64::from(i) * STEP_MS, false);
        }
        w.lines.seen.set(true);
        assert_eq!(w.next(1400.0), None);
        assert_eq!(w.lines.at.get(), lines(0.0, 0.0));
    }

    #[test]
    fn no_line_leaves_the_square() {
        for i in 0..400 {
            for [_, middle, length] in lines(f64::from(i) * 0.05, 1.0) {
                let half = (length + STROKE / GRID) / 2.0;
                assert!(middle - half >= 0.0 && middle + half <= 1.0);
            }
        }
    }
}
