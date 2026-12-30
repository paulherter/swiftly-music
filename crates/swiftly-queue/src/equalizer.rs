//! The ten-band equalizer as data: band centres, presets and the way a custom curve is stored.
//! New in Rust (no Swift source). The filters themselves live in the audio engine
//! (`swiftly-audio`); this module is what the settings, the player view model and the engine agree on.

/// Number of bands.
pub const EQ_BANDS: usize = 10;

/// Centre frequencies in Hz: one octave apart, 31 Hz to 16 kHz.
pub const EQ_FREQS_HZ: [f32; EQ_BANDS] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Lowest and highest gain of a band in dB.
pub const EQ_MIN_DB: f32 = -12.0;
/// See [`EQ_MIN_DB`].
pub const EQ_MAX_DB: f32 = 12.0;

/// Gains of all bands in dB; all zero = the equalizer is bypassed.
pub type EqGains = [f32; EQ_BANDS];

/// The presets of the settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EqPreset {
    /// No equalizing; the signal passes untouched (bit-exact).
    Off,
    /// More low end.
    Bass,
    /// More highs.
    Treble,
    /// Voices forward.
    Vocal,
    /// Acoustic music.
    Acoustic,
    /// Electronic music.
    Electronic,
    /// Headphones.
    Headphones,
    /// The user's own curve (see [`EqSettings::custom`]).
    Custom,
}

impl EqPreset {
    /// All presets in the order the screen lists them.
    pub const ALL: [EqPreset; 8] = [
        EqPreset::Off,
        EqPreset::Bass,
        EqPreset::Treble,
        EqPreset::Vocal,
        EqPreset::Acoustic,
        EqPreset::Electronic,
        EqPreset::Headphones,
        EqPreset::Custom,
    ];

    /// The stored name (never renamed).
    pub fn id(self) -> &'static str {
        match self {
            EqPreset::Off => "off",
            EqPreset::Bass => "bass",
            EqPreset::Treble => "treble",
            EqPreset::Vocal => "vocal",
            EqPreset::Acoustic => "acoustic",
            EqPreset::Electronic => "electronic",
            EqPreset::Headphones => "headphones",
            EqPreset::Custom => "custom",
        }
    }

    /// The preset of a stored name; anything unknown is [`EqPreset::Off`].
    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|p| p.id() == id.trim())
            .unwrap_or(EqPreset::Off)
    }

    /// The curve of a fixed preset (`Custom` is flat here: its curve is the user's).
    pub fn gains(self) -> EqGains {
        match self {
            EqPreset::Off | EqPreset::Custom => [0.0; EQ_BANDS],
            EqPreset::Bass => [6.0, 5.0, 4.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            EqPreset::Treble => [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0],
            EqPreset::Vocal => [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -2.0],
            EqPreset::Acoustic => [4.0, 4.0, 3.0, 1.0, 1.0, 1.0, 2.0, 3.0, 3.0, 2.0],
            EqPreset::Electronic => [5.0, 4.0, 1.0, 0.0, -2.0, 2.0, 1.0, 1.0, 4.0, 5.0],
            EqPreset::Headphones => [3.0, 4.0, 3.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 3.0],
        }
    }
}

/// Keeps a gain inside the range of a band (and a stray NaN at 0).
pub fn clamp_gain(db: f32) -> f32 {
    if db.is_nan() {
        0.0
    } else {
        db.clamp(EQ_MIN_DB, EQ_MAX_DB)
    }
}

/// The chosen preset and the user's own curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqSettings {
    /// The preset in use.
    pub preset: EqPreset,
    /// The curve of [`EqPreset::Custom`] (kept when another preset is chosen).
    pub custom: EqGains,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            preset: EqPreset::Off,
            custom: [0.0; EQ_BANDS],
        }
    }
}

impl EqSettings {
    /// The curve that plays now, every band clamped to the allowed range. All zero when off.
    pub fn gains(&self) -> EqGains {
        let raw = match self.preset {
            EqPreset::Custom => self.custom,
            other => other.gains(),
        };
        raw.map(clamp_gain)
    }

    /// Whether the signal passes untouched.
    pub fn is_flat(&self) -> bool {
        self.gains().iter().all(|g| *g == 0.0)
    }
}

/// A curve as the stored text: ten numbers with one decimal, comma separated.
pub fn encode_gains(gains: &EqGains) -> String {
    gains
        .iter()
        .map(|g| format!("{:.1}", clamp_gain(*g)))
        .collect::<Vec<_>>()
        .join(",")
}

/// The curve of a stored text; missing or broken bands are 0.
pub fn parse_gains(text: &str) -> EqGains {
    let mut out = [0.0; EQ_BANDS];
    for (slot, part) in out.iter_mut().zip(text.split(',')) {
        *slot = part.trim().parse::<f32>().map_or(0.0, clamp_gain);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_through_their_ids_and_stay_in_range() {
        for p in EqPreset::ALL {
            assert_eq!(EqPreset::from_id(p.id()), p);
            assert!(
                p.gains()
                    .iter()
                    .all(|g| (EQ_MIN_DB..=EQ_MAX_DB).contains(g))
            );
        }
        assert_eq!(EqPreset::from_id("nonsense"), EqPreset::Off);
        assert!(
            EqSettings::default().is_flat(),
            "off is flat, so the engine bypasses"
        );
        assert!(
            EqPreset::ALL
                .iter()
                .filter(|p| !matches!(p, EqPreset::Off | EqPreset::Custom))
                .all(|p| EqSettings {
                    preset: *p,
                    ..EqSettings::default()
                }
                .gains()
                    != [0.0; EQ_BANDS])
        );
    }

    #[test]
    fn a_custom_curve_survives_the_text_form_and_is_clamped() {
        let mut g = [0.0; EQ_BANDS];
        g[0] = 3.5;
        g[9] = -7.0;
        assert_eq!(parse_gains(&encode_gains(&g)), g);
        let wild = parse_gains("99,-99,x,,2.25");
        assert_eq!(&wild[..5], &[EQ_MAX_DB, EQ_MIN_DB, 0.0, 0.0, 2.25]);
        assert_eq!(wild[9], 0.0, "missing bands are flat");
        let s = EqSettings {
            preset: EqPreset::Custom,
            custom: [20.0; EQ_BANDS],
        };
        assert!(s.gains().iter().all(|g| *g == EQ_MAX_DB));
    }
}
