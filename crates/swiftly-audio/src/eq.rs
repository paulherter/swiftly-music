//! The ten-band equalizer: peaking biquads (RBJ cookbook), one octave apart from 31 Hz to 16 kHz,
//! behind the sample ring's reader and after ReplayGain.
//!
//! - **Off is exact.** With all gains at zero (and no fade in progress) `process` returns without
//!   touching a sample, so a lossless file reaches the DAC bit for bit.
//! - **Headroom.** The curve's strongest boost (read from the real frequency response of the whole
//!   cascade, not just the largest band) is taken off in front of the filters, so a full-scale
//!   sine cannot clip. A hard clamp stays as a last guard against a broadband transient.
//! - **Rate.** Coefficients belong to one sample rate; `configure` recomputes them when the rate
//!   changes. Bands too close to Nyquist (above 0.45 of the rate) are skipped.
//! - **Switching.** Changing the curve keeps the filter state; switching on or off blends dry and
//!   wet over 10 ms so there is no click.

use std::f64::consts::PI;

use swiftly_queue::equalizer::{EQ_BANDS, EQ_FREQS_HZ, EqGains};

/// Quality factor of every band (about one octave wide).
const Q: f64 = std::f64::consts::SQRT_2;
/// Bands above this fraction of the sample rate are skipped.
const MAX_BAND_RATIO: f64 = 0.45;
/// Length of the dry/wet blend when the equalizer is switched on or off.
const BLEND_S: f64 = 0.010;
/// Extra safety on the computed headroom, in dB.
const HEADROOM_MARGIN_DB: f64 = 0.1;

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    const IDENTITY: Biquad = Biquad {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// Peaking filter of the RBJ cookbook.
    fn peaking(freq: f64, gain_db: f64, rate: f64) -> Biquad {
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / rate;
        let alpha = w0.sin() / (2.0 * Q);
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// |H| at `freq`.
    fn magnitude(&self, freq: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * freq / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        ((num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im)).sqrt()
    }
}

/// The filter chain of one stream.
pub struct Equalizer {
    gains: EqGains,
    rate: u32,
    channels: usize,
    bands: Vec<Biquad>,
    /// Linear factor in front of the filters (auto headroom).
    pre: f64,
    /// Transposed direct form II state: two values per band and channel.
    state: Vec<[f64; 2]>,
    /// 0 = dry (bypass), 1 = fully filtered.
    wet: f64,
    wet_target: f64,
    clipped: u64,
}

impl Default for Equalizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Equalizer {
    /// A bypassed equalizer.
    pub fn new() -> Self {
        Self {
            gains: [0.0; EQ_BANDS],
            rate: 0,
            channels: 0,
            bands: Vec::new(),
            pre: 1.0,
            state: Vec::new(),
            wet: 0.0,
            wet_target: 0.0,
            clipped: 0,
        }
    }

    /// The curve in use.
    pub fn gains(&self) -> EqGains {
        self.gains
    }

    /// How many samples the last-resort clamp had to hold since the start (a sign that the headroom
    /// was not enough for the material).
    pub fn clipped(&self) -> u64 {
        self.clipped
    }

    /// The auto headroom of the current curve in dB (zero or negative): what is taken off in front
    /// of the filters.
    pub fn headroom_db(&self) -> f64 {
        20.0 * self.pre.log10()
    }

    /// Whether anything is filtered now (or still blending out).
    pub fn active(&self) -> bool {
        self.wet > 0.0 || self.wet_target > 0.0
    }

    /// Sets the curve, the sample rate and the channel count. Cheap when nothing changed. A new
    /// rate or channel count recomputes the coefficients and clears the filter memory.
    pub fn configure(&mut self, gains: &EqGains, rate: u32, channels: usize) {
        let flat = gains.iter().all(|g| *g == 0.0);
        let format_changed = rate != self.rate || channels != self.channels;
        if !format_changed && *gains == self.gains {
            return;
        }
        self.gains = *gains;
        self.wet_target = if flat { 0.0 } else { 1.0 };
        if format_changed {
            self.rate = rate;
            self.channels = channels;
            self.state.clear();
        }
        if flat {
            // Keep the old coefficients while the blend runs out, then the state is stale anyway.
            return;
        }
        self.recompute();
        if self.state.len() != self.bands.len() * channels {
            self.state = vec![[0.0; 2]; self.bands.len() * channels];
        }
        if self.wet == 0.0 {
            // Coming from bypass: start from silence in the filters.
            self.state.iter_mut().for_each(|s| *s = [0.0; 2]);
        }
    }

    /// Forgets the filter memory (a seek or a new item: the old tail must not ring into the new sound).
    pub fn reset(&mut self) {
        self.state.iter_mut().for_each(|s| *s = [0.0; 2]);
    }

    fn recompute(&mut self) {
        let rate = f64::from(self.rate.max(1));
        self.bands = EQ_FREQS_HZ
            .iter()
            .zip(self.gains)
            .map(|(f, g)| {
                let f = f64::from(*f);
                if g == 0.0 || f > MAX_BAND_RATIO * rate {
                    Biquad::IDENTITY
                } else {
                    Biquad::peaking(f, f64::from(g), rate)
                }
            })
            .collect();
        // Auto headroom: the strongest boost of the whole cascade.
        let mut peak = 1.0f64;
        let probes = EQ_FREQS_HZ
            .iter()
            .map(|f| f64::from(*f))
            .chain((0..256).map(|i| 20.0 * 1000f64.powf(f64::from(i) / 255.0)));
        for f in probes.filter(|f| *f < rate / 2.0) {
            let h: f64 = self.bands.iter().map(|b| b.magnitude(f, rate)).product();
            peak = peak.max(h);
        }
        self.pre = 10f64
            .powf(-(20.0 * peak.log10() + HEADROOM_MARGIN_DB) / 20.0)
            .min(1.0);
        if peak <= 1.0 {
            self.pre = 1.0;
        }
    }

    /// Filters `buf` (interleaved, `channels` per frame) in place. Does nothing at all while off.
    pub fn process(&mut self, buf: &mut [f32]) {
        if self.wet == 0.0 && self.wet_target == 0.0 {
            return;
        }
        let ch = self.channels;
        if ch == 0 || self.bands.is_empty() || self.state.len() != self.bands.len() * ch {
            self.wet = self.wet_target;
            return;
        }
        let step = 1.0 / (f64::from(self.rate.max(1)) * BLEND_S).max(1.0);
        let nb = self.bands.len();
        for frame in buf.chunks_exact_mut(ch) {
            if self.wet != self.wet_target {
                self.wet = if self.wet < self.wet_target {
                    (self.wet + step).min(self.wet_target)
                } else {
                    (self.wet - step).max(self.wet_target)
                };
            }
            for (c, sample) in frame.iter_mut().enumerate() {
                let dry = f64::from(*sample);
                let mut x = dry * self.pre;
                let states = &mut self.state[c * nb..(c + 1) * nb];
                for (band, s) in self.bands.iter().zip(states.iter_mut()) {
                    let y = band.b0 * x + s[0];
                    s[0] = band.b1 * x - band.a1 * y + s[1];
                    s[1] = band.b2 * x - band.a2 * y;
                    x = y;
                }
                let mixed = if self.wet >= 1.0 {
                    x
                } else {
                    dry + self.wet * (x - dry)
                };
                let mut out = mixed as f32;
                if out > 1.0 {
                    out = 1.0;
                    self.clipped += 1;
                } else if out < -1.0 {
                    out = -1.0;
                    self.clipped += 1;
                }
                *sample = out;
            }
        }
        if self.wet == 0.0 && self.wet_target == 0.0 {
            self.state.iter_mut().for_each(|s| *s = [0.0; 2]);
        }
    }
}
