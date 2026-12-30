//! Loudness levelling. Port of `Lautheit.swift` (`Lautheit`, `Lautheitsregel`).
//!
//! ReplayGain / Jellyfin `NormalizationGain` in dB becomes a player volume `10^(dB/20)`, never
//! above 1 unless the peak is known (then up to `1 / peak`, at most +12 dB): a loud song is made
//! quieter, a quiet one louder only as far as it cannot clip. Jellyfin measures -18 LUFS per track and per album.
//!
//! The adapters that read Jellyfin's `NormalizationGain` and Subsonic's `replayGain` into
//! [`Loudness`] live with the sources, not here (the Swift tests for those two are theirs).

/// Gain values of one song, in dB.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Loudness {
    /// dB to raise (+) or lower (-) the song by.
    pub track: Option<f64>,
    pub album: Option<f64>,
    /// Peak level 0..1 (linear) if known, so raising does not clip.
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
}

impl Loudness {
    pub fn is_empty(&self) -> bool {
        self.track.is_none() && self.album.is_none()
    }
}

/// A chosen level: dB and the matching peak, if known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub db: f64,
    pub peak: Option<f64>,
}

/// Per album when an album plays in its own order (keeps the distance between quiet and loud
/// pieces as meant), else per track. A missing wanted value falls back to the other one.
pub fn level(loudness: Option<&Loudness>, by_album: bool) -> Option<Level> {
    let l = loudness?;
    if by_album && let Some(a) = l.album {
        return Some(Level {
            db: a,
            peak: l.album_peak.or(l.track_peak),
        });
    }
    if let Some(t) = l.track {
        return Some(Level {
            db: t,
            peak: l.track_peak,
        });
    }
    if let Some(a) = l.album {
        return Some(Level {
            db: a,
            peak: l.album_peak,
        });
    }
    None
}

/// The most a quiet song is raised: 12 dB, and only when its peak is known (see [`volume`]).
pub const MAX_BOOST: f64 = 4.0;

/// The volume for the player, 0.05..[`MAX_BOOST`]; no value means 1.
///
/// Lowering needs no peak. Raising above 1 only happens with a known peak and never past
/// `1 / peak`, so the song's loudest sample reaches full scale and does not clip; without a
/// peak a quiet song stays as it is. Pre-amp is 0 dB.
pub fn volume(loudness: Option<&Loudness>, by_album: bool) -> f32 {
    let Some(Level { db, peak }) = level(loudness, by_album) else {
        return 1.0;
    };
    if !db.is_finite() {
        return 1.0;
    }
    let mut factor = 10f64.powf(db / 20.0);
    let ceiling = match peak {
        // The loudest sample may reach full scale, not pass it.
        Some(peak) if peak.is_finite() && peak > 0.0 => (1.0 / peak).clamp(1.0, MAX_BOOST),
        _ => 1.0,
    };
    // A peak above full scale (an inter-sample over) still limits lowering songs from above.
    if let Some(peak) = peak
        && peak.is_finite()
        && peak > 0.0
    {
        factor = factor.min(1.0 / peak);
    }
    factor.clamp(0.05, ceiling) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(track: Option<f64>, album: Option<f64>) -> Loudness {
        Loudness {
            track,
            album,
            ..Loudness::default()
        }
    }

    #[test]
    fn without_level_full_volume() {
        assert_eq!(volume(None, false), 1.0);
        assert_eq!(volume(Some(&Loudness::default()), true), 1.0);
    }

    #[test]
    fn minus_six_db_is_about_half() {
        let v = volume(Some(&l(Some(-6.0), None)), false);
        assert!((v - 0.501).abs() < 0.01);
    }

    #[test]
    fn raising_with_a_known_peak_stops_before_clipping() {
        let g = |db, peak| Loudness {
            track: Some(db),
            track_peak: Some(peak),
            ..Loudness::default()
        };
        // +6 dB wanted (2.0), peak 0.8 allows 1.25.
        let v = volume(Some(&g(6.0, 0.8)), false);
        assert!((v - 1.25).abs() < 1e-6, "{v}");
        // Whatever the song, peak times volume never passes full scale.
        for db in [-20.0, -3.0, 0.0, 2.0, 6.0, 30.0] {
            for peak in [0.05, 0.3, 0.7, 1.0, 1.4] {
                let v = f64::from(volume(Some(&g(db, peak)), false));
                assert!(
                    v * peak <= 1.0 + 1e-6 || v <= 1.0,
                    "db {db} peak {peak} v {v}"
                );
                assert!(v <= MAX_BOOST);
            }
        }
        // A tiny peak does not allow more than 12 dB.
        assert_eq!(volume(Some(&g(30.0, 0.01)), false), MAX_BOOST as f32);
    }

    #[test]
    fn raising_without_a_peak_stops_at_one() {
        assert_eq!(volume(Some(&l(Some(4.0), None)), false), 1.0);
    }

    #[test]
    fn album_mode_takes_album_value_else_track_and_either_when_one_is_missing() {
        let both = l(Some(-3.0), Some(-9.0));
        assert_eq!(level(Some(&both), true).map(|x| x.db), Some(-9.0));
        assert_eq!(level(Some(&both), false).map(|x| x.db), Some(-3.0));
        assert_eq!(
            level(Some(&l(None, Some(-9.0))), false).map(|x| x.db),
            Some(-9.0)
        );
        assert_eq!(
            level(Some(&l(Some(-3.0), None)), true).map(|x| x.db),
            Some(-3.0)
        );
    }

    #[test]
    fn peak_limits() {
        // -2 dB would be 0.79; with peak 1.6 at most 0.625.
        let g = Loudness {
            track: Some(-2.0),
            track_peak: Some(1.6),
            ..Loudness::default()
        };
        let v = volume(Some(&g), false);
        assert!((v - 0.625).abs() < 0.001);
    }

    #[test]
    fn album_level_without_album_peak_uses_the_track_peak() {
        let g = Loudness {
            album: Some(-9.0),
            track_peak: Some(0.5),
            ..Loudness::default()
        };
        assert_eq!(level(Some(&g), true).and_then(|x| x.peak), Some(0.5));
    }

    #[test]
    fn clamps_to_floor_and_ignores_non_finite() {
        assert_eq!(volume(Some(&l(Some(-60.0), None)), false), 0.05);
        assert_eq!(volume(Some(&l(Some(f64::NAN), None)), false), 1.0);
        assert_eq!(volume(Some(&l(Some(f64::INFINITY), None)), false), 1.0);
    }
}
