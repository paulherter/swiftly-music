//! **Several artists as a list, not as a raw tag** (`Kuenstlernamen.swift`).
//!
//! A track with guests often carries one tag like "Ikkimel;nocashfromparents;Florida Juicy".
//! Jellyfin splits it only if the library is set up so and otherwise delivers exactly this text as
//! the single name in `Artists`. OpenSubsonic knows `artists`, older servers only `artist`. So:
//! take the server's list, split every entry again at `;` and ` / `, drop duplicates.
//!
//! ` / ` only with spaces: "AC/DC" stays one name.

use std::collections::HashSet;

use crate::model::{Album, ArtistRef, Track};

/// Splits a tag into names.
pub fn split(raw: &str) -> Vec<String> {
    raw.split(';')
        .flat_map(|part| part.split(" / "))
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// The names of a list, each split, without duplicates (case-insensitive), in their order.
pub fn list(names: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::new();
    for name in names.iter().flat_map(|n| split(n)) {
        if seen.insert(name.to_lowercase()) {
            result.push(name);
        }
    }
    result
}

/// **"A, B und C"** — in English "A, B, and C", as the language writes it. `None` without names.
/// `locale` is `de`, `de_DE`, `en-US` and so on; unknown languages are written like English.
pub fn line(names: &[String], locale: &str) -> Option<String> {
    let (first, rest) = names.split_first()?;
    let Some((last, middle)) = rest.split_last() else {
        return Some(first.clone());
    };
    let (language, region) = split_locale(locale);
    let (and, serial_comma) = list_words(&language, &region);
    let mut text = first.clone();
    for name in middle {
        text.push_str(", ");
        text.push_str(name);
    }
    if !middle.is_empty() && serial_comma {
        text.push(',');
    }
    text.push(' ');
    text.push_str(and);
    text.push(' ');
    text.push_str(last);
    Some(text)
}

/// **The first list that holds anything, split** (Jellyfin: the track's artist list, else the raw
/// artist names, else the album artist).
pub fn first_list(lists: &[&[String]]) -> Vec<String> {
    lists
        .iter()
        .map(|l| list(l))
        .find(|names| !names.is_empty())
        .unwrap_or_default()
}

/// Whether two lists name the same artists, in whatever order.
pub fn same(a: &[String], b: &[String]) -> bool {
    let set = |l: &[String]| l.iter().map(|n| n.to_lowercase()).collect::<HashSet<_>>();
    set(a) == set(b)
}

/// **Every shown name with the page it opens.** The names are those of the artist line; the id
/// comes from the server's entry of that name. An entry whose raw name holds several artists
/// ("A;B" under one id) gives its id to the first of them. Without any entry only one id is known,
/// and it belongs to the first name.
fn links(names: Vec<String>, refs: &[ArtistRef], first_id: Option<&String>) -> Vec<ArtistRef> {
    let known: Vec<(String, &String)> = refs
        .iter()
        .filter_map(|r| {
            let id = r.id.as_ref().filter(|id| !id.is_empty())?;
            Some((split(&r.name).first()?.to_lowercase(), id))
        })
        .collect();
    names
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            let id = if known.is_empty() {
                first_id.filter(|id| at == 0 && !id.is_empty())
            } else {
                let key = name.to_lowercase();
                known.iter().find(|(n, _)| *n == key).map(|(_, id)| *id)
            };
            ArtistRef {
                id: id.cloned(),
                name,
            }
        })
        .collect()
}

fn split_locale(locale: &str) -> (String, String) {
    let mut parts = locale.split(['_', '-']);
    let language = parts.next().unwrap_or("").to_lowercase();
    let region = parts.find(|p| p.len() == 2).unwrap_or("").to_uppercase();
    (language, region)
}

/// The word for "and" and whether three or more names take a comma before it.
fn list_words(language: &str, region: &str) -> (&'static str, bool) {
    match language {
        "de" => ("und", false),
        "fr" => ("et", false),
        "es" => ("y", false),
        "it" | "pt" => ("e", false),
        "nl" => ("en", false),
        "sv" => ("och", false),
        "da" | "nb" | "no" => ("og", false),
        "pl" => ("i", false),
        "ru" => ("\u{438}", false),
        "tr" => ("ve", false),
        // English: the serial comma in the US (and where no region is given), none elsewhere.
        _ => ("and", matches!(region, "" | "US" | "CA" | "PH")),
    }
}

impl Track {
    /// The artists of this track: the server's list, else split from the line (also for tracks
    /// stored before the list existed).
    pub fn artist_names(&self) -> Vec<String> {
        let from = if self.artists.is_empty() {
            self.artist.iter().cloned().collect()
        } else {
            self.artists.clone()
        };
        list(&from)
    }

    /// The same artists, each with the id its page opens under, if the server gave one.
    pub fn artist_links(&self) -> Vec<ArtistRef> {
        links(
            self.artist_names(),
            &self.artist_refs,
            self.artist_id.as_ref(),
        )
    }
}

impl Album {
    /// The artists of this album: the server's list, else split from the line.
    pub fn artist_names(&self) -> Vec<String> {
        let from = if self.artists.is_empty() {
            self.artist.iter().cloned().collect()
        } else {
            self.artists.clone()
        };
        list(&from)
    }

    /// The same artists, each with the id its page opens under, if the server gave one.
    pub fn artist_links(&self) -> Vec<ArtistRef> {
        links(
            self.artist_names(),
            &self.artist_refs,
            self.artist_id.as_ref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    // "Ein roher Tag wird an Semikolon und Schrägstrich mit Leerzeichen zerlegt"
    #[test]
    fn a_raw_tag_is_split_at_semicolons_and_spaced_slashes() {
        assert_eq!(
            split("Ikkimel;nocashfromparents;Florida Juicy"),
            ["Ikkimel", "nocashfromparents", "Florida Juicy"]
        );
        assert_eq!(split("A / B; C"), ["A", "B", "C"]);
        assert_eq!(split("AC/DC"), ["AC/DC"]);
        assert!(split(" ; ").is_empty());
    }

    // "Die Liste zerlegt jeden Eintrag und streicht Doppelte"
    #[test]
    fn the_list_splits_every_entry_and_drops_duplicates() {
        assert_eq!(list(&names(&["A;B", "b", "C"])), ["A", "B", "C"]);
    }

    // "Die Zeile folgt der Sprache"
    #[test]
    fn the_line_follows_the_language() {
        for (locale, list, expected) in [
            ("de_DE", &["A"][..], "A"),
            ("de_DE", &["A", "B"], "A und B"),
            ("de_DE", &["A", "B", "C"], "A, B und C"),
            ("en_US", &["A", "B"], "A and B"),
        ] {
            assert_eq!(
                line(&names(list), locale).as_deref(),
                Some(expected),
                "{locale} {list:?}"
            );
        }
    }

    // "Englisch mit drei Namen: Kommas und „and“"
    #[test]
    fn english_with_three_names_commas_and_and() {
        let text = line(&names(&["A", "B", "C"]), "en_US").unwrap_or_default();
        assert_eq!(text, "A, B, and C");
        assert!(text.starts_with("A, B") && text.ends_with("and C"));
        // Outside the US there is no serial comma.
        assert_eq!(
            line(&names(&["A", "B", "C"]), "en_GB").as_deref(),
            Some("A, B and C")
        );
    }

    // "Jellyfin: die erste Liste mit Inhalt, zerlegt"
    #[test]
    fn the_first_list_with_content_split() {
        let album = names(&["Albumk\u{fc}nstler"]);
        assert_eq!(
            first_list(&[&[], &names(&["Ikkimel;Florida Juicy"]), &album]),
            ["Ikkimel", "Florida Juicy"]
        );
        assert_eq!(first_list(&[&[], &[], &album]), ["Albumk\u{fc}nstler"]);
        assert!(first_list(&[&[], &names(&[" ; "])]).is_empty());
    }

    // "Ohne Namen keine Zeile"
    #[test]
    fn no_names_no_line() {
        assert_eq!(line(&[], "de"), None);
    }

    // "Ein Lied ohne Liste zerlegt seine Zeile — auch ein altes, abgelegtes"
    #[test]
    fn a_track_without_a_list_splits_its_line_also_an_old_stored_one() {
        let old = Track {
            artist: Some("Ikkimel;nocashfromparents".into()),
            ..Track::new("1", "x")
        };
        assert_eq!(old.artist_names(), ["Ikkimel", "nocashfromparents"]);
        let new = Track {
            artist: Some("egal".into()),
            artists: names(&["A", "B"]),
            ..Track::new("2", "y")
        };
        assert_eq!(new.artist_names(), ["A", "B"]);
        let json = serde_json::to_string(&new).expect("encode");
        assert_eq!(
            serde_json::from_str::<Track>(&json)
                .expect("decode")
                .artists,
            ["A", "B"]
        );
        // A missing key does not throw the whole value away.
        let sparse: Track = serde_json::from_str(r#"{"id":"3"}"#).expect("sparse");
        assert_eq!(sparse.title, "");
    }

    #[test]
    fn every_artist_has_the_id_of_its_own_entry() {
        let track = Track {
            artists: names(&["Anna", "Ben", "Cleo"]),
            artist_refs: vec![ArtistRef::new("b", "ben"), ArtistRef::new("a", "Anna")],
            artist_id: Some("a".into()),
            ..Track::new("1", "x")
        };
        let ids: Vec<(String, Option<String>)> = track
            .artist_links()
            .into_iter()
            .map(|a| (a.name, a.id))
            .collect();
        assert_eq!(
            ids,
            [
                ("Anna".into(), Some("a".into())),
                ("Ben".into(), Some("b".into())),
                ("Cleo".into(), None),
            ]
        );
    }

    #[test]
    fn a_raw_tag_under_one_id_gives_it_to_the_first_name() {
        let album = Album {
            artist: Some("Anna;Ben".into()),
            artist_refs: vec![ArtistRef::new("ab", "Anna;Ben")],
            ..Album::new("1", "x")
        };
        let links = album.artist_links();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0], ArtistRef::new("ab", "Anna"));
        assert_eq!(links[1].id, None);
    }

    #[test]
    fn a_track_stored_before_the_list_keeps_its_one_artist() {
        let old: Track =
            serde_json::from_str(r#"{"id":"1","artist":"Anna","artist_id":"a"}"#).expect("old");
        assert_eq!(old.artist_links(), [ArtistRef::new("a", "Anna")]);
        let nameless: Track = serde_json::from_str(r#"{"id":"1"}"#).expect("nameless");
        assert!(nameless.artist_links().is_empty());
    }

    // "Gleich heißt: dieselben Namen, egal in welcher Folge"
    #[test]
    fn same_means_the_same_names_in_any_order() {
        assert!(same(&names(&["A", "B"]), &names(&["b", "a"])));
        assert!(!same(&names(&["A"]), &names(&["A", "B"])));
    }
}
