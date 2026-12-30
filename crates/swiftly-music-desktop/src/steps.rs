//! A slider with whole steps (`StepSlider` of the Apple app): the crossfade and the bands of the equalizer.

/// The knob of a slider.
pub const KNOB: f32 = 22.0;
/// How far the pointer moves before the slider follows it: a mere click changes nothing.
const DECISION: f32 = 8.0;

/// The steps of one slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    /// The lowest step.
    pub least: i32,
    /// The highest step.
    pub most: i32,
    /// It stands upright, its lowest step at the bottom.
    pub upright: bool,
}

impl Steps {
    /// Where a step is, from 0 to 1.
    pub fn share(self, step: i32) -> f32 {
        let span = (self.most - self.least).max(1);
        ((step - self.least) as f32 / span as f32).clamp(0.0, 1.0)
    }

    /// The step at a share.
    pub fn step(self, share: f32) -> i32 {
        let span = (self.most - self.least).max(1);
        self.least + (share.clamp(0.0, 1.0) * span as f32).round() as i32
    }

    /// Where the knob begins in a slider of `length`, from its left or upper end.
    pub fn knob_at(self, share: f32, length: f32) -> f32 {
        let along = if self.upright { 1.0 - share } else { share };
        along.clamp(0.0, 1.0) * (length - KNOB).max(0.0)
    }

    /// The share of a knob whose middle is `along` points from the left or upper end of a slider of `length`.
    pub fn share_at(self, along: f32, length: f32) -> f32 {
        let share = ((along - KNOB / 2.0) / (length - KNOB).max(1.0)).clamp(0.0, 1.0);
        if self.upright { 1.0 - share } else { share }
    }
}

/// A press on a slider and what became of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    from: (f32, f32),
    /// From the pointer to the middle of the knob; 0 for a press beside the knob, which then comes to the pointer.
    grip: f32,
    follows: bool,
}

impl Pull {
    /// The button went down at `from`; the middle of the knob was `knob` points along the slider, the pointer `along`.
    pub fn new(from: (f32, f32), along: f32, knob: f32) -> Self {
        let off = knob - along;
        Self {
            from,
            grip: if off.abs() <= KNOB { off } else { 0.0 },
            follows: false,
        }
    }

    /// Whether the slider follows the pointer, now that it is at `to`.
    pub fn follows(&mut self, to: (f32, f32), upright: bool) -> bool {
        let (dx, dy) = ((to.0 - self.from.0).abs(), (to.1 - self.from.1).abs());
        self.follows |= if upright { dy } else { dx } >= DECISION;
        self.follows
    }

    /// Where the middle of the knob belongs for a pointer `along` points along the slider.
    pub fn knob(&self, along: f32) -> f32 {
        along + self.grip
    }
}

/// So long the slider over the loudspeaker stays for the pointer's way from one to the other.
const WAY_MS: f64 = 250.0;

/// Whether the slider over the loudspeaker is up: while the pointer is on either of them, and a moment longer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Raised {
    speaker: bool,
    slider: bool,
    until: f64,
}

impl Raised {
    /// The pointer came onto (`on`) or left the loudspeaker, or with `slider` the slider over it.
    pub fn pointer(&mut self, slider: bool, on: bool, now: f64) {
        if slider {
            self.slider = on;
        } else {
            self.speaker = on;
        }
        self.until = now + WAY_MS;
    }

    /// Whether the slider is up at `now`.
    pub fn up(&self, now: f64) -> bool {
        self.speaker || self.slider || now < self.until
    }

    /// When it goes without news.
    pub fn next(&self, now: f64) -> Option<f64> {
        (!self.speaker && !self.slider && now < self.until).then_some(self.until)
    }
}
