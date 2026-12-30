//! **An error that arrives as a file.** Subsonic servers answer every request with HTTP 200, also a
//! download they refuse: the "song" is then a small JSON or XML text. A sign-in page of a proxy or
//! a hotel network looks the same. The content type says nothing reliable (servers send songs with
//! a wrong one), so the first bytes decide: no audio file starts with readable `{` or `<` text.

use super::state::FailKind;

/// How many of the first bytes [`refusal`] needs.
pub const HEAD_BYTES: usize = 1024;

/// How a loaded file failed when it is an error text and not a song (or a cover); `None` for a real
/// file. `head` are its first [`HEAD_BYTES`] bytes. Only "it does not exist" (code 70) is the last
/// word about one song; a refused sign-in or a server in trouble would hit every song.
pub fn refusal(head: &[u8]) -> Option<FailKind> {
    let head = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let first = head.iter().find(|b| !b.is_ascii_whitespace())?;
    let readable = head
        .iter()
        .all(|b| !b.is_ascii_control() || b.is_ascii_whitespace());
    if !matches!(*first, b'{' | b'<') || !readable {
        return None;
    }
    let text = String::from_utf8_lossy(head).to_ascii_lowercase();
    // A cover may be a drawing, which is XML too.
    if text.contains("<svg") {
        return None;
    }
    Some(if error_code(&text) == Some(70) {
        FailKind::Permanent
    } else {
        FailKind::Transient
    })
}

/// The number after `code` in the `error` part: `"code":70` or `code="70"`.
fn error_code(text: &str) -> Option<u32> {
    let (_, error) = text.split_once("error")?;
    let (_, code) = error.split_once("code")?;
    let digits: String = code
        .trim_start_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | ':' | '='))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_text_is_no_song() {
        let json = |code: u32| {
            format!(
                r#"{{"subsonic-response":{{"status":"failed","version":"1.16.1","error":{{"code":{code},"message":"No"}}}}}}"#
            )
        };
        assert_eq!(refusal(json(40).as_bytes()), Some(FailKind::Transient));
        assert_eq!(refusal(json(0).as_bytes()), Some(FailKind::Transient));
        assert_eq!(refusal(json(70).as_bytes()), Some(FailKind::Permanent));
        let xml = |code: u32| {
            format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<subsonic-response status=\"failed\"><error code=\"{code}\" message=\"No\"/></subsonic-response>"
            )
        };
        assert_eq!(refusal(xml(50).as_bytes()), Some(FailKind::Transient));
        assert_eq!(refusal(xml(70).as_bytes()), Some(FailKind::Permanent));
        assert_eq!(
            refusal(b"\r\n<!DOCTYPE html><html><body>Sign in</body></html>"),
            Some(FailKind::Transient)
        );
    }

    #[test]
    fn audio_and_pictures_are_taken_whatever_they_start_with() {
        for head in [
            b"ID3\x04\x00\x00\x00\x00\x00\x00".as_slice(),
            b"\xff\xfb\x90\x64\x00\x00",
            b"fLaC\x00\x00\x00\x22",
            b"OggS\x00\x02",
            b"\x00\x00\x00\x20ftypM4A ",
            b"RIFF\x24\x00\x00\x00WAVE",
            b"{\x00\x01\x02 raw samples",
            b"<\x00\x01\x02 raw samples",
            b"",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        ] {
            assert_eq!(refusal(head), None, "{head:?}");
        }
    }
}
