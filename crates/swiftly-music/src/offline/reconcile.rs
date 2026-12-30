//! **Setting the directory right by what is really on the disk.**
//!
//! The directory (the index) is saved after every finished file, but the disk can still differ
//! from it: the app is killed while a background transfer finishes (the file lands, nobody
//! reports it), or a `Delete` command was queued and never ran (the index forgot the file, the
//! disk did not). The host therefore lists the account's folder at start
//! ([`crate::offline::Command::ListFolder`]) and the manager takes over what belongs to a wanted
//! track and deletes the rest of its own kind ([`crate::offline::Offline`], `Event::FolderListed`).
//!
//! Only files that look like ours are ever deleted ([`is_ours`]); anything else in the folder (the
//! old app's `verzeichnis.json`, for one) is left alone.

/// One file the host found in the account's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFile {
    /// The file name, no folder.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

/// Endings of a half-loaded file: never complete, always deleted.
const PARTIAL: [&str; 6] = [
    ".part",
    ".partial",
    ".tmp",
    ".download",
    ".crdownload",
    ".aria2",
];

/// Whether this is a half-loaded file.
pub fn is_partial(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PARTIAL.iter().any(|ext| lower.ends_with(ext))
}

/// Whether a file name is one the download manager writes: a song (`<id letters>-<hash>.<ext>`,
/// see [`super::file_stem`]), a cover (`cover-<stem>.img`) or a half-loaded file. The old app's
/// index and everything else are not.
pub fn is_ours(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return false;
    }
    if is_partial(name) {
        return true;
    }
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if let Some(album) = stem.strip_prefix("cover-") {
        return ext == "img" && is_stem(album);
    }
    if ext.is_empty() || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    is_stem(stem)
}

/// Whether this is a [`super::file_stem`]: letters and digits, `-`, the hash in lower-case hex.
fn is_stem(stem: &str) -> bool {
    let Some((readable, hash)) = stem.rsplit_once('-') else {
        return false;
    };
    (1..=16).contains(&hash.len())
        && hash
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        && readable.chars().all(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offline::{cover_name, file_stem};

    #[test]
    fn our_names_are_found_and_foreign_ones_are_not() {
        let long = "x".repeat(80);
        for id in ["a1", "ÄÖ-weird id/with:chars", "", long.as_str()] {
            assert!(is_ours(&format!("{}.flac", file_stem(id))), "{id}");
            assert!(is_ours(&cover_name(id)), "{id}");
        }
        assert!(is_ours("a1-ff.mp3.part"));
        assert!(is_ours("whatever.TMP"));
        for foreign in [
            "verzeichnis.json",
            "notes.txt",
            "",
            "a/b-1.mp3",
            ".hidden-1.mp3",
            "x-zz.mp3",
            "noext-ab",
        ] {
            assert!(!is_ours(foreign), "{foreign}");
        }
    }
}
