//! Edge cases of the Subsonic answers: empty, missing fields, huge numbers, unicode.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use futures_executor::block_on;
use swiftly_music::SubsonicMusic;
use swiftly_music::source::{MusicError, MusicSource};
use swiftly_net::MockTransport;
use swiftly_subsonic::{Credentials, SubsonicClient};

type Source = SubsonicMusic<MockTransport>;

fn source(endpoint: &str, body: &str) -> Source {
    let mock = MockTransport::new().route(&format!("{endpoint}.view"), 200, body);
    let credentials = Credentials::new("https://music.example.org", "demo", "demo").unwrap();
    SubsonicMusic::new(SubsonicClient::new(mock, credentials).with_salt("abc"))
}

fn envelope(body: &str) -> String {
    format!(r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1",{body}}}}}"#)
}

#[test]
fn an_album_without_songs_is_an_empty_track_list() {
    for body in [
        r#""album":{"id":"a","name":"Leer"}"#,
        r#""album":{"id":"a","name":"Leer","song":[]}"#,
        r#""album":{"id":"a","name":"Leer","songCount":0,"song":[]}"#,
    ] {
        let s = source("getAlbum", &envelope(body));
        let detail = block_on(s.album("a")).expect(body);
        assert!(detail.tracks.is_empty(), "{body}");
        assert_eq!(detail.album.title, "Leer");
    }
}

#[test]
fn songs_with_missing_optional_fields_still_parse() {
    let body = envelope(
        r#""album":{"id":"a","name":"A","song":[{"id":"s1","title":"Nur Titel"},{"id":"s2","title":"X","duration":0}]}"#,
    );
    let detail = block_on(source("getAlbum", &body).album("a")).expect("album");
    assert_eq!(detail.tracks.len(), 2);
    assert_eq!(detail.tracks[0].title, "Nur Titel");
    assert_eq!(detail.tracks[0].duration_secs, None);
}

#[test]
fn unicode_titles_survive_unchanged() {
    let title = "日本語 \u{1F3B5} Ünïcödé \u{202E}rtl";
    let body = envelope(&format!(
        r#""album":{{"id":"a","name":"{title}","song":[{{"id":"s","title":"{title}","artist":"Björk"}}]}}"#
    ));
    let detail = block_on(source("getAlbum", &body).album("a")).expect("album");
    assert_eq!(detail.album.title, title);
    assert_eq!(detail.tracks[0].title, title);
}

#[test]
fn huge_numbers_do_not_panic() {
    let body = envelope(
        r#""album":{"id":"a","name":"A","songCount":99999999999999999999,"song":[{"id":"s","title":"T","duration":1e30,"playCount":18446744073709551615,"track":-5,"size":9223372036854775807}]}"#,
    );
    // Either a tolerant parse or a clean error, never a panic.
    let _ = block_on(source("getAlbum", &body).album("a"));
    let body = envelope(
        r#""album":{"id":"a","name":"A","song":[{"id":"s","title":"T","duration":4294967296,"playCount":4294967296}]}"#,
    );
    let _ = block_on(source("getAlbum", &body).album("a"));
}

#[test]
fn an_empty_playlist_list_and_empty_search_are_empty() {
    let s = source("getPlaylists", &envelope(r#""playlists":{}"#));
    assert!(block_on(s.playlists()).expect("playlists").is_empty());
    let s = source("search3", &envelope(r#""searchResult3":{}"#));
    let r = block_on(s.search("")).expect("search");
    assert!(r.tracks.is_empty() && r.albums.is_empty() && r.artists.is_empty());
}

#[test]
fn a_failed_envelope_is_a_clean_error() {
    let body = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#;
    let err = block_on(source("getAlbum", body).album("a")).unwrap_err();
    assert!(
        matches!(err, MusicError::Server { code: 40, .. }),
        "{err:?}"
    );
    for junk in [
        "",
        "null",
        "[]",
        "{}",
        "<html>",
        "{\"subsonic-response\":null}",
    ] {
        assert!(
            block_on(source("getAlbum", junk).album("a")).is_err(),
            "{junk}"
        );
    }
}
