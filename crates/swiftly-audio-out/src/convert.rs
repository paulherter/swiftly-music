//! From the frames of the engine to the frames of the device: channels, then rate (or the other way
//! round, whichever filters fewer channels). Equal shapes pass through bit for bit.

use crate::mix::{ChannelMap, ChannelOrder};
use crate::resample::Resampler;

/// Rate, channel count and channel order of interleaved frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub rate: u32,
    pub channels: u16,
    pub order: ChannelOrder,
}

/// Converts a stream of frames from one [`Shape`] to another.
#[derive(Debug, Clone)]
pub struct Converter {
    from: Shape,
    map: Option<ChannelMap>,
    rate: Option<Resampler>,
    map_first: bool,
    scratch: Vec<f32>,
}

impl Converter {
    pub fn new(from: Shape, to: Shape) -> Self {
        let map = ChannelMap::new(from.channels, from.order, to.channels, to.order);
        let map_first = to.channels <= from.channels;
        let filtered = if map_first {
            to.channels
        } else {
            from.channels
        };
        Self {
            from,
            map,
            rate: Resampler::new(from.rate, to.rate, filtered),
            map_first,
            scratch: Vec::new(),
        }
    }

    /// Takes whole frames and appends what is ready.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        match (&self.map, &mut self.rate) {
            (None, None) => out.extend_from_slice(input),
            (Some(map), None) => map.process(input, out),
            (None, Some(rate)) => rate.process(input, out),
            (Some(map), Some(rate)) => {
                self.scratch.clear();
                if self.map_first {
                    map.process(input, &mut self.scratch);
                    rate.process(&self.scratch, out);
                } else {
                    rate.process(input, &mut self.scratch);
                    map.process(&self.scratch, out);
                }
            }
        }
    }

    /// The stream ends or changes its format here: appends the rest.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let Some(rate) = &mut self.rate else { return };
        match &self.map {
            Some(map) if !self.map_first => {
                self.scratch.clear();
                rate.finish(&mut self.scratch);
                map.process(&self.scratch, out);
            }
            _ => rate.finish(out),
        }
    }

    /// Forgets everything (a seek).
    pub fn reset(&mut self) {
        if let Some(rate) = &mut self.rate {
            rate.reset();
        }
    }

    /// Seconds of input that wait inside the filter.
    pub fn held_seconds(&self) -> f64 {
        self.rate
            .as_ref()
            .map_or(0.0, |r| r.held_frames() / f64::from(self.from.rate.max(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(rate: u32, channels: u16) -> Shape {
        Shape {
            rate,
            channels,
            order: ChannelOrder::Wave,
        }
    }

    #[test]
    fn equal_shapes_pass_bit_for_bit() {
        let input: Vec<f32> = (0..64).map(|n| (n as f32 * 0.731).sin()).collect();
        let mut c = Converter::new(shape(96_000, 2), shape(96_000, 2));
        let mut out = Vec::new();
        c.process(&input, &mut out);
        c.finish(&mut out);
        assert_eq!(out, input);
        assert_eq!(c.held_seconds().to_bits(), 0.0f64.to_bits());
    }

    #[test]
    fn rate_and_channels_together() {
        for (from, to) in [(6, 2), (1, 2), (2, 8)] {
            let mut c = Converter::new(shape(44_100, from), shape(48_000, to));
            let mut out = Vec::new();
            c.process(&vec![0.25; 4410 * usize::from(from)], &mut out);
            assert!(c.held_seconds() > 0.0);
            c.finish(&mut out);
            assert_eq!(out.len(), 4800 * usize::from(to));
            // A constant stays a constant away from the edges.
            let frame = &out[2400 * usize::from(to)..][..2];
            assert!((frame[0] - frame[1]).abs() < 1e-6 && frame[0] > 0.1);
        }
    }
}
