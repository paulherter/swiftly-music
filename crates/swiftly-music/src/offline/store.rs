//! **The directory over a restart**, in the style of [`crate::persist`]: a versioned document
//! (`{"version": 1, "data": ...}`), one unreadable entry never loses the others, another version
//! or garbage counts as absent. Every field except the ids has a default, so an older document
//! without newer fields stays readable.
//!
//! [`decode_legacy`] reads the `verzeichnis.json` of the Swift app (German keys, dates in seconds
//! since 2001-01-01), so what was downloaded there is found again in the same account folder.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::directory::{Collection, Directory, StoredFile};
use crate::model::{AudioFormat, CollectionKind, CollectionRef, ImageRef, Track, UnixMillis};
use crate::persist::{decode, encode};
use crate::source::PlayKind;

fn direct() -> PlayKind {
    PlayKind::Direct
}

#[derive(Serialize, Deserialize)]
struct FileDoc {
    track: Track,
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default = "direct")]
    kind: PlayKind,
    #[serde(default)]
    mime: Option<String>,
    #[serde(default)]
    loaded_at: UnixMillis,
}

#[derive(Serialize, Deserialize)]
struct CollectionDoc {
    reference: CollectionRef,
    #[serde(default)]
    tracks: Vec<Track>,
    #[serde(default)]
    created: UnixMillis,
}

#[derive(Serialize, Deserialize, Default)]
struct Doc {
    #[serde(default)]
    files: Vec<Value>,
    #[serde(default)]
    collections: Vec<Value>,
    /// Album id to cover file name; absent in older documents.
    #[serde(default)]
    covers: std::collections::BTreeMap<String, String>,
}

/// The directory as stored.
pub fn encode_directory(dir: &Directory) -> Vec<u8> {
    let files = dir
        .files()
        .filter_map(|f| {
            serde_json::to_value(FileDoc {
                track: f.track.clone(),
                path: f.path.clone(),
                size: f.size,
                kind: f.kind,
                mime: f.mime.clone(),
                loaded_at: f.loaded_at,
            })
            .ok()
        })
        .collect();
    let collections = dir
        .collections()
        .filter_map(|c| {
            serde_json::to_value(CollectionDoc {
                reference: c.reference.clone(),
                tracks: c.tracks.clone(),
                created: c.created,
            })
            .ok()
        })
        .collect();
    encode(&Doc {
        files,
        collections,
        covers: dir
            .covers()
            .map(|(a, n)| (a.to_owned(), n.to_owned()))
            .collect(),
    })
}

/// The directory from stored bytes; empty when nothing usable is stored.
pub fn decode_directory(bytes: &[u8]) -> Directory {
    let Some(doc) = decode::<Doc>(bytes) else {
        return Directory::new();
    };
    let files = doc
        .files
        .into_iter()
        .filter_map(|v| serde_json::from_value::<FileDoc>(v).ok())
        .map(|d| StoredFile {
            track: d.track,
            path: d.path,
            size: d.size,
            kind: d.kind,
            mime: d.mime,
            loaded_at: d.loaded_at,
        })
        .collect();
    let collections = doc
        .collections
        .into_iter()
        .filter_map(|v| serde_json::from_value::<CollectionDoc>(v).ok())
        .map(|d| Collection {
            reference: d.reference,
            tracks: d.tracks,
            created: d.created,
        })
        .collect();
    Directory::from_parts(files, collections).with_covers(doc.covers)
}

// ---------------------------------------------------------------- the Swift app's file

/// Seconds from 1970-01-01 to Swift's reference date 2001-01-01.
const SWIFT_REFERENCE_SECS: f64 = 978_307_200.0;

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key)?.as_f64().filter(|n| n.is_finite())
}

fn whole(v: &Value, key: &str) -> Option<i64> {
    v.get(key)?.as_i64()
}

fn small(v: &Value, key: &str) -> Option<u32> {
    whole(v, key).and_then(|n| u32::try_from(n).ok())
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key)?.as_bool()
}

/// A Swift `Date` (seconds since 2001) as Unix milliseconds; a missing or odd value is 0.
fn legacy_time(v: &Value, key: &str) -> UnixMillis {
    number(v, key).map_or(0, |secs| {
        ((secs + SWIFT_REFERENCE_SECS) * 1000.0).round() as i64
    })
}

fn legacy_image(v: &Value, key: &str) -> Option<ImageRef> {
    let image = v.get(key)?;
    Some(ImageRef {
        id: text(image, "id")?,
        tag: text(image, "marke"),
        backdrop: flag(image, "hintergrund").unwrap_or(false),
    })
}

fn legacy_track(v: &Value) -> Option<Track> {
    let format = v.get("format").map(|f| AudioFormat {
        codec: text(f, "codec"),
        container: text(f, "behaelter"),
        bitrate_kbps: small(f, "bitrate"),
        mime: text(f, "mime"),
        ..AudioFormat::default()
    });
    Some(Track {
        id: text(v, "id")?,
        title: text(v, "titel").unwrap_or_default(),
        artist: text(v, "kuenstler"),
        artists: v
            .get("kuenstlerliste")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        artist_id: text(v, "kuenstlerID"),
        album: text(v, "album"),
        album_id: text(v, "albumID"),
        track_number: small(v, "nummer"),
        disc_number: small(v, "cd"),
        duration_secs: number(v, "dauer"),
        image: legacy_image(v, "bild"),
        favourite: flag(v, "favorit").unwrap_or(false),
        format,
        source_id: text(v, "quellID"),
        size_bytes: whole(v, "groesse").and_then(|n| u64::try_from(n).ok()),
        is_audiobook_part: flag(v, "istHoerbuch").unwrap_or(false),
        resume_secs: number(v, "fortsetzen"),
        has_lyrics: flag(v, "hatLiedtext"),
        genre: text(v, "genre"),
        year: whole(v, "jahr").and_then(|n| i32::try_from(n).ok()),
        ..Track::default()
    })
}

fn legacy_file(v: &Value) -> Option<StoredFile> {
    Some(StoredFile {
        track: legacy_track(v.get("lied")?)?,
        path: text(v, "pfad")?,
        size: whole(v, "groesse")
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(0),
        kind: match text(v, "art").as_deref() {
            Some("umgewandelt") => PlayKind::Transcoded,
            _ => PlayKind::Direct,
        },
        mime: text(v, "mime"),
        loaded_at: legacy_time(v, "geladen"),
    })
}

fn legacy_collection(v: &Value) -> Option<Collection> {
    let r = v.get("verweis")?;
    let kind = match text(r, "art")?.as_str() {
        "album" => CollectionKind::Album,
        "kuenstler" => CollectionKind::Artist,
        "playlist" => CollectionKind::Playlist,
        "hoerbuch" => CollectionKind::Audiobook,
        _ => return None,
    };
    let reference = CollectionRef {
        image: legacy_image(r, "bild"),
        time: number(r, "zeit").map(|_| legacy_time(r, "zeit")),
        ..CollectionRef::new(
            kind,
            text(r, "kennung")?,
            text(r, "titel").unwrap_or_default(),
        )
    };
    let tracks = v
        .get("lieder")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(legacy_track).collect())
        .unwrap_or_default();
    Some(Collection {
        reference,
        tracks,
        created: legacy_time(v, "angelegt"),
    })
}

/// The directory from the Swift app's `verzeichnis.json`; `None` when it is not that document.
pub fn decode_legacy(bytes: &[u8]) -> Option<Directory> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let object = root.as_object()?;
    let files = object
        .get("dateien")
        .and_then(Value::as_object)
        .map(|m| m.values().filter_map(legacy_file).collect())
        .unwrap_or_default();
    let collections = object
        .get("sammlungen")
        .and_then(Value::as_object)
        .map(|m| m.values().filter_map(legacy_collection).collect())
        .unwrap_or_default();
    Some(Directory::from_parts(files, collections))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offline::directory::Progress;
    use proptest::prelude::*;

    fn ident() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9]{1,8}"
    }

    fn track() -> impl Strategy<Value = Track> {
        (
            ident(),
            "[ -~äöü]{0,12}",
            proptest::option::of(1u64..500_000_000),
            proptest::option::of(0.0f64..40_000.0),
            proptest::option::of(ident()),
        )
            .prop_map(|(id, title, size, duration, album)| Track {
                size_bytes: size,
                duration_secs: duration,
                album_id: album,
                ..Track::new(id, title)
            })
    }

    fn file_of(track: Track) -> impl Strategy<Value = StoredFile> {
        (
            0u64..500_000_000,
            any::<bool>(),
            proptest::option::of("audio/[a-z]{3,5}"),
            0i64..2_000_000_000_000,
        )
            .prop_map(move |(size, direct, mime, loaded_at)| StoredFile {
                path: format!("{}.flac", track.id),
                track: track.clone(),
                size,
                kind: if direct {
                    PlayKind::Direct
                } else {
                    PlayKind::Transcoded
                },
                mime,
                loaded_at,
            })
    }

    fn kind() -> impl Strategy<Value = CollectionKind> {
        prop_oneof![
            Just(CollectionKind::Album),
            Just(CollectionKind::Playlist),
            Just(CollectionKind::Audiobook)
        ]
    }

    fn directory() -> impl Strategy<Value = Directory> {
        let collection = (
            kind(),
            ident(),
            "[ -~]{0,10}",
            proptest::collection::vec(track(), 0..6),
            0i64..1000,
        );
        proptest::collection::vec(collection, 0..6)
            .prop_flat_map(|collections| {
                let mut tracks: Vec<Track> = collections
                    .iter()
                    .flat_map(|(_, _, _, t, _)| t.clone())
                    .collect();
                // A file without a collection (an orphan) must survive as well.
                tracks.push(Track::new("orphan", ""));
                let files = proptest::collection::vec(
                    proptest::sample::select(tracks).prop_flat_map(file_of),
                    0..8,
                );
                (Just(collections), files)
            })
            .prop_map(|(collections, files)| {
                let mut dir = Directory::new();
                for (kind, id, title, tracks, created) in collections {
                    dir.add_collection(CollectionRef::new(kind, id, title), tracks, created);
                }
                for f in files {
                    dir.record(f);
                }
                dir
            })
    }

    proptest! {
        #[test]
        fn the_directory_round_trips(dir in directory()) {
            prop_assert_eq!(decode_directory(&encode_directory(&dir)), dir);
        }
    }

    /// The literal JSON of `alteAblage` (RegelnTests.swift): an old file without the newer fields.
    #[test]
    fn an_old_directory_without_new_fields_stays_readable() {
        let json = r#"
        {"dateien":{"a":{"lied":{"id":"a","titel":"Auffahrt"},"pfad":"a.flac"}},
         "sammlungen":{"album:al1":{"verweis":{"art":"album","kennung":"al1","titel":"Nachtfahrt"},
                                    "lieder":[{"id":"a","titel":"Auffahrt"}]}}}
        "#;
        let dir = decode_legacy(json.as_bytes()).expect("reads");
        assert!(dir.is_loaded("a"));
        assert_eq!(dir.file("a").expect("file").kind, PlayKind::Direct);
        assert!(!dir.file("a").expect("file").track.favourite);
        assert_eq!(dir.progress("album:al1"), Progress::Whole);
        // And what we write reads back the same.
        assert_eq!(decode_directory(&encode_directory(&dir)), dir);
    }

    #[test]
    fn the_legacy_file_keeps_sizes_kinds_and_dates() {
        let json = r#"{"dateien":{"b":{"lied":{"id":"b","titel":"B","kuenstler":"X","groesse":123,
            "format":{"codec":"flac","behaelter":"flac"}},"pfad":"b.mp3","groesse":456,
            "art":"umgewandelt","mime":"audio/mpeg","geladen":0.0}},
            "sammlungen":{"hoerbuch:h1":{"verweis":{"art":"hoerbuch","kennung":"h1","titel":"H"},
            "lieder":[{"id":"b","titel":"B"}],"angelegt":86400.0}}}"#;
        let dir = decode_legacy(json.as_bytes()).expect("reads");
        let f = dir.file("b").expect("file");
        assert_eq!((f.size, f.kind), (456, PlayKind::Transcoded));
        assert_eq!(f.mime.as_deref(), Some("audio/mpeg"));
        // 2001-01-01 as Unix milliseconds.
        assert_eq!(f.loaded_at, 978_307_200_000);
        assert_eq!(f.track.size_bytes, Some(123));
        assert_eq!(
            f.track.format.as_ref().and_then(|x| x.container.as_deref()),
            Some("flac")
        );
        let c = dir.collection("audiobook:h1").expect("collection");
        assert_eq!(c.created, 978_307_200_000 + 86_400_000);
    }

    #[test]
    fn garbage_or_another_version_counts_as_absent() {
        assert_eq!(decode_directory(b"not json"), Directory::new());
        assert_eq!(
            decode_directory(br#"{"version":2,"data":{"files":[],"collections":[]}}"#),
            Directory::new()
        );
        assert!(decode_legacy(b"[1,2]").is_none());
    }

    #[test]
    fn one_unreadable_entry_does_not_lose_the_others() {
        let good = CollectionDoc {
            reference: CollectionRef::new(CollectionKind::Album, "a", "A"),
            tracks: vec![Track::new("t", "T")],
            created: 5,
        };
        let doc = Doc {
            files: vec![serde_json::json!({"nonsense": true})],
            collections: vec![
                serde_json::json!(42),
                serde_json::to_value(good).expect("value"),
            ],
            ..Doc::default()
        };
        let dir = decode_directory(&encode(&doc));
        assert_eq!(dir.collections().count(), 1);
        assert_eq!(dir.files().count(), 0);
    }
}
