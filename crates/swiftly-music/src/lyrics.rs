//! A lyrics text, synced or not (`Liedtext.swift`).
//!
//! Synced means every line carries the moment it is sung. Then the view follows playback and a
//! tap on a line seeks there. Unsynced text just stands there.

use serde::{Deserialize, Serialize};

/// One line of lyrics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    /// Seconds from the start of the track, already corrected by any offset.
    pub time_secs: Option<f64>,
    /// The text.
    pub text: String,
}

impl LyricLine {
    /// A line.
    pub fn new(time_secs: Option<f64>, text: impl Into<String>) -> Self {
        Self {
            time_secs,
            text: text.into(),
        }
    }

    /// A line without text: a pause between two verses.
    pub fn is_pause(&self) -> bool {
        self.text.trim_matches(is_blank).is_empty()
    }
}

/// Lyrics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    lines: Vec<LyricLine>,
}

impl Lyrics {
    /// Lyrics from lines. Synced lines are ordered by time; a line without time in a synced text
    /// is dropped, it would have no place.
    ///
    /// **When all lines carry the same time the text is not synced**: some servers write 0 on every
    /// line of an unsynced text. Taken as synced, the last line would stand bright from the first
    /// second and all others grey as already sung: a dead text.
    pub fn new(lines: Vec<LyricLine>) -> Self {
        let mut distinct: Vec<u64> = Vec::new();
        let mut timed = 0usize;
        for t in lines.iter().filter_map(|l| l.time_secs) {
            timed += 1;
            if !distinct.contains(&t.to_bits()) {
                distinct.push(t.to_bits());
            }
        }
        let synced = !distinct.is_empty() && (distinct.len() > 1 || timed == 1);
        let lines = if !synced && !distinct.is_empty() {
            lines
                .into_iter()
                .map(|l| LyricLine::new(None, l.text))
                .collect()
        } else if synced {
            let mut kept: Vec<LyricLine> = lines
                .into_iter()
                .filter(|l| l.time_secs.is_some())
                .collect();
            // Stable: equal times keep their order.
            kept.sort_by(|a, b| {
                a.time_secs
                    .unwrap_or(0.0)
                    .total_cmp(&b.time_secs.unwrap_or(0.0))
            });
            kept
        } else {
            lines
        };
        Self { lines }
    }

    /// The lines.
    pub fn lines(&self) -> &[LyricLine] {
        &self.lines
    }

    /// Whether the lines carry times.
    pub fn is_synced(&self) -> bool {
        self.lines.first().is_some_and(|l| l.time_secs.is_some())
    }

    /// Nothing but pauses.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(LyricLine::is_pause)
    }

    /// **The line being sung now**: the last whose time is reached; none before the first.
    /// `lead_secs` makes the highlight move on that much earlier: time marks say when a line
    /// *begins*, and a highlight a blink early reads along instead of behind. The Swift default
    /// is [`DEFAULT_LEAD_SECS`].
    pub fn current_line(&self, at_secs: f64, lead_secs: f64) -> Option<usize> {
        if !self.is_synced() {
            return None;
        }
        let t = at_secs + lead_secs;
        // The last line with time <= t; times are sorted.
        let reached = self
            .lines
            .partition_point(|l| l.time_secs.is_some_and(|z| z <= t));
        reached.checked_sub(1)
    }

    /// Where a tap on line `index` seeks to.
    pub fn seek_target(&self, index: usize) -> Option<f64> {
        self.lines.get(index)?.time_secs.map(|t| t.max(0.0))
    }

    /// **Reads an `.lrc` file.**
    ///
    /// * `[mm:ss.xx]Text`, also several time marks before one line (`[00:12.00][01:30.00]Chorus`):
    ///   the line then stands several times.
    /// * `[offset:+500]` shifts everything; **plus means earlier**, as the format describes.
    /// * Header lines like `[ar:...]`, `[ti:...]` are dropped, and so are the word marks of the
    ///   extended format (`<00:12.30>`).
    /// * Without a single time mark it is an unsynced text.
    pub fn parse_lrc(text: &str) -> Self {
        let mut timed: Vec<(f64, String)> = Vec::new();
        let mut free: Vec<String> = Vec::new();
        let mut offset = 0.0_f64;

        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        for raw in text.split('\n') {
            let mut rest = raw.trim_matches(is_blank);
            let mut times: Vec<f64> = Vec::new();
            let mut is_header = false;

            while rest.starts_with('[') {
                let Some(close) = rest.find(']') else { break };
                let inner = &rest[1..close];
                if let Some(time) = time_mark(inner) {
                    times.push(time);
                } else if let Some(colon) = inner.find(':') {
                    if inner[..colon].to_lowercase() == "offset"
                        && let Ok(value) = inner[colon + 1..].trim_matches(is_blank).parse::<f64>()
                        && value.is_finite()
                    {
                        offset = value / 1000.0;
                    }
                    is_header = true;
                } else {
                    break;
                }
                rest = &rest[close + 1..];
            }

            let content = without_word_marks(rest).trim_matches(is_blank).to_string();
            if !times.is_empty() {
                for t in times {
                    timed.push((t, content.clone()));
                }
            } else if !is_header {
                free.push(content);
            }
        }

        if timed.is_empty() {
            // Empty lines at the edges carry nothing; in the middle they separate verses.
            let start = free
                .iter()
                .position(|l| !l.is_empty())
                .unwrap_or(free.len());
            let end = free
                .iter()
                .rposition(|l| !l.is_empty())
                .map_or(start, |i| i + 1);
            return Self::new(
                free[start..end]
                    .iter()
                    .map(|l| LyricLine::new(None, l.clone()))
                    .collect(),
            );
        }
        Self::new(
            timed
                .into_iter()
                .map(|(t, s)| LyricLine::new(Some((t - offset).max(0.0)), s))
                .collect(),
        )
    }
}

/// How much earlier the highlight moves on by default (seconds).
pub const DEFAULT_LEAD_SECS: f64 = 0.2;

/// `Foundation`'s `.whitespaces`: space, tab and the Unicode space separators, no line breaks.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            ))
}

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx`, `mm:ss.xxx`, also `mm:ss:xx` and hours (`h:mm:ss.xx`).
pub fn time_mark(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    // A colon before the hundredths (`01:02:34`) is an old way to write it: the last part has two
    // digits and the middle one carries the seconds.
    let mut numbers: Vec<String> = parts.iter().map(|p| (*p).to_string()).collect();
    if numbers.len() == 3
        && numbers[2].chars().count() == 2
        && numbers[1].parse::<u32>().unwrap_or(99) < 60
        && numbers[0].parse::<u32>().unwrap_or(99) < 60
        && !numbers[1].contains('.')
    {
        numbers = vec![numbers[0].clone(), format!("{}.{}", numbers[1], numbers[2])];
    }
    let mut seconds = 0.0_f64;
    let last = numbers.len() - 1;
    for (i, part) in numbers.iter().enumerate() {
        if i == last {
            let s: f64 = part.parse().ok()?;
            if !(s >= 0.0 && (s < 60.0 || numbers.len() == 1)) {
                return None;
            }
            seconds = seconds * 60.0 + s;
        } else {
            if !part.chars().all(char::is_numeric) {
                return None;
            }
            let whole: u32 = part.parse().ok()?;
            seconds = seconds * 60.0 + f64::from(whole);
        }
    }
    Some(seconds)
}

/// Drops `<mm:ss.xx>` word marks; other angle brackets stay.
fn without_word_marks(text: &str) -> String {
    if !text.contains('<') {
        return text.to_string();
    }
    let mut result = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        result.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>').map(|i| open + i) else {
            result.push_str(&rest[open..]);
            return result;
        };
        if time_mark(&rest[open + 1..close]).is_none() {
            // Not a time mark: the text means the character.
            result.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(l: &Lyrics) -> Vec<Option<f64>> {
        l.lines().iter().map(|l| l.time_secs).collect()
    }

    // LRC: Zeiten, Kopfzeilen und mehrere Marken vor einer Zeile
    #[test]
    fn lrc_times_headers_and_several_marks() {
        let text = "[ar:Lina Brenner]\n[ti:Nachtfahrt]\n[00:04.20]und du drehst das Radio lauter\n\
                    [00:00.00]Die Stadt geht aus, Laterne f\u{fc}r Laterne\n\
                    [00:09.05][01:30.5]Halt nicht an, die Stra\u{df}e kennt den Weg\n[00:13.80]";
        let l = Lyrics::parse_lrc(text);
        assert!(l.is_synced());
        assert_eq!(
            times(&l),
            [Some(0.0), Some(4.2), Some(9.05), Some(13.8), Some(90.5)]
        );
        assert_eq!(
            l.lines()[0].text,
            "Die Stadt geht aus, Laterne f\u{fc}r Laterne"
        );
        assert!(l.lines()[3].is_pause());
        assert_eq!(
            l.lines()[4].text,
            "Halt nicht an, die Stra\u{df}e kennt den Weg"
        );
    }

    // LRC: [offset:+500] zieht alles eine halbe Sekunde vor
    #[test]
    fn offset_plus_means_earlier() {
        let l = Lyrics::parse_lrc("[offset:+500]\n[00:10.00]a\n[00:00.20]b");
        assert_eq!(times(&l), [Some(0.0), Some(9.5)]);
    }

    // LRC: Wortmarken fallen weg, andere spitze Klammern bleiben
    #[test]
    fn word_marks_go_other_angle_brackets_stay() {
        let l = Lyrics::parse_lrc("[00:01.00]<00:01.00>Halt <00:01.50>nicht <a> an");
        assert_eq!(l.lines()[0].text, "Halt nicht <a> an");
    }

    // LRC: alte Schreibweise mm:ss:xx und Stunden
    #[test]
    fn old_spelling_and_hours() {
        assert_eq!(time_mark("01:02:50"), Some(62.5));
        assert_eq!(time_mark("1:02:03.5"), Some(3723.5));
        assert_eq!(time_mark("00:12"), Some(12.0));
        assert_eq!(time_mark("ar"), None);
        assert_eq!(time_mark("00:75.0"), None);
    }

    // Ohne Zeitmarken ist es ein ungetakteter Text, leere Ränder fallen weg
    #[test]
    fn without_marks_it_is_unsynced_and_the_edges_go() {
        let l = Lyrics::parse_lrc("\nerste Zeile\n\nzweite Strophe\n\n");
        assert!(!l.is_synced());
        let texts: Vec<&str> = l.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["erste Zeile", "", "zweite Strophe"]);
        assert_eq!(l.current_line(10.0, DEFAULT_LEAD_SECS), None);
        assert_eq!(l.seek_target(0), None);
    }

    // Die aktuelle Zeile folgt der Zeit, mit kurzem Vorlauf
    #[test]
    fn the_current_line_follows_the_time_with_a_short_lead() {
        let l = Lyrics::new(vec![
            LyricLine::new(Some(1.0), "a"),
            LyricLine::new(Some(4.2), "b"),
            LyricLine::new(Some(9.05), "c"),
            LyricLine::new(Some(13.8), "d"),
        ]);
        assert_eq!(l.current_line(0.0, 0.0), None);
        assert_eq!(l.current_line(1.0, 0.0), Some(0));
        assert_eq!(l.current_line(4.1, 0.0), Some(0));
        assert_eq!(l.current_line(4.1, DEFAULT_LEAD_SECS), Some(1));
        assert_eq!(l.current_line(9.1, 0.0), Some(2));
        assert_eq!(l.current_line(500.0, 0.0), Some(3));
        assert_eq!(l.seek_target(2), Some(9.05));
        assert_eq!(l.seek_target(9), None);
    }

    // Zeilen ohne Zeit fallen aus einem getakteten Text heraus
    #[test]
    fn lines_without_time_drop_out_of_a_synced_text() {
        let l = Lyrics::new(vec![
            LyricLine::new(Some(2.0), "b"),
            LyricLine::new(None, "x"),
            LyricLine::new(Some(1.0), "a"),
        ]);
        let texts: Vec<&str> = l.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["a", "b"]);
    }

    // Alle Zeilen zur selben Zeit: ungetaktet, Reihenfolge bleibt
    #[test]
    fn all_lines_at_the_same_time_are_unsynced() {
        let l = Lyrics::new(vec![
            LyricLine::new(Some(0.0), "eins"),
            LyricLine::new(Some(0.0), "zwei"),
            LyricLine::new(Some(0.0), "drei"),
        ]);
        assert!(!l.is_synced());
        let texts: Vec<&str> = l.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["eins", "zwei", "drei"]);
        assert_eq!(l.current_line(12.0, DEFAULT_LEAD_SECS), None);
        // A single timed line stays synced.
        assert!(Lyrics::new(vec![LyricLine::new(Some(3.0), "nur")]).is_synced());
    }

    #[test]
    fn unsorted_lines_are_ordered_by_time_and_equal_times_keep_their_order() {
        let l = Lyrics::parse_lrc("[00:30.00]c\n[00:10.00]a\n[00:20.00]b1\n[00:20.00]b2");
        let text: Vec<&str> = l.lines().iter().map(|x| x.text.as_str()).collect();
        assert_eq!(text, ["a", "b1", "b2", "c"]);
        assert_eq!(times(&l), [Some(10.0), Some(20.0), Some(20.0), Some(30.0)]);
        assert_eq!(l.current_line(25.0, 0.0), Some(2));
    }

    #[test]
    fn several_marks_with_an_offset_and_an_unsorted_chorus() {
        // The chorus comes first in the file but late in the song.
        let l = Lyrics::parse_lrc(
            "[offset:-1000]\n[01:30.00][00:20.00]Chorus\n[00:05.00]Verse\n[ar:Someone]",
        );
        let pairs: Vec<(f64, &str)> = l
            .lines()
            .iter()
            .map(|x| (x.time_secs.unwrap_or(-1.0), x.text.as_str()))
            .collect();
        // Minus means later.
        assert_eq!(pairs, [(6.0, "Verse"), (21.0, "Chorus"), (91.0, "Chorus")]);
    }

    #[test]
    fn an_offset_never_pushes_a_line_before_the_start() {
        let l = Lyrics::parse_lrc("[offset:+3000]\n[00:01.00]a\n[00:05.00]b");
        assert_eq!(times(&l), [Some(0.0), Some(2.0)]);
    }

    #[test]
    fn a_synced_line_without_text_is_a_pause_and_a_text_of_pauses_is_empty() {
        let l = Lyrics::parse_lrc("[00:01.00]a\n[00:03.00]\n[00:05.00]b\n\n   \n");
        assert_eq!(l.lines().len(), 3);
        assert!(l.lines()[1].is_pause());
        assert!(!l.is_empty());
        assert!(Lyrics::parse_lrc("[00:01.00]\n[00:02.00]   ").is_empty());
        assert!(Lyrics::parse_lrc("").is_empty());
        assert!(Lyrics::parse_lrc("\n\n  \n").is_empty());
    }

    #[test]
    fn crlf_and_stray_brackets_do_not_break_a_line() {
        let l = Lyrics::parse_lrc("[00:01.00]a [live]\r\n[00:02.00]b\r\n[broken");
        assert_eq!(times(&l), [Some(1.0), Some(2.0)]);
        assert_eq!(l.lines()[0].text, "a [live]");
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// `[mm:ss.xxx]` for a time in milliseconds.
        fn mark(ms: u64) -> String {
            format!(
                "[{:02}:{:02}.{:03}]",
                ms / 60_000,
                (ms / 1000) % 60,
                ms % 1000
            )
        }

        fn ms(t: Option<f64>) -> Option<u64> {
            t.map(|t| (t * 1000.0).round() as u64)
        }

        /// Lines with strictly rising start times (in ms) and text the format can carry.
        fn lines() -> impl Strategy<Value = Vec<(u64, String)>> {
            proptest::collection::vec(
                (1u64..40_000, "[a-zA-Z0-9\u{e4}\u{f6}\u{fc} .,!?'-]{0,24}"),
                1..30,
            )
            .prop_map(|gaps| {
                let mut at = 0u64;
                gaps.into_iter()
                    .map(|(gap, text)| {
                        at += gap;
                        (at, text.trim().to_owned())
                    })
                    .collect()
            })
        }

        proptest! {
            // Writing lines as an .lrc text and reading it back gives the same lines.
            #[test]
            fn an_lrc_text_round_trips(lines in lines()) {
                let text: String = lines
                    .iter()
                    .map(|(t, s)| format!("{}{s}\n", mark(*t)))
                    .collect();
                let parsed = Lyrics::parse_lrc(&text);
                prop_assert!(parsed.is_synced());
                let got: Vec<(u64, String)> = parsed
                    .lines()
                    .iter()
                    .map(|l| (ms(l.time_secs).unwrap(), l.text.clone()))
                    .collect();
                prop_assert_eq!(got, lines);
            }

            // The file order does not matter: lines come out ordered by time, and the highlight
            // only ever moves forward while the song plays.
            #[test]
            fn parsed_lines_are_ordered_and_the_current_line_never_moves_back(
                lines in lines(),
                shuffle in any::<u64>(),
                probes in proptest::collection::vec(0u64..2_000_000, 2..20),
            ) {
                let mut mixed = lines.clone();
                // A deterministic shuffle of the file order.
                let n = mixed.len();
                for i in 0..n {
                    mixed.swap(i, (shuffle as usize).wrapping_add(i * 7919) % n);
                }
                let text: String = mixed
                    .iter()
                    .map(|(t, s)| format!("{}{s}\n", mark(*t)))
                    .collect();
                let parsed = Lyrics::parse_lrc(&text);
                let times: Vec<u64> = parsed.lines().iter().map(|l| ms(l.time_secs).unwrap()).collect();
                prop_assert!(times.windows(2).all(|w| w[0] <= w[1]));
                prop_assert_eq!(times.len(), lines.len());
                let mut sorted = probes.clone();
                sorted.sort_unstable();
                let mut last = None;
                for p in sorted {
                    let now = parsed.current_line(p as f64 / 1000.0, 0.0);
                    prop_assert!(now >= last);
                    last = now;
                }
            }

            // Several marks before one text: the text stands once per mark.
            #[test]
            fn several_marks_make_several_lines(
                marks in proptest::collection::btree_set(0u64..3_000_000, 1..8),
                text in "[a-z]{1,10}",
            ) {
                let line: String = marks.iter().map(|m| mark(*m)).collect::<String>() + &text;
                let parsed = Lyrics::parse_lrc(&line);
                let got: Vec<u64> = parsed.lines().iter().map(|l| ms(l.time_secs).unwrap()).collect();
                prop_assert_eq!(got, marks.iter().copied().collect::<Vec<_>>());
                prop_assert!(parsed.lines().iter().all(|l| l.text == text));
            }

            // `[offset:+n]` moves every line n ms earlier, but never before the start.
            #[test]
            fn the_offset_shifts_every_line(lines in lines(), offset in -5_000i64..5_000) {
                let mut text = format!("[offset:{offset:+}]\n");
                for (t, s) in &lines {
                    text.push_str(&format!("{}{s}\n", mark(*t)));
                }
                let want: Vec<u64> = lines
                    .iter()
                    .map(|(t, _)| (*t as i64 - offset).max(0) as u64)
                    .collect();
                // Lines that all land on the start are no synced text any more.
                prop_assume!(want.len() == 1 || want.iter().any(|t| *t != want[0]));
                let parsed = Lyrics::parse_lrc(&text);
                let got: Vec<u64> = parsed.lines().iter().map(|l| ms(l.time_secs).unwrap()).collect();
                prop_assert_eq!(got, want);
            }

            // Whatever the text is, reading it never panics, and what comes out is ordered.
            #[test]
            fn any_text_parses_without_a_panic(text in "\\PC{0,200}") {
                let parsed = Lyrics::parse_lrc(&text);
                if parsed.is_synced() {
                    let times: Vec<f64> = parsed.lines().iter().filter_map(|l| l.time_secs).collect();
                    prop_assert!(times.windows(2).all(|w| w[0] <= w[1]));
                }
                let _ = time_mark(&text);
            }

            // Brackets, colons and digits in every order: the nastiest input for the mark reader.
            #[test]
            fn bracket_soup_parses_without_a_panic(text in "[\\[\\]0-9:.<>a-z+\\- \\n]{0,120}") {
                let parsed = Lyrics::parse_lrc(&text);
                prop_assert!(parsed.lines().iter().all(|l| l.time_secs.is_none_or(|t| t >= 0.0)));
            }
        }
    }
}
