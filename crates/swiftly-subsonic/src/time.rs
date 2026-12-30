//! ISO 8601 timestamps the way servers really write them.
//!
//! Navidrome writes nanoseconds (`2026-09-23T09:53:46.606867295Z`), older servers milliseconds
//! or no fraction at all, some leave the zone out. Date and time are fixed, the fraction may be
//! any length, the zone is `Z`, `±hh:mm`, `±hhmm` or `±hh`; without a zone it is UTC
//! (`Zeitangabe` in `Nachsicht.swift`).

/// A point in time: whole seconds since 1970-01-01T00:00:00Z plus nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Timestamp {
    /// Seconds since the Unix epoch.
    pub unix_seconds: i64,
    /// Nanoseconds after `unix_seconds`, 0 to 999 999 999.
    pub nanos: u32,
}

impl Timestamp {
    /// A timestamp from milliseconds since the epoch.
    pub fn from_unix_millis(millis: i64) -> Self {
        Self {
            unix_seconds: millis.div_euclid(1000),
            nanos: u32::try_from(millis.rem_euclid(1000)).unwrap_or(0) * 1_000_000,
        }
    }

    /// Milliseconds since the epoch (the unit of `scrobble`'s `time`).
    pub fn unix_millis(self) -> i64 {
        self.unix_seconds
            .saturating_mul(1000)
            .saturating_add(i64::from(self.nanos / 1_000_000))
    }

    /// Reads an ISO 8601 text; `None` for anything that is not one.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.trim().as_bytes();
        if bytes.len() < 19 {
            return None;
        }
        let digits = |from: usize, to: usize| -> Option<i64> {
            let mut value = 0i64;
            for i in from..to {
                let byte = *bytes.get(i)?;
                if !byte.is_ascii_digit() {
                    return None;
                }
                value = value * 10 + i64::from(byte - b'0');
            }
            Some(value)
        };
        let year = digits(0, 4)?;
        let month = digits(5, 7)?;
        let day = digits(8, 10)?;
        let hour = digits(11, 13)?;
        let minute = digits(14, 16)?;
        let second = digits(17, 19)?;
        if bytes[4] != b'-'
            || bytes[7] != b'-'
            || !matches!(bytes[10], b'T' | b' ')
            || bytes[13] != b':'
            || bytes[16] != b':'
        {
            return None;
        }
        if !(1..=12).contains(&month)
            || day < 1
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 60
        {
            return None;
        }

        let mut i = 19;
        let mut nanos = 0u32;
        if bytes.get(i) == Some(&b'.') {
            i += 1;
            let mut scale = 100_000_000u32;
            while let Some(byte) = bytes.get(i).filter(|b| b.is_ascii_digit()) {
                nanos += u32::from(byte - b'0') * scale;
                scale /= 10;
                i += 1;
            }
        }

        let mut offset = 0i64;
        if let Some(&zone) = bytes.get(i) {
            match zone {
                b'Z' | b'z' => {}
                b'+' | b'-' => {
                    let sign = if zone == b'-' { -1 } else { 1 };
                    let hours = digits(i + 1, i + 3)?;
                    let minutes = if bytes.get(i + 3) == Some(&b':') {
                        digits(i + 4, i + 6)?
                    } else {
                        digits(i + 3, i + 5).unwrap_or(0)
                    };
                    offset = sign * (hours * 3600 + minutes * 60);
                }
                _ => return None,
            }
        }

        let days = days_from_civil(year, month, day);
        Some(Self {
            unix_seconds: days * 86_400 + hour * 3600 + minute * 60 + second - offset,
            nanos,
        })
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the given civil date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(text: &str) -> i64 {
        Timestamp::parse(text).expect(text).unix_seconds
    }

    #[test]
    fn nanoseconds_like_navidrome() {
        let t = Timestamp::parse("2026-09-23T09:53:46.606867295Z").expect("parsed");
        assert_eq!(t.unix_seconds, 1_790_157_226);
        assert_eq!(t.nanos, 606_867_295);
    }

    #[test]
    fn milliseconds_no_fraction_and_zone_offsets() {
        let base = 1_704_164_645; // 2024-01-02T03:04:05Z
        assert_eq!(secs("1970-01-01T00:00:00Z"), 0);
        assert_eq!(secs("2024-01-02T03:04:05Z"), base);
        assert_eq!(secs("2024-01-02T03:04:05z"), base);
        assert_eq!(
            Timestamp::parse("2024-01-02T03:04:05.123Z").map(|t| t.nanos),
            Some(123_000_000)
        );
        assert_eq!(secs("2024-01-02T05:04:05+02:00"), base);
        assert_eq!(secs("2024-01-02T01:04:05-0200"), base);
        assert_eq!(secs("2024-01-02T03:04:05+00"), base);
        assert_eq!(secs("2024-01-02 03:04:05"), base, "space, no zone: UTC");
    }

    #[test]
    fn nonsense_gives_nothing() {
        for text in [
            "",
            "yesterday",
            "2024-1-2T03:04:05Z",
            "2024-01-02T03:04:05Q",
            "2024-13-02T03:04:05Z",
            "2023-02-29T00:00:00Z",
            "2024-01-02T25:04:05Z",
        ] {
            assert_eq!(Timestamp::parse(text), None, "{text:?}");
        }
        assert!(
            Timestamp::parse("2024-02-29T00:00:00Z").is_some(),
            "leap day"
        );
    }

    #[test]
    fn before_the_epoch_and_millis_round_trip() {
        assert_eq!(secs("1969-12-31T23:59:59Z"), -1);
        let t = Timestamp::from_unix_millis(1_700_000_000_123);
        assert_eq!(t.unix_millis(), 1_700_000_000_123);
        assert_eq!(Timestamp::from_unix_millis(-1).unix_millis(), -1);
    }
}
