//! Every text a music screen state shows is a key of the shared catalogue with an English wording:
//! a missing key would show German on every other language. Scans the sources of the music view
//! models and the music core for literal keys passed to the translator.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use swiftly_l10n::{Catalog, Locale, Translator};

/// The Rust files under `dir`, recursively.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Reads a Rust string literal that starts at `text[0] == '"'`; `None` for anything it cannot read.
fn literal(text: &str) -> Option<String> {
    let mut chars = text.chars();
    if chars.next() != Some('"') {
        return None;
    }
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'u' => {
                    let rest: String = chars.by_ref().take_while(|c| *c != '}').collect();
                    let hex = rest.trim_start_matches('{');
                    out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
                }
                // A line continuation: skip the line break and the indentation after it.
                '\n' => {
                    let rest: String = chars.clone().collect();
                    let skipped = rest.len() - rest.trim_start().len();
                    for _ in 0..rest[..skipped].chars().count() {
                        chars.next();
                    }
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// The literal keys handed to `.t(`, `.t_args(`, `.plural(` and `.t_package(` in `source`.
fn keys_in(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for call in [".t(", ".t_args(", ".plural(", ".t_package("] {
        let mut from = 0;
        while let Some(at) = source[from..].find(call) {
            let start = from + at + call.len();
            from = start;
            if let Some(key) = literal(source[start..].trim_start()) {
                keys.push(key);
            }
        }
    }
    keys
}

fn all_keys() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&crates.join("swiftly-music-vm/src"), &mut files);
    rust_files(&crates.join("swiftly-music/src"), &mut files);
    let mut keys = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("read");
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        keys.extend(keys_in(&source).into_iter().map(|k| (name.clone(), k)));
    }
    keys.sort();
    keys.dedup();
    keys
}

#[test]
fn the_scanner_reads_the_shapes_the_sources_use() {
    let keys = keys_in(
        "tr.t(\"Kein Netz\"); tr.t_args(\n    \"%lld Songs\",\n &[]); tr.plural(\"Ger\\u{e4}t\", 1, &[]); tr.t(key)",
    );
    assert_eq!(keys, ["Kein Netz", "%lld Songs", "Gerät"]);
}

#[test]
fn the_music_screens_use_many_keys() {
    // Guards the scan itself: an empty scan would pass the next test without checking anything.
    assert!(all_keys().len() > 100, "{}", all_keys().len());
}

#[test]
fn every_key_of_a_music_screen_is_in_the_catalogue_with_english() {
    let catalog = Catalog::builtin();
    let missing: Vec<String> = all_keys()
        .into_iter()
        .filter(|(_, key)| catalog.get(key).and_then(|e| e.text("en")).is_none())
        .map(|(file, key)| format!("{file}: {key:?}"))
        .collect();
    assert!(
        missing.is_empty(),
        "{} keys without English:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn the_search_state_texts_are_english_in_english() {
    let tr = Translator::new(Locale::parse("en"));
    for key in [
        "Zuletzt gesucht",
        "Nichts gefunden",
        "Kein Netz",
        "Erneut versuchen",
        "Top-Treffer",
        "Nicht in deiner Bibliothek",
        "Künstler",
    ] {
        assert_ne!(tr.t(key), key, "{key} is shown in German on English");
    }
}
