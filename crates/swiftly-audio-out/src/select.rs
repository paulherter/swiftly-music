//! Which device format a file is played in. Pure: works on what the device said about itself.

use swiftly_audio::PcmFormat;

use crate::convert::Shape;
use crate::mix::ChannelOrder;

/// Sample types this crate writes, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SampleKind {
    F32,
    I32,
    I24,
    I16,
}

/// How the device is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutFormat {
    pub shape: Shape,
    pub sample: SampleKind,
}

/// A set of formats the device takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub channels: u16,
    pub min_rate: u32,
    pub max_rate: u32,
    pub sample: SampleKind,
}

/// What the device said about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps {
    pub ranges: Vec<Range>,
    /// The one format the system mixes in, when it cannot be changed from here (Windows shared mode).
    /// Everything is converted to it by this crate, whose filter is better than the system's.
    pub fixed: Option<OutFormat>,
    pub order: ChannelOrder,
    /// Hand surround files over as they are. Off where the real number of speakers is unknown.
    pub surround: bool,
}

/// The device format for a file of `source`: its own rate if the device takes it, else the nearest
/// rate that loses nothing (a multiple, then the next higher one), else the highest there is.
pub fn choose(caps: &Caps, source: PcmFormat) -> Option<OutFormat> {
    if caps.fixed.is_some() {
        return caps.fixed;
    }
    let channels = pick_channels(caps, source.channels)?;
    let ranges = || caps.ranges.iter().filter(|r| r.channels == channels);
    let takes = |rate: u32| ranges().any(|r| (r.min_rate..=r.max_rate).contains(&rate));
    let want = source.rate.max(1);
    let rate = [1, 2, 4]
        .into_iter()
        .filter_map(|m| want.checked_mul(m))
        .find(|r| takes(*r))
        .or_else(|| {
            let near = || ranges().map(|r| want.clamp(r.min_rate, r.max_rate));
            near().filter(|r| *r > want).min().or_else(|| near().max())
        })?;
    let sample = ranges()
        .filter(|r| (r.min_rate..=r.max_rate).contains(&rate))
        .map(|r| r.sample)
        .min()?;
    Some(OutFormat {
        shape: Shape {
            rate,
            channels,
            order: caps.order,
        },
        sample,
    })
}

fn pick_channels(caps: &Caps, source: u16) -> Option<u16> {
    let has = |n: &u16| caps.ranges.iter().any(|r| r.channels == *n);
    let wishes: &[u16] = match source {
        3 | 5 | 6 if caps.surround => &[6, 2],
        4 if caps.surround => &[4, 2],
        7.. if caps.surround => &[8, 6, 2],
        _ => &[2],
    };
    let all = || caps.ranges.iter().map(|r| r.channels);
    wishes
        .iter()
        .copied()
        .find(has)
        .or_else(|| all().filter(|n| *n > 2).min())
        .or_else(|| all().max())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn caps(ranges: &[(u16, u32, u32, SampleKind)]) -> Caps {
        Caps {
            ranges: ranges
                .iter()
                .map(|&(channels, min_rate, max_rate, sample)| Range {
                    channels,
                    min_rate,
                    max_rate,
                    sample,
                })
                .collect(),
            fixed: None,
            order: ChannelOrder::Alsa,
            surround: false,
        }
    }

    fn file(rate: u32, channels: u16) -> PcmFormat {
        PcmFormat {
            rate,
            channels,
            bits: 24,
        }
    }

    fn rate_of(c: &Caps, rate: u32) -> u32 {
        choose(c, file(rate, 2)).unwrap().shape.rate
    }

    #[test]
    fn the_files_own_rate_wins() {
        let c = caps(&[
            (2, 8_000, 384_000, SampleKind::I16),
            (2, 8_000, 384_000, SampleKind::F32),
        ]);
        for rate in [44_100, 48_000, 88_200, 192_000, 352_800] {
            let out = choose(&c, file(rate, 2)).unwrap();
            assert_eq!((out.shape.rate, out.sample), (rate, SampleKind::F32));
        }
    }

    #[test]
    fn otherwise_a_rate_that_loses_nothing() {
        let c = caps(&[
            (2, 48_000, 48_000, SampleKind::I32),
            (2, 88_200, 88_200, SampleKind::I32),
            (2, 96_000, 96_000, SampleKind::I32),
        ]);
        assert_eq!(rate_of(&c, 44_100), 88_200);
        assert_eq!(rate_of(&c, 32_000), 48_000);
        assert_eq!(rate_of(&c, 64_000), 88_200);
        assert_eq!(rate_of(&c, 192_000), 96_000);
    }

    #[test]
    fn a_fixed_mix_format_is_taken_as_it_is() {
        let fixed = OutFormat {
            shape: Shape {
                rate: 48_000,
                channels: 8,
                order: ChannelOrder::Wave,
            },
            sample: SampleKind::F32,
        };
        let mut c = caps(&[]);
        c.fixed = Some(fixed);
        assert_eq!(choose(&c, file(44_100, 2)), Some(fixed));
    }

    #[test]
    fn channels() {
        let many = [1, 2, 4, 6, 8].map(|n| (n, 8_000, 192_000, SampleKind::F32));
        let mut c = caps(&many);
        let of = |c: &Caps, n| choose(c, file(48_000, n)).unwrap().shape.channels;
        assert_eq!([1, 2, 6, 8].map(|n| of(&c, n)), [2, 2, 2, 2]);
        c.surround = true;
        assert_eq!(
            [1, 2, 3, 4, 5, 6, 7, 8].map(|n| of(&c, n)),
            [2, 2, 6, 4, 6, 6, 8, 8]
        );
        // A device with only one count takes everything in it.
        assert_eq!(of(&caps(&[(1, 48_000, 48_000, SampleKind::I16)]), 6), 1);
        assert_eq!(of(&caps(&[(10, 48_000, 48_000, SampleKind::I32)]), 2), 10);
    }

    #[test]
    fn a_device_without_formats_is_refused() {
        assert_eq!(choose(&caps(&[]), file(44_100, 2)), None);
    }
}
