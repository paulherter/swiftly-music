//! Sample rate conversion: a windowed-sinc polyphase filter with an exact rational ratio.
//!
//! Every pair of common audio rates is a small fraction (44100 to 48000 = 160/147), so each output
//! frame has one of `up` precomputed filters and lands exactly where it belongs: no drift, and the
//! length of the output follows from the length of the input. Pass band up to 92 % of the lower
//! Nyquist frequency (20.3 kHz for 44.1 kHz), about 100 dB down from the Nyquist frequency on.

use std::f64::consts::PI;

/// Zero crossings on each side of the filter's centre (at the lower of the two rates).
const HALF: usize = 80;
/// Kaiser window shape for about 100 dB.
const BETA: f64 = 10.06;
/// Middle of the transition band as a share of the lower Nyquist frequency.
const CUTOFF: f64 = 0.96;

/// Converts interleaved frames from one rate to another. Keeps its state between calls.
#[derive(Debug, Clone)]
pub struct Resampler {
    channels: usize,
    up: usize,
    down: usize,
    /// Input frames each filter covers (even).
    taps: usize,
    /// `up` filters of `taps` coefficients.
    coeffs: Vec<f32>,
    /// Input frames that later output still needs, interleaved.
    history: Vec<f32>,
    /// First input frame (in `history`) of the next output frame's window.
    at: usize,
    /// Which filter the next output frame uses.
    phase: usize,
    frames_in: u64,
    frames_out: u64,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Modified Bessel function of the first kind, order 0.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-17 {
        term *= (x / (2.0 * k)) * (x / (2.0 * k));
        sum += term;
        k += 1.0;
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

impl Resampler {
    /// `None` when the rates are equal (or one is zero).
    pub fn new(from: u32, to: u32, channels: u16) -> Option<Self> {
        if from == to || from == 0 || to == 0 {
            return None;
        }
        let g = gcd(from, to);
        let (up, down) = ((to / g) as usize, (from / g) as usize);
        // Going down, the filter must cut at the lower output Nyquist: longer in input frames.
        let ratio = (to as f64 / from as f64).min(1.0);
        let half = (HALF as f64 / ratio).ceil() as usize;
        let taps = 2 * half;
        let cutoff = ratio * CUTOFF;
        let window_norm = bessel_i0(BETA);
        let mut coeffs = Vec::with_capacity(up * taps);
        let mut filter = vec![0.0f64; taps];
        for phase in 0..up {
            let offset = phase as f64 / up as f64;
            for (k, c) in filter.iter_mut().enumerate() {
                // Distance from the output frame to this input frame.
                let d = k as f64 - (half as f64 - 1.0) - offset;
                let w = (1.0 - (d / half as f64).powi(2)).max(0.0).sqrt();
                *c = sinc(cutoff * d) * bessel_i0(BETA * w) / window_norm;
            }
            // Each filter passes a constant unchanged, so the phases do not modulate the level.
            let sum: f64 = filter.iter().sum();
            coeffs.extend(filter.iter().map(|c| (c / sum) as f32));
        }
        let mut r = Self {
            channels: usize::from(channels.max(1)),
            up,
            down,
            taps,
            coeffs,
            history: Vec::new(),
            at: 0,
            phase: 0,
            frames_in: 0,
            frames_out: 0,
        };
        r.reset();
        Some(r)
    }

    /// Forgets everything (a seek): the next input frame is the first one again.
    pub fn reset(&mut self) {
        // Silence before the start, so that the first output frame sits on the first input frame.
        self.history.clear();
        self.history
            .resize((self.taps / 2 - 1) * self.channels, 0.0);
        self.at = 0;
        self.phase = 0;
        self.frames_in = 0;
        self.frames_out = 0;
    }

    /// Input frames taken whose output has not been produced yet.
    pub fn held_frames(&self) -> f64 {
        (self.frames_in as f64 - self.frames_out as f64 * self.down as f64 / self.up as f64)
            .max(0.0)
    }

    /// Takes whole frames and appends the output that is ready.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.frames_in += (input.len() / self.channels) as u64;
        self.history.extend_from_slice(input);
        self.run(u64::MAX, out);
    }

    /// The input has ended: appends the rest and starts over.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let total = (self.frames_in * self.up as u64).div_ceil(self.down as u64);
        let silence = self.history.len() + (self.taps + self.down / self.up + 1) * self.channels;
        self.history.resize(silence, 0.0);
        self.run(total, out);
        self.reset();
    }

    /// Produces output while the window is filled, up to `limit` frames in all.
    fn run(&mut self, limit: u64, out: &mut Vec<f32>) {
        let ch = self.channels;
        let have = self.history.len() / ch;
        while self.at + self.taps <= have && self.frames_out < limit {
            let filter = &self.coeffs[self.phase * self.taps..][..self.taps];
            let window = &self.history[self.at * ch..][..self.taps * ch];
            for c in 0..ch {
                let mut sum = 0.0f64;
                for (g, frame) in filter.iter().zip(window.chunks_exact(ch)) {
                    sum += f64::from(*g) * f64::from(frame[c]);
                }
                out.push(sum as f32);
            }
            self.frames_out += 1;
            self.phase += self.down;
            self.at += self.phase / self.up;
            self.phase %= self.up;
        }
        let done = self.at.min(have);
        self.history.drain(..done * ch);
        self.at -= done;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn sine(rate: u32, freq: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| (0.5 * (2.0 * PI * freq * n as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn convert(from: u32, to: u32, input: &[f32]) -> Vec<f32> {
        let mut r = Resampler::new(from, to, 1).unwrap();
        let mut out = Vec::new();
        r.process(input, &mut out);
        r.finish(&mut out);
        out
    }

    #[test]
    fn equal_rates_need_no_filter() {
        assert!(Resampler::new(44_100, 44_100, 2).is_none());
    }

    #[test]
    fn a_tone_keeps_its_place_level_and_length() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (44_100, 96_000),
            (192_000, 44_100),
            (22_050, 48_000),
        ] {
            let frames = from as usize / 4;
            let out = convert(from, to, &sine(from, 1000.0, frames));
            assert_eq!(
                out.len(),
                (frames as u64 * u64::from(to)).div_ceil(u64::from(from)) as usize
            );
            let want = sine(to, 1000.0, out.len());
            // The edges ring against the silence around the tone.
            for n in to as usize / 100..out.len() - to as usize / 100 {
                assert!(
                    (out[n] - want[n]).abs() < 5e-5,
                    "{from}->{to} at {n}: {} {}",
                    out[n],
                    want[n]
                );
            }
        }
    }

    #[test]
    fn what_the_lower_rate_cannot_hold_is_removed() {
        let out = convert(96_000, 44_100, &sine(96_000, 30_000.0, 24_000));
        let middle = &out[1000..out.len() - 1000];
        assert!(middle.iter().all(|s| s.abs() < 5e-5));
    }

    #[test]
    fn block_sizes_do_not_change_the_result() {
        let input: Vec<f32> = sine(44_100, 440.0, 3000)
            .into_iter()
            .flat_map(|s| [s, -s])
            .collect();
        let mut whole = Vec::new();
        let mut r = Resampler::new(44_100, 48_000, 2).unwrap();
        r.process(&input, &mut whole);
        r.finish(&mut whole);
        let mut parts = Vec::new();
        for (i, block) in input.chunks(2 * 37).enumerate() {
            r.process(block, &mut parts);
            if i == 10 {
                assert!(r.held_frames() > 0.0 && r.held_frames() < 100.0);
            }
        }
        r.finish(&mut parts);
        assert_eq!(whole, parts);
    }
}
