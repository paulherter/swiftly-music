//! Channel layouts and the matrix from one layout to another.

/// Where a channel belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speaker {
    Fl,
    Fr,
    Fc,
    Lfe,
    Bl,
    Br,
    Bc,
    Sl,
    Sr,
}

use Speaker::{Bc, Bl, Br, Fc, Fl, Fr, Lfe, Sl, Sr};

/// The order of the channels inside a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelOrder {
    /// WAVE / WASAPI order (what the decoder delivers): FL FR FC LFE BL BR SL SR.
    Wave,
    /// ALSA order: FL FR BL BR FC LFE SL SR.
    Alsa,
}

/// Speakers of a frame; channels past the eighth have no place and stay silent.
fn layout(channels: u16, order: ChannelOrder) -> &'static [Speaker] {
    match (channels, order) {
        (0 | 1, _) => &[Fc],
        (2, _) => &[Fl, Fr],
        (3, _) => &[Fl, Fr, Fc],
        (4, _) => &[Fl, Fr, Bl, Br],
        (5, ChannelOrder::Wave) => &[Fl, Fr, Fc, Bl, Br],
        (5, ChannelOrder::Alsa) => &[Fl, Fr, Bl, Br, Fc],
        (6, ChannelOrder::Wave) => &[Fl, Fr, Fc, Lfe, Bl, Br],
        (6, ChannelOrder::Alsa) => &[Fl, Fr, Bl, Br, Fc, Lfe],
        (7, _) => &[Fl, Fr, Fc, Lfe, Bc, Sl, Sr],
        (_, ChannelOrder::Wave) => &[Fl, Fr, Fc, Lfe, Bl, Br, Sl, Sr],
        (_, ChannelOrder::Alsa) => &[Fl, Fr, Bl, Br, Fc, Lfe, Sl, Sr],
    }
}

/// -3 dB.
const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Adds `speaker` at `gain` to `row` (one gain per target channel), folding a speaker the target does
/// not have into its neighbours. The low-frequency channel is dropped: it is an effect on top of full
/// range channels, and folding it into small speakers only costs headroom.
fn place(speaker: Speaker, gain: f32, target: &[Speaker], row: &mut [f32]) {
    if let Some(at) = target.iter().position(|t| *t == speaker) {
        row[at] += gain;
        return;
    }
    let has = |s| target.contains(&s);
    let fold: [Option<Speaker>; 2] = match speaker {
        Lfe => return,
        Fc => [Some(Fl), Some(Fr)],
        Fl | Fr => [Some(Fc), None],
        // The same place in the other surround naming, without loss.
        Bl if has(Sl) => return place(Sl, gain, target, row),
        Br if has(Sr) => return place(Sr, gain, target, row),
        Sl if has(Bl) => return place(Bl, gain, target, row),
        Sr if has(Br) => return place(Br, gain, target, row),
        Bl | Sl => [Some(Fl), None],
        Br | Sr => [Some(Fr), None],
        Bc if has(Bl) => [Some(Bl), Some(Br)],
        Bc if has(Sl) => [Some(Sl), Some(Sr)],
        Bc => [Some(Fl), Some(Fr)],
    };
    for s in fold.into_iter().flatten() {
        place(s, gain * HALF_POWER, target, row);
    }
}

/// Gains from every source channel to every target channel. `None` from [`ChannelMap::new`] when the
/// frames can be used as they are.
#[derive(Debug, Clone)]
pub struct ChannelMap {
    from: usize,
    to: usize,
    /// `to` rows of `from` gains.
    gains: Vec<f32>,
}

impl ChannelMap {
    /// The map from `from` channels to `to` channels, or `None` when nothing changes.
    pub fn new(
        from: u16,
        from_order: ChannelOrder,
        to: u16,
        to_order: ChannelOrder,
    ) -> Option<Self> {
        let source = layout(from, from_order);
        let target = layout(to, to_order);
        if from == to && source == target {
            return None;
        }
        let (n_from, n_to) = (usize::from(from.max(1)), usize::from(to.max(1)));
        let mut gains = vec![0.0f32; n_from * n_to];
        let mut row = vec![0.0f32; target.len()];
        for (i, speaker) in source.iter().enumerate().take(n_from) {
            row.fill(0.0);
            if from <= 1 && to > 1 {
                // Mono plays at full level on both sides.
                place(Fl, 1.0, target, &mut row);
                place(Fr, 1.0, target, &mut row);
            } else {
                place(*speaker, 1.0, target, &mut row);
            }
            for (o, gain) in row.iter().enumerate().take(n_to) {
                gains[o * n_from + i] = *gain;
            }
        }
        // A fold can sum above full scale; the whole matrix is scaled so that it never clips and the
        // balance between the channels stays.
        let loudest = gains
            .chunks_exact(n_from)
            .map(|r| r.iter().sum::<f32>())
            .fold(0.0f32, f32::max);
        if loudest > 1.0 {
            for gain in &mut gains {
                *gain /= loudest;
            }
        }
        Some(Self {
            from: n_from,
            to: n_to,
            gains,
        })
    }

    /// Appends the mapped frames of `input` to `out`.
    pub fn process(&self, input: &[f32], out: &mut Vec<f32>) {
        out.reserve(input.len() / self.from * self.to);
        for frame in input.chunks_exact(self.from) {
            for row in self.gains.chunks_exact(self.from) {
                out.push(row.iter().zip(frame).map(|(g, s)| g * s).sum());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::ChannelOrder::{Alsa, Wave};
    use super::*;

    fn run(from: u16, to: u16, order: ChannelOrder, frame: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        ChannelMap::new(from, Wave, to, order)
            .unwrap()
            .process(frame, &mut out);
        out
    }

    fn near(a: &[f32], b: &[f32]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-6, "{a:?} != {b:?}");
        }
    }

    #[test]
    fn the_same_layout_is_not_touched() {
        for n in 1..=8 {
            assert!(ChannelMap::new(n, Wave, n, Wave).is_none());
        }
        assert!(ChannelMap::new(2, Wave, 2, Alsa).is_none());
    }

    #[test]
    fn mono_plays_on_both_sides_at_full_level() {
        near(&run(1, 2, Wave, &[0.5]), &[0.5, 0.5]);
        near(&run(1, 6, Wave, &[0.5]), &[0.5, 0.5, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn stereo_to_mono_is_the_mean() {
        near(&run(2, 1, Wave, &[0.8, 0.2]), &[0.5]);
    }

    #[test]
    fn stereo_on_a_surround_device_stays_on_the_front_pair() {
        near(
            &run(2, 8, Wave, &[0.3, -0.4]),
            &[0.3, -0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        );
    }

    #[test]
    fn surround_folds_to_stereo_without_clipping() {
        for from in 3..=8u16 {
            let out = run(from, 2, Wave, &vec![1.0; usize::from(from)]);
            assert!(
                out.iter().all(|s| *s <= 1.0 + 1e-6 && *s > 0.5),
                "{from}: {out:?}"
            );
        }
        // Only the centre: equal on both sides; only the LFE: silence.
        let centre = run(6, 2, Wave, &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        near(&centre[..1], &centre[1..]);
        near(
            &run(6, 2, Wave, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            &[0.0, 0.0],
        );
        // The left surround stays on the left.
        let left = run(6, 2, Wave, &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        assert!(left[0] > 0.0 && left[1] == 0.0);
    }

    #[test]
    fn five_one_keeps_every_channel_in_alsa_order() {
        near(
            &run(6, 6, Alsa, &[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]),
            &[0.1, 0.2, 0.5, 0.6, 0.3, 0.4],
        );
    }

    #[test]
    fn channels_past_the_eighth_are_silent() {
        let out = run(2, 10, Wave, &[0.3, 0.4]);
        assert_eq!(out.len(), 10);
        near(&out[..2], &[0.3, 0.4]);
        assert!(out[2..].iter().all(|s| *s == 0.0));
    }
}
