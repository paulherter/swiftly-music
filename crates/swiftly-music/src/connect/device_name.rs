//! A device name as a person gave it, even if it was bent on the way (`Geraetename.lesbar`).
//!
//! Jellyfin takes the name from the `Authorization: MediaBrowser Device="…"` header and
//! percent-decodes it there. A program that sends the name raw, with the typographic apostrophe
//! macOS puts into every computer name (U+2019), sends three UTF-8 bytes over a header that only
//! knows Latin-1: "Paul’s MacBook" arrives as "Paulâ" plus two invisible control characters.
//!
//! Repaired is only what reads back unambiguously:
//! 1. percent encoding nobody resolved ("Paul%E2%80%99s");
//! 2. UTF-8 read as Latin-1 or Windows-1252 ("Paulâ€™s"), only if the bytes back are valid UTF-8
//!    ("Café" stays "Café");
//! 3. control characters drop out.

/// The readable name; the raw one if nothing readable is left.
pub fn readable(raw: &str) -> String {
    let mut name = raw.to_owned();
    if clearly_encoded(&name)
        && let Some(free) = percent_decode(&name)
    {
        name = free;
    }
    name = read_back(&name);
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let done = clean
        .trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
        .to_owned();
    if done.is_empty() {
        raw.to_owned()
    } else {
        done
    }
}

fn has_hex_pair_at(b: &[u8], i: usize) -> bool {
    b.get(i) == Some(&b'%')
        && b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
        && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
}

/// Is the name really encoded, or does the `%` stand literally? An encoder replaces every space;
/// a literal space next to a `%20` means nobody encoded it ("R%20D Lab" is called that).
fn clearly_encoded(name: &str) -> bool {
    let b = name.as_bytes();
    if !(0..b.len()).any(|i| has_hex_pair_at(b, i)) {
        return false;
    }
    let space = name.contains(' ');
    let encoded_space = name.to_ascii_lowercase().contains("%20");
    !(space && encoded_space)
}

/// Like Foundation's `removingPercentEncoding`: `None` for a stray `%` or invalid UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if !has_hex_pair_at(b, i) {
                return None;
            }
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The characters Windows-1252 puts at 0x80 to 0x9F.
fn windows_1252(c: char) -> Option<u8> {
    Some(match c as u32 {
        0x20AC => 0x80,
        0x201A => 0x82,
        0x0192 => 0x83,
        0x201E => 0x84,
        0x2026 => 0x85,
        0x2020 => 0x86,
        0x2021 => 0x87,
        0x02C6 => 0x88,
        0x2030 => 0x89,
        0x0160 => 0x8A,
        0x2039 => 0x8B,
        0x0152 => 0x8C,
        0x017D => 0x8E,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201C => 0x93,
        0x201D => 0x94,
        0x2022 => 0x95,
        0x2013 => 0x96,
        0x2014 => 0x97,
        0x02DC => 0x98,
        0x2122 => 0x99,
        0x0161 => 0x9A,
        0x203A => 0x9B,
        0x0153 => 0x9C,
        0x017E => 0x9E,
        0x0178 => 0x9F,
        _ => return None,
    })
}

/// UTF-8 that was read as Latin-1 / Windows-1252, back into characters.
fn read_back(s: &str) -> String {
    // Only if the first byte of a UTF-8 sequence is there (Â to ô).
    if !s.chars().any(|c| (0xC2..=0xF4).contains(&(c as u32))) {
        return s.to_owned();
    }
    let mut bytes = Vec::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) < 0x100 {
            bytes.push(c as u32 as u8);
        } else if let Some(b) = windows_1252(c) {
            bytes.push(b);
        } else {
            return s.to_owned();
        }
    }
    match String::from_utf8(bytes) {
        Ok(new) if new != s => new,
        _ => s.to_owned(),
    }
}
