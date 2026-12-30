//! Marks an address as a **progressive** stream: a body without an end or a length that plays while it
//! arrives (a server transcode). The mark rides on the address as a fragment, which no server ever
//! sees, so the engine seam (`load(url, ...)`) stays as it is.
//!
//! The mark also says how a seek is served:
//! - [`SeekMode::TimeOffset`]: the server starts the stream at a time given in the address (Subsonic
//!   `timeOffset`; measured on Navidrome: the body is shorter by the offset).
//! - [`SeekMode::Discard`]: the server cannot be asked (Jellyfin: the demo server ignored
//!   `StartTimeTicks`); a seek ahead decodes and drops until the target, a seek back starts the stream
//!   again.

const MARK: &str = "#swiftly-progressive=";
const LENGTH: &str = "length_ms=";

/// How a seek in a progressive stream is served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekMode {
    /// Ask the server to start at the time (`timeOffset=<seconds>`).
    TimeOffset,
    /// Decode and drop up to the target; a seek back starts again from the beginning.
    Discard,
}

impl SeekMode {
    fn word(self) -> &'static str {
        match self {
            Self::TimeOffset => "timeoffset",
            Self::Discard => "discard",
        }
    }
}

/// The address with the progressive mark.
pub fn mark(url: &str, mode: SeekMode) -> String {
    format!(
        "{}{MARK}{}",
        url.split('#').next().unwrap_or(url),
        mode.word()
    )
}

/// The address with the progressive mark and the length of the song in milliseconds (the exact end of
/// a converted stream: its encoder pads the last frame, the decoder must cut at the real length).
pub fn mark_with_length(url: &str, mode: SeekMode, length_ms: Option<u64>) -> String {
    match length_ms.filter(|l| *l > 0) {
        Some(l) => format!("{}&{LENGTH}{l}", mark(url, mode)),
        None => mark(url, mode),
    }
}

/// The song length in milliseconds carried by the mark, if any.
pub fn length_ms(url: &str) -> Option<u64> {
    let (_, fragment) = url.split_once('#')?;
    fragment
        .split('&')
        .find_map(|p| p.strip_prefix(LENGTH))?
        .parse()
        .ok()
}

/// The address without the mark, and the mode; `None` for an address that is not progressive.
pub fn parse(url: &str) -> Option<(String, SeekMode)> {
    let (clean, fragment) = url.split_once('#')?;
    let word = fragment.split('&').next().unwrap_or(fragment);
    let mode = match format!("#{word}").strip_prefix(MARK)? {
        "timeoffset" => SeekMode::TimeOffset,
        "discard" => SeekMode::Discard,
        _ => return None,
    };
    Some((clean.to_owned(), mode))
}

/// The address to start the stream at `seconds` (whole seconds, rounded down): with
/// [`SeekMode::TimeOffset`] it carries `timeOffset`, with [`SeekMode::Discard`] it never changes.
pub fn start_at(clean: &str, mode: SeekMode, seconds: f64) -> String {
    let whole = seconds.max(0.0).floor() as u64;
    if mode == SeekMode::Discard || whole == 0 {
        return clean.to_owned();
    }
    let join = if clean.contains('?') { '&' } else { '?' };
    format!("{clean}{join}timeOffset={whole}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_round_trips_and_plain_addresses_are_not_progressive() {
        let u = "https://s/rest/stream.view?id=1&format=mp3";
        for mode in [SeekMode::TimeOffset, SeekMode::Discard] {
            assert_eq!(parse(&mark(u, mode)), Some((u.to_owned(), mode)));
        }
        assert_eq!(parse(u), None);
        assert_eq!(parse("https://s/a.mp3#other"), None);
        let with = mark_with_length(u, SeekMode::Discard, Some(105_394));
        assert_eq!(parse(&with), Some((u.to_owned(), SeekMode::Discard)));
        assert_eq!(length_ms(&with), Some(105_394));
        assert_eq!(length_ms(&mark(u, SeekMode::Discard)), None);
    }

    #[test]
    fn start_at_adds_the_offset_only_for_time_offset() {
        let u = "https://s/rest/stream.view?id=1";
        assert_eq!(
            start_at(u, SeekMode::TimeOffset, 61.9),
            format!("{u}&timeOffset=61")
        );
        assert_eq!(start_at(u, SeekMode::TimeOffset, 0.4), u);
        assert_eq!(start_at(u, SeekMode::Discard, 90.0), u);
        assert_eq!(
            start_at("https://s/x", SeekMode::TimeOffset, 5.0),
            "https://s/x?timeOffset=5"
        );
    }
}
