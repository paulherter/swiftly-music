//! **When the window draws although nothing happened**: the clock of the player, the cursor in a field, a line of the lyrics.

/// The planned moment. Most moments are asked for as "the next one after now", so whoever asks again when it has come only
/// hears of the one after it. The plan is therefore kept until the window has drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WakePlan {
    planned: Option<f64>,
}

impl WakePlan {
    /// `next`: the next moment as seen from `now`. Says whether a frame is due, and until when the window may sleep; a frame
    /// that does not come is asked for again after `retry`.
    pub fn plan(&mut self, now: f64, next: Option<f64>, retry: f64) -> (bool, Option<f64>) {
        let at = match (self.planned, next) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let due = at.is_some_and(|t| t <= now);
        self.planned = if due { Some(now + retry) } else { at };
        (due, self.planned)
    }

    /// A frame is drawn: what was planned is done.
    pub fn drawn(&mut self) {
        self.planned = None;
    }
}
