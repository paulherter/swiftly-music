#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{RecordingSink, now};
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, Artist, ImageRef, SourceKind, Track};
use swiftly_music::{AccountKey, MockSource, MusicSource};
use swiftly_music_vm::{
    ArtistIntent, ArtistScreen, ArtistVm, MissingRelease, MusicAccount, RequestPhase,
};
use swiftly_net::{Method, MockTransport};

const ENGINE: &str =
    r#"{"name":"Swiftly Engine","product":"swiftly-engine","apiVersion":"1.0","features":[]}"#;
const CARD: &str =
    r#"{"artist":{"id":"ar1","name":"Anna","mbid":"m-anna"},"genres":[],"albums":[]}"#;
const DISCOGRAPHY: &str = r#"{"artist":{"mbid":"m-anna","name":"Anna","inLibrary":true},"albums":[
 {"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","year":2026,"coverUrl":"/swiftly/v1/music/cover/release-group/g-new","inLibrary":false,"requested":null},
 {"mbid":"g-single","title":"Solo","artist":"Anna","artistMbid":"m-anna","primaryType":"Single","year":2025,"coverUrl":"/swiftly/v1/music/cover/release-group/g-single","inLibrary":false,"requested":{"id":"r1","state":"pending"}},
 {"mbid":"g-live","title":"Live","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","secondaryTypes":["Live"],"year":2024,"coverUrl":"/x","inLibrary":false,"requested":null},
 {"mbid":"g-guest","title":"Gast","artist":"Ben","artistMbid":"m-ben","primaryType":"Single","year":2023,"coverUrl":"/x","inLibrary":false,"requested":null},
 {"mbid":"g-have","title":"Alpha","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","year":2023,"coverUrl":"/swiftly/v1/music/cover/release-group/g-have","inLibrary":true,"requested":null}]}"#;

fn source() -> MockSource {
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://engine.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![Album {
        artist_id: Some("ar1".into()),
        image: Some(ImageRef::new("a1")),
        year: Some(2023),
        ..Album::new("a1", "Alpha")
    }])
    .with_artists(vec![Artist::new("ar1", "Anna")])
    .with_tracks(vec![Track {
        artist_id: Some("ar1".into()),
        album_id: Some("a1".into()),
        ..Track::new("t1", "Song")
    }])
}

fn jellyfin_account() -> MusicAccount {
    MusicAccount::Jellyfin {
        server: "https://engine.example.org".into(),
        user_id: "u1".into(),
        user_name: "anna".into(),
        token: "tok-secret".into(),
        server_name: "Home".into(),
        server_description: "Jellyfin".into(),
    }
}

fn page(transport: MockTransport, account: MusicAccount) -> (common::Rig, ArtistVm<MockTransport>) {
    let rig = common::Rig::new(transport);
    let dynamic: Arc<dyn MusicSource> = Arc::new(source());
    rig.core.adopt(account, dynamic);
    let vm = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    (rig, vm)
}

fn missing_of(vm: &ArtistVm<MockTransport>) -> Vec<MissingRelease> {
    let ArtistScreen::Loaded { missing, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    missing.clone()
}

fn engine_transport() -> MockTransport {
    MockTransport::new()
        .route("swiftly/v1/system", 200, ENGINE)
        .route("swiftly/v1/music/artists/ar1", 200, CARD)
        .route("swiftly/v1/music-requests/artists/m-anna", 200, DISCOGRAPHY)
        .route_method(
            Method::Post,
            "swiftly/v1/music/requests",
            200,
            r#"{"state":"pending"}"#,
        )
}

#[test]
fn an_engine_gives_the_artists_missing_albums_with_their_request_state() {
    let (_rig, vm) = page(engine_transport(), jellyfin_account());
    let missing = missing_of(&vm);
    // Live, a guest appearance and what the library holds stay out; newest first.
    assert_eq!(
        missing.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(),
        ["g-new", "g-single"]
    );
    assert_eq!(missing[0].phase, RequestPhase::Idle);
    assert_eq!(
        missing[1].phase,
        RequestPhase::Requested,
        "asked for before"
    );
    assert_eq!(missing[0].artist, "Anna");
    assert!(missing[0].image_url.as_deref().is_some_and(|u| {
        u.starts_with("https://engine.example.org/swiftly/v1/music/cover/release-group/g-new")
    }));
    assert_eq!(missing[0].image_auth.as_deref(), Some("Bearer tok-secret"));
}

#[test]
fn a_release_the_engine_sends_twice_stands_there_once() {
    let twice = DISCOGRAPHY.replacen(
        r#""albums":["#,
        r#""albums":[{"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","year":2026,"inLibrary":false,"requested":null},"#,
        1,
    );
    let transport = MockTransport::new()
        .route("swiftly/v1/system", 200, ENGINE)
        .route("swiftly/v1/music/artists/ar1", 200, CARD)
        .route("swiftly/v1/music-requests/artists/m-anna", 200, &twice);
    let (_rig, vm) = page(transport, jellyfin_account());
    let keys: Vec<String> = missing_of(&vm).into_iter().map(|m| m.key).collect();
    assert_eq!(keys, ["g-new", "g-single"]);
}

#[test]
fn the_request_goes_idle_sending_requested_and_posts_the_album() {
    let (rig, vm) = page(engine_transport(), jellyfin_account());
    vm.send(ArtistIntent::RequestMissing {
        key: "g-new".into(),
    });
    assert_eq!(
        missing_of(&vm)[0].phase,
        RequestPhase::Sending,
        "before the answer"
    );
    rig.spawner.run_all();
    assert_eq!(missing_of(&vm)[0].phase, RequestPhase::Requested);
    let post = rig
        .transport
        .requests()
        .into_iter()
        .find(|r| r.method == Method::Post)
        .expect("a POST");
    assert!(post.url.path().ends_with("/swiftly/v1/music/requests"));
    let body = String::from_utf8(post.body.clone().expect("body")).expect("utf8");
    assert!(
        body.contains(r#""kind":"album""#) && body.contains(r#""mbid":"g-new""#),
        "{body}"
    );
    assert!(
        body.contains(r#""title":"Neu""#) && body.contains(r#""artist":"Anna""#),
        "{body}"
    );
    // A second tap on a requested album sends nothing.
    let before = rig.transport.requests().len();
    vm.send(ArtistIntent::RequestMissing {
        key: "g-new".into(),
    });
    rig.spawner.run_all();
    assert_eq!(rig.transport.requests().len(), before);
}

#[test]
fn a_refused_request_fails_and_a_new_tap_tries_again() {
    let transport = MockTransport::new()
        .route("swiftly/v1/system", 200, ENGINE)
        .route("swiftly/v1/music/artists/ar1", 200, CARD)
        .route("swiftly/v1/music-requests/artists/m-anna", 200, DISCOGRAPHY)
        .route_method(
            Method::Post,
            "swiftly/v1/music/requests",
            429,
            r#"{"code":"quota"}"#,
        )
        .route_method(Method::Post, "swiftly/v1/music/requests", 200, "{}");
    let (rig, vm) = page(transport, jellyfin_account());
    vm.send(ArtistIntent::RequestMissing {
        key: "g-new".into(),
    });
    rig.spawner.run_all();
    assert_eq!(missing_of(&vm)[0].phase, RequestPhase::Failed);
    vm.send(ArtistIntent::RequestMissing {
        key: "g-new".into(),
    });
    rig.spawner.run_all();
    assert_eq!(missing_of(&vm)[0].phase, RequestPhase::Requested);
}

#[test]
fn without_an_engine_there_is_nothing_missing_and_nothing_to_request() {
    // A plain Jellyfin: the Engine question gets a 404, nothing else is asked.
    let jelly = MockTransport::new().route("swiftly/v1/system", 404, "Not Found");
    let (rig, vm) = page(jelly, jellyfin_account());
    assert!(missing_of(&vm).is_empty());
    vm.send(ArtistIntent::RequestMissing {
        key: "g-new".into(),
    });
    rig.spawner.run_all();
    assert!(
        rig.transport
            .requests()
            .iter()
            .all(|r| r.method != Method::Post)
    );
    assert!(
        rig.transport
            .requests()
            .iter()
            .all(|r| !r.url.path().contains("music-requests")),
        "no discography asked of a server that is no Engine"
    );

    // Navidrome: no request at all.
    let (rig2, vm2) = page(MockTransport::new(), common::account());
    assert!(missing_of(&vm2).is_empty());
    // The page asks nothing outside the source: no Engine, no request routes, no free photo source.
    assert!(
        rig2.transport.requests().is_empty(),
        "{:?}",
        rig2.transport.requests()
    );
}

fn page_with(
    source: MockSource,
    transport: MockTransport,
) -> (common::Rig, ArtistVm<MockTransport>) {
    let rig = common::Rig::new(transport);
    let dynamic: Arc<dyn MusicSource> = Arc::new(source);
    rig.core.adopt(jellyfin_account(), dynamic);
    let vm = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    (rig, vm)
}

fn loaded(
    vm: &ArtistVm<MockTransport>,
) -> (
    swiftly_music_vm::ArtistHead,
    Vec<swiftly_music_vm::rows::AlbumCard>,
) {
    let view = vm.view();
    let ArtistScreen::Loaded { head, albums, .. } = &view.screen else {
        panic!("expected Loaded");
    };
    (head.clone(), albums.clone())
}

#[test]
fn a_library_album_without_a_picture_takes_the_engines_cover_with_its_header() {
    let source = MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://engine.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        Album {
            artist_id: Some("ar1".into()),
            year: Some(2023),
            ..Album::new("a1", "Alpha Deluxe Brighter Days")
        },
        Album {
            artist_id: Some("ar1".into()),
            image: Some(ImageRef::new("own")),
            year: Some(2020),
            ..Album::new("a2", "Other")
        },
    ])
    .with_artists(vec![Artist::new("ar1", "Anna")]);
    let (_rig, vm) = page_with(source, engine_transport());
    let (_, albums) = loaded(&vm);
    let alpha = albums.iter().find(|a| a.id == "a1").expect("alpha");
    let images = alpha.images.as_ref().expect("the Engine's cover stands in");
    assert!(
        images.px300.as_deref().is_some_and(|u| u
            == "https://engine.example.org/swiftly/v1/music/cover/release-group/g-have?size=300"),
        "{images:?}"
    );
    assert_eq!(alpha.tint_key, images.px300);
    assert_eq!(alpha.image_auth.as_deref(), Some("Bearer tok-secret"));
    // An album with its own picture keeps it and asks for no header.
    let other = albums.iter().find(|a| a.id == "a2").expect("other");
    assert!(
        other.images.as_ref().is_some_and(|i| !i
            .px300
            .as_deref()
            .unwrap_or("")
            .contains("swiftly/v1"))
    );
    assert_eq!(other.image_auth, None);
}

#[test]
fn an_artist_without_a_picture_asks_no_outside_photo_source() {
    // Pictures come only from the signed-in service; free sources are the Engine's job.
    // Even a transport that would answer a photo search is never asked: no hero, the page falls back to the newest cover.
    let deezer =
        r#"{"data":[{"name":"Anna","picture_xl":"https://cdn.example/artist/aa/1000x1000.jpg"}]}"#;
    let (rig, vm) = page_with(
        source(),
        engine_transport().route("search/artist", 200, deezer),
    );
    let (head, _) = loaded(&vm);
    assert!(head.hero.is_none());
    assert!(head.stand_in.is_some(), "the newest cover stands in");
    assert!(head.stand_in_tint_key.is_some());
    assert!(
        rig.transport
            .requests()
            .iter()
            .all(|r| r.url.host_str() != Some("api.deezer.com"))
    );
}

#[test]
fn the_engines_artist_photo_and_biography_reach_the_head_with_their_credits() {
    // Engine rc.1.127: the artist page carries the picture and the biography the Engine filled from open sources,
    // each with its credit. The licences (CC BY, CC BY-SA) ask for the credit to be visible.
    let card = r#"{"artist":{"id":"ar1","name":"Anna","mbid":"m-anna","cover":{"itemId":"ar1","tag":"wm1"}},
        "overview":"<p>Anna sings.</p><p>Since 2001.</p>",
        "overviewSource":{"name":"Wikipedia","url":"https://de.wikipedia.org/wiki/Anna","license":"CC BY-SA 4.0"},
        "pictureCredit":{"author":"A. Photographer","license":"CC BY 2.0","sourceUrl":"https://commons.wikimedia.org/wiki/File:Anna.jpg"},
        "genres":[],"albums":[]}"#;
    let transport = MockTransport::new()
        .route("swiftly/v1/system", 200, ENGINE)
        .route("swiftly/v1/music/artists/ar1", 200, card)
        .route("swiftly/v1/music-requests/artists/m-anna", 200, DISCOGRAPHY);
    let (_rig, vm) = page_with(source(), transport);
    let (head, _) = loaded(&vm);
    // The picture: the Engine's image route, tagged, sized per tier, with the account's bearer header.
    let hero = head
        .hero
        .as_ref()
        .expect("the Engine's photo stands in the head");
    assert_eq!(
        hero.px1000.as_deref(),
        Some("https://engine.example.org/swiftly/v1/images/ar1/primary?tag=wm1&w=1000&h=1000")
    );
    assert_eq!(
        head.photo.as_ref().and_then(|p| p.px300.clone()),
        hero.px300
    );
    assert_eq!(head.tint_key, hero.px300);
    assert_eq!(head.stand_in, None);
    assert_eq!(head.image_auth.as_deref(), Some("Bearer tok-secret"));
    // The biography as plain text; the credit names both sources, one per line.
    assert_eq!(head.about.as_deref(), Some("Anna sings.\nSince 2001."));
    assert_eq!(
        head.credit.as_deref(),
        Some("Foto: A. Photographer \u{b7} CC BY 2.0\nText: Wikipedia \u{b7} CC BY-SA 4.0")
    );
    assert_eq!(
        head.credit_url.as_deref(),
        Some("https://commons.wikimedia.org/wiki/File:Anna.jpg")
    );
}

#[test]
fn an_artist_page_without_photo_or_biography_keeps_the_head_as_before() {
    let (_rig, vm) = page_with(source(), engine_transport());
    let (head, _) = loaded(&vm);
    assert!(head.hero.is_none() && head.photo.is_none());
    assert_eq!(head.about, None);
    assert_eq!(head.credit, None);
    assert_eq!(head.credit_url, None);
    assert_eq!(head.image_auth, None);
}
