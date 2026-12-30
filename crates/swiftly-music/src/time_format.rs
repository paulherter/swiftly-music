//! Times as they stand in lists and under the track (`Zeitformat.swift`).
//!
//! `4:07` in the track list, `1:38` and `-2:29` under the track, `1:02:15` from an hour on. The
//! digits stand under each other in tables; the app sets a monospaced digit font, here it is only
//! about the text.

/// `m:ss`, from an hour on `h:mm:ss`. Negative and broken values are 0.
pub fn duration(seconds: f64) -> String {
    let s = whole_seconds(seconds);
    let (h, m, r) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{r:02}")
    } else {
        format!("{m}:{r:02}")
    }
}

/// The remaining time with a real minus sign (U+2212): `−2:29`.
pub fn remaining(seconds: f64) -> String {
    format!("\u{2212}{}", duration(seconds.ceil()))
}

/// Whole minutes for "41 min": rounded, but never 0 for a track.
pub fn minutes(seconds: f64) -> u32 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    ((seconds / 60.0).round() as u32).max(1)
}

/// **For reading aloud**: "3 minutes, 45 seconds" instead of "3:45", since a screen reader reads
/// colons as colons. With seconds, since a track is short. German (`de`) and English; other
/// languages read English.
pub fn spoken(seconds: f64, locale: &str) -> String {
    let s = whole_seconds(seconds);
    let german = locale
        .split(['_', '-'])
        .next()
        .is_some_and(|l| l.eq_ignore_ascii_case("de"));
    let (h, m, r) = (s / 3600, (s % 3600) / 60, s % 60);
    // Hour and minute from an hour on, else minute and second; leading zeros dropped.
    let units: Vec<(u64, &str)> = if s >= 3600 {
        vec![(h, "hour"), (m, "minute")]
    } else {
        vec![(m, "minute"), (r, "second")]
    };
    let start = units
        .iter()
        .position(|(n, _)| *n > 0)
        .unwrap_or(units.len() - 1);
    units[start..]
        .iter()
        .map(|(n, unit)| unit_text(*n, unit, german))
        .collect::<Vec<_>>()
        .join(", ")
}

fn unit_text(n: u64, unit: &str, german: bool) -> String {
    let one = n == 1;
    let word = match (german, unit, one) {
        (true, "hour", true) => "Stunde",
        (true, "hour", false) => "Stunden",
        (true, "minute", true) => "Minute",
        (true, "minute", false) => "Minuten",
        (true, _, true) => "Sekunde",
        (true, _, false) => "Sekunden",
        (false, "hour", true) => "hour",
        (false, "hour", false) => "hours",
        (false, "minute", true) => "minute",
        (false, "minute", false) => "minutes",
        (false, _, true) => "second",
        (false, _, false) => "seconds",
    };
    format!("{n} {word}")
}

/// Whole seconds, rounded down; negative, NaN and infinite values are 0.
fn whole_seconds(seconds: f64) -> u64 {
    if seconds.is_finite() {
        seconds.floor().max(0.0) as u64
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // "Vorgelesen ohne Doppelpunkt, in Minuten und Sekunden"
    #[test]
    fn spoken_without_a_colon_in_minutes_and_seconds() {
        let text = spoken(225.0, "de_DE");
        assert!(!text.contains(':'));
        assert!(text.contains('3') && text.contains("45"));
        assert_eq!(text, "3 Minuten, 45 Sekunden");
        assert!(!spoken(4000.0, "de_DE").contains(':'));
        assert_eq!(spoken(4000.0, "de_DE"), "1 Stunde, 6 Minuten");
        assert!(!spoken(f64::NAN, "de_DE").is_empty());
        assert_eq!(spoken(225.0, "en_US"), "3 minutes, 45 seconds");
        assert_eq!(spoken(45.0, "en"), "45 seconds");
    }

    // "Dauer, Rest und Minuten"
    #[test]
    fn duration_remaining_and_minutes() {
        assert_eq!(duration(247.0), "4:07");
        assert_eq!(duration(98.9), "1:38");
        assert_eq!(duration(3725.0), "1:02:05");
        assert_eq!(duration(-3.0), "0:00");
        assert_eq!(duration(f64::NAN), "0:00");
        assert_eq!(remaining(148.6), "\u{2212}2:29");
        assert_eq!(minutes(2460.0), 41);
        assert_eq!(minutes(20.0), 1);
        assert_eq!(minutes(0.0), 0);
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn duration_at_unit_boundaries() {
        assert_eq!(duration(0.0), "0:00");
        assert_eq!(duration(59.999), "0:59");
        assert_eq!(duration(60.0), "1:00");
        assert_eq!(duration(3599.9), "59:59");
        assert_eq!(duration(3600.0), "1:00:00");
        assert_eq!(duration(36000.0), "10:00:00");
        assert_eq!(duration(f64::INFINITY), "0:00");
        assert_eq!(duration(f64::NEG_INFINITY), "0:00");
    }

    #[test]
    fn remaining_always_has_the_real_minus_sign() {
        assert_eq!(remaining(0.0), "\u{2212}0:00");
        assert_eq!(remaining(-5.0), "\u{2212}0:00");
        assert_eq!(remaining(0.2), "\u{2212}0:01");
        assert_eq!(remaining(3599.2), "\u{2212}1:00:00");
        assert!(!remaining(10.0).contains('-'));
    }

    #[test]
    fn minutes_rounds_but_never_zero_for_a_real_track() {
        assert_eq!(minutes(29.0), 1);
        assert_eq!(minutes(0.1), 1);
        assert_eq!(minutes(90.0), 2);
        assert_eq!(minutes(f64::NAN), 0);
        assert_eq!(minutes(f64::INFINITY), 0);
        assert_eq!(minutes(-60.0), 0);
    }

    #[test]
    fn spoken_zero_and_singular_forms() {
        assert_eq!(spoken(0.0, "de"), "0 Sekunden");
        assert_eq!(spoken(1.0, "de-AT"), "1 Sekunde");
        assert_eq!(spoken(61.0, "DE"), "1 Minute, 1 Sekunde");
        assert_eq!(spoken(60.0, "en"), "1 minute, 0 seconds");
        assert_eq!(spoken(3600.0, "en_GB"), "1 hour, 0 minutes");
        assert_eq!(spoken(7200.0, "de_DE"), "2 Stunden, 0 Minuten");
    }

    #[test]
    fn spoken_unknown_or_empty_locale_reads_english() {
        assert_eq!(spoken(61.0, "fr_FR"), "1 minute, 1 second");
        assert_eq!(spoken(61.0, ""), "1 minute, 1 second");
        assert_eq!(spoken(f64::INFINITY, "en"), "0 seconds");
    }

    #[test]
    fn property_duration_parses_back_to_the_floored_seconds() {
        for s in (0..40_000u32).step_by(37) {
            let text = duration(f64::from(s) + 0.4);
            let parts: Vec<u32> = text.split(':').map(|p| p.parse().unwrap()).collect();
            let back = parts.iter().fold(0, |acc, p| acc * 60 + p);
            assert_eq!(back, s, "{text}");
            assert!(!text.contains('-'));
        }
    }
}
