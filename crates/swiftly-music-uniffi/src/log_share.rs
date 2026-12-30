//! **"Protokoll teilen"**: the text of the share file, worded by the core (the Player's layout and
//! redaction rules from `swiftly-support`, with the Music name in the first line).
//!
//! The host keeps the ring of log lines (it collects them from the core and from itself), takes
//! the last hour and gives the lines here with its version and system line; the core redacts
//! every line once more (a credential never leaves in a file, whatever put it in the ring), words the
//! file and the host only writes it and opens the share sheet.

use swiftly_support::log_ring;

/// The file as it is shared: `Swiftly Music <version>`, the system line, `Stand <UTC time>`, an
/// empty line, then the lines (credentials blacked out) or the note that the last hour is empty.
/// `version` is what the host shows in the settings ("1.2 (45)"), `system` comes from
/// [`log_share_system_ios`] or [`log_share_system_macos`], `now_unix_seconds` is the time of sharing.
#[uniffi::export]
pub fn log_share_text(
    version: String,
    system: String,
    now_unix_seconds: f64,
    lines: Vec<String>,
) -> String {
    share(&version, &system, now_unix_seconds, &lines)
}

/// `Swiftly-Protokoll.txt`.
#[uniffi::export]
pub fn log_share_file_name() -> String {
    log_ring::SHARE_FILE_NAME.to_owned()
}

/// The iOS system line: `iOS 18.1.0 · iPhone`.
#[uniffi::export]
pub fn log_share_system_ios(major: i64, minor: i64, patch: i64, model: String) -> String {
    log_ring::share_system_ios(major, minor, patch, &model)
}

/// The macOS system line: `macOS 15.1.0`.
#[uniffi::export]
pub fn log_share_system_macos(major: i64, minor: i64, patch: i64) -> String {
    log_ring::share_system_macos(major, minor, patch)
}

fn share(version: &str, system: &str, now: f64, lines: &[String]) -> String {
    let redacted: Vec<String> = lines
        .iter()
        .map(|l| subsonic_secrets(&log_ring::redact(l)))
        .collect();
    log_ring::share_text(
        &format!("Swiftly Music {version}"),
        system,
        &log_ring::iso8601_utc(now),
        &redacted,
    )
}

/// The one-letter secrets of a Subsonic address (`t` token, `s` salt, `p` password), which the
/// Player's rules do not know (it has no Subsonic): `?u=anna&t=abc&s=xyz` becomes `?u=anna&t=…&s=…`.
fn subsonic_secrets(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(['?', '&']) {
        let (head, tail) = rest.split_at(at + 1);
        out.push_str(head);
        rest = tail;
        let name_end = rest.find('=').unwrap_or(0);
        if name_end == 1 && matches!(rest.as_bytes()[0], b't' | b's' | b'p') {
            out.push_str(&rest[..2]);
            rest = &rest[2..];
            let value_end = rest
                .find(|c: char| {
                    c == '&' || c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')')
                })
                .unwrap_or(rest.len());
            out.push('\u{2026}');
            rest = &rest[value_end..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_has_the_players_layout_with_the_music_name() {
        let text = log_share_text(
            "1.2 (45)".into(),
            log_share_system_ios(18, 1, 0, "iPhone".into()),
            1_700_000_000.0,
            vec!["12:00:00.000 [net] ok".into()],
        );
        assert_eq!(
            text,
            "Swiftly Music 1.2 (45)\niOS 18.1.0 \u{b7} iPhone\nStand 2023-11-14T22:13:20Z\n\n12:00:00.000 [net] ok"
        );
        assert_eq!(log_share_file_name(), "Swiftly-Protokoll.txt");
        assert_eq!(log_share_system_macos(15, 1, 0), "macOS 15.1.0");
    }

    #[test]
    fn credentials_are_blacked_out_and_the_server_address_stays() {
        let text = share(
            "1",
            "iOS 18.0.0",
            0.0,
            &[
                "GET https://music.example.org/rest/ping?u=anna&t=abc123&s=xyz token=secret".into(),
                "Authorization: MediaBrowser Token=\"zzz\"".into(),
                "x pw=abc".into(),
            ],
        );
        assert!(text.contains("music.example.org"), "{text}");
        for secret in ["abc123", "secret", "zzz", "pw=abc"] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
        // A second pass changes nothing: the ring already redacted on entry.
        let again = share(
            "1",
            "iOS 18.0.0",
            0.0,
            &text.lines().skip(4).map(str::to_owned).collect::<Vec<_>>(),
        );
        assert_eq!(
            again.lines().skip(4).collect::<Vec<_>>(),
            text.lines().skip(4).collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_empty_hour_says_so() {
        let text = share("1", "macOS 15.0.0", 0.0, &[]);
        assert!(text.ends_with(log_ring::SHARE_EMPTY_NOTE), "{text}");
        assert!(text.contains("\nStand 1970-01-01T00:00:00Z\n\n"), "{text}");
    }
}
