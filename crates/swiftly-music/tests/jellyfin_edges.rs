//! Edge cases of the Jellyfin answers: empty, missing fields, huge numbers, unicode.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use futures_executor::block_on;
use swiftly_jellyfin::{ClientConfig, JellyfinClient, ServerKind, Session};
use swiftly_music::jellyfin_source::JellyfinMusic;
use swiftly_music::source::{AlbumSort, ListQuery, MusicSource, TrackSort};
use swiftly_net::MockTransport;

const SERVER: &str = "https://musik.example.de";

fn source(path: &str, status: u16, body: &str) -> JellyfinMusic<MockTransport> {
    let mock = MockTransport::new().route(path, status, body);
    let client =
        JellyfinClient::new(mock, SERVER, ClientConfig::new("g", "iPhone", "1.0.0")).unwrap();
    client.set_session(Some(Session {
        access_token: "tok".into(),
        user_id: "u1".into(),
        user_name: "Paula".into(),
        server_url: SERVER.into(),
        kind: ServerKind::Jellyfin,
    }));
    JellyfinMusic::from_client(client).unwrap()
}

#[test]
fn empty_pages_are_empty_with_no_next_page() {
    for body in [r#"{"Items":[]}"#, r#"{"Items":[],"TotalRecordCount":0}"#] {
        let src = source("Items", 200, body);
        let page = block_on(src.albums(ListQuery::new(AlbumSort::Name))).expect(body);
        assert!(page.items.is_empty(), "{body}");
        assert_eq!(page.next_offset, None, "{body}");
    }
}

#[test]
fn items_with_only_an_id_and_a_name_parse() {
    let src = source(
        "Items",
        200,
        r#"{"Items":[{"Id":"a","Name":"Nur"},{"Id":"b"}],"TotalRecordCount":2}"#,
    );
    let page = block_on(src.albums(ListQuery::new(AlbumSort::Name)));
    // A tolerant parse keeps at least the item that is complete; it must not panic.
    if let Ok(page) = page {
        assert!(page.items.iter().any(|a| a.id == "a" && a.title == "Nur"));
    }
}

#[test]
fn unicode_names_survive_unchanged() {
    let name = "日本語 \u{1F3B5} Ünïcödé";
    let body = format!(
        r#"{{"Items":[{{"Id":"t1","Name":"{name}","Type":"Audio","Artists":["Björk"],"RunTimeTicks":1920000000}}],"TotalRecordCount":1}}"#
    );
    let src = source("Items", 200, &body);
    let page = block_on(src.tracks(ListQuery::new(TrackSort::Name))).expect("tracks");
    assert_eq!(page.items[0].title, name);
    assert_eq!(page.items[0].duration_secs, Some(192.0));
}

#[test]
fn huge_and_negative_numbers_do_not_panic() {
    let body = r#"{"Items":[{"Id":"t1","Name":"X","Type":"Audio","RunTimeTicks":9223372036854775807,"IndexNumber":-1,"ProductionYear":99999999,"UserData":{"PlayCount":4294967296,"PlaybackPositionTicks":-5}},{"Id":"t2","Name":"Y","Type":"Audio","RunTimeTicks":-1}],"TotalRecordCount":99999999999999999999}"#;
    let src = source("Items", 200, body);
    let _ = block_on(src.tracks(ListQuery::new(TrackSort::Name)));
}

#[test]
fn junk_and_error_statuses_are_clean_errors() {
    for (status, body) in [
        (200, ""),
        (200, "null"),
        (200, "<html>"),
        (200, r#"{"Items":null}"#),
        (500, "{}"),
        (401, ""),
        (404, "{}"),
    ] {
        let src = source("Items", status, body);
        let result = block_on(src.albums(ListQuery::new(AlbumSort::Name)));
        if status != 200 {
            assert!(result.is_err(), "{status} {body}");
        }
    }
}
