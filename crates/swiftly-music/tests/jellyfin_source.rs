//! `JellyfinMusic` through the `MusicSource` trait against canned answers (`MockTransport`). The cases and values are those
//! of the old app's Jellyfin tests (`QuellenTests`, `FavoritTests`, `AushandelnTests`), plus one test per rule of the port.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;
use std::future::Future;

use serde_json::Value;
use swiftly_jellyfin::{ClientConfig, JellyfinClient, LoginCode, ServerKind, Session};
use swiftly_model::parse_timestamp;
use swiftly_music::jellyfin_source::{JellyfinMusic, client_config};
use swiftly_music::source::{
    AlbumSort, ArtistSort, FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError,
    MusicSource, PlayKind, PlayReport, PlaybackState, TrackSort,
};
use swiftly_music::{Album, ArtistRef, ImageRef, Playlist, SourceKind, Track};
use swiftly_net::{ErrorKind, HttpRequest, MockTransport, TransportReason};
use swiftly_queue::loudness::Loudness;
use swiftly_queue::queue::Repeat;

const ALBUM: &str = include_str!("fixtures/jellyfin/album.json");
const ALBUM_SONGS: &str = include_str!("fixtures/jellyfin/album_lieder.json");
const ALBUMS_BY_ID: &str = include_str!("fixtures/jellyfin/alben_ids.json");
const ALBUMS_BY_ID_COUNTED: &str = include_str!("fixtures/jellyfin/alben_ids_liedzahl.json");
const PLAYED_SONGS: &str = include_str!("fixtures/jellyfin/zuletzt_lieder.json");
const AUDIOBOOKS: &str = include_str!("fixtures/jellyfin/hoerbuecher.json");
const AUDIOBOOK_SAND: &str = include_str!("fixtures/jellyfin/hoerbuch_sand.json");
const LIKED: &str = include_str!("fixtures/jellyfin/lieblinge.json");
const LYRICS: &str = include_str!("fixtures/jellyfin/lyrics.json");
const LYRICS_UNSYNCED: &str = include_str!("fixtures/jellyfin/lyrics_ungetaktet.json");
const LYRICS_ZERO_TIMES: &str = include_str!("fixtures/jellyfin/lyrics_nullzeiten.json");
const PLAYBACK_INFO: &str = include_str!("fixtures/jellyfin/playbackinfo.json");
const PLAYLIST_ITEMS: &str = include_str!("fixtures/jellyfin/playlist_items.json");
const PLAYLIST_HEAD: &str = include_str!("fixtures/jellyfin/playlist_kopf.json");
const PLAYLIST_NEW: &str = include_str!("fixtures/jellyfin/playlist_neu.json");
const USER_VIEWS: &str = include_str!("fixtures/jellyfin/userviews.json");
const HEART: &str = include_str!("fixtures/jellyfin/favorit.json");

const SERVER: &str = "https://musik.example.de";

fn run<F: Future>(f: F) -> F::Output {
    futures_executor::block_on(f)
}

fn config() -> ClientConfig {
    ClientConfig::new("g", "iPhone", "1.0.0").program("Swiftly Music")
}

fn client(mock: MockTransport) -> JellyfinClient<MockTransport> {
    let client = JellyfinClient::new(mock, SERVER, config()).unwrap();
    client.set_session(Some(Session {
        access_token: "tok".into(),
        user_id: "u1".into(),
        user_name: "Paula".into(),
        server_url: SERVER.into(),
        kind: ServerKind::Jellyfin,
    }));
    client
}

fn source(mock: MockTransport) -> JellyfinMusic<MockTransport> {
    JellyfinMusic::from_client(client(mock)).unwrap()
}

fn requests(src: &JellyfinMusic<MockTransport>) -> Vec<HttpRequest> {
    src.client().transport().requests()
}

fn query(request: &HttpRequest) -> HashMap<String, String> {
    request
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn url_query(address: &str) -> HashMap<String, String> {
    let url = swiftly_net::Url::parse(address).unwrap();
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// `POST /Sessions/Playing`-style lines.
fn calls(src: &JellyfinMusic<MockTransport>) -> Vec<String> {
    requests(src)
        .iter()
        .map(|r| {
            format!(
                "{} {}",
                format!("{:?}", r.method).to_uppercase(),
                r.url.path()
            )
        })
        .collect()
}

fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
}

fn secs(text: &str) -> i64 {
    (parse_timestamp(text).unwrap() * 1000.0).round() as i64
}

fn state(id: &str) -> PlaybackState {
    let track = Track {
        source_id: Some(id.into()),
        ..Track::new(id, "")
    };
    let mut s = PlaybackState::new(track, 42.0, false, PlayKind::Direct);
    s.session = Some("s1".into());
    s
}

// ---------------------------------------------------------------- who the client is

#[test]
fn the_client_is_swiftly_music_with_an_own_ascii_identity() {
    let config = client_config("abc", "Pauls \u{2019}Kiste\u{2019}", "1.2.3");
    let mock = MockTransport::new().route(
        "Users/AuthenticateByName",
        200,
        r#"{"AccessToken":"tok","User":{"Id":"u1","Name":"Paula"}}"#,
    );
    let src = run(JellyfinMusic::sign_in(mock, SERVER, "paula", "pw", config)).unwrap();
    let header = src.client().authorization_header();
    assert!(header.contains(r#"Client="Swiftly Music""#), "{header}");
    assert!(
        header.contains(r#"DeviceId="swiftly-music-abc""#),
        "{header}"
    );
    assert!(header.contains(r#"Device="Pauls 'Kiste'""#), "{header}");
    assert_eq!(src.kind(), SourceKind::Jellyfin);
    assert_eq!(src.user_name(), "Paula");
    assert_eq!(src.account().server, SERVER);
    assert_eq!(src.account().user_id, "u1");
    // The first request carried the name and password, nothing else is needed to sign in.
    let first = requests(&src).remove(0);
    assert_eq!(first.url.path(), "/Users/AuthenticateByName");
    assert_eq!(body(&first)["Username"], "paula");
}

#[test]
fn sign_in_with_quick_connect_adopts_the_session() {
    let mock = MockTransport::new().route(
        "Users/AuthenticateWithQuickConnect",
        200,
        r#"{"AccessToken":"qtok","User":{"Id":"u2","Name":"Quick"}}"#,
    );
    let code = LoginCode {
        code: "123456".into(),
        confidential: "secret".into(),
    };
    let src = run(JellyfinMusic::sign_in_quick_connect(
        mock,
        SERVER,
        &code,
        config(),
    ))
    .unwrap();
    assert_eq!(src.user_name(), "Quick");
    assert_eq!(src.session().unwrap().access_token, "qtok");
    assert_eq!(body(&requests(&src)[0])["Secret"], "secret");
}

#[test]
fn approving_a_device_tells_a_wrong_code_from_quick_connect_switched_off() {
    // What the server says of the sign-in itself, for the 401 that names no reason.
    let answer_with = |status: u16, body: &str, sign_in: u16| {
        let mock = MockTransport::new()
            .route("QuickConnect/Authorize", status, body)
            .route("Users/u1", sign_in, "{}");
        run(JellyfinMusic::from_client(client(mock))
            .unwrap()
            .approve_device("123456"))
    };
    let answer = |status: u16, body: &str| answer_with(status, body, 200);
    assert_eq!(answer(200, "true"), Ok(()));
    let gone = Err(MusicError::Net(ErrorKind::QuickConnectExpired));
    assert_eq!(answer(404, "Error processing request."), gone);
    assert_eq!(answer(200, "false"), gone);
    assert_eq!(
        answer(401, "\"Quick connect is disabled\""),
        Err(MusicError::Net(ErrorKind::Transport(
            TransportReason::QuickConnectDisabled
        )))
    );
    // An older Swiftly Engine says 401 to a wrong code: the sign-in still holds, so it is the code.
    assert_eq!(answer(401, ""), gone);
    // Refused itself, or no telling: no word about the code.
    for sign_in in [401, 500] {
        assert!(matches!(
            answer_with(401, "", sign_in),
            Err(MusicError::Net(ErrorKind::Http { status: 401, .. }))
        ));
    }
}

#[test]
fn a_client_without_a_session_is_no_source() {
    let bare = JellyfinClient::new(MockTransport::new(), SERVER, config()).unwrap();
    assert!(matches!(
        JellyfinMusic::from_client(bare),
        Err(MusicError::NotSignedIn)
    ));
}

// AnmeldestandTests: only an explicit refusal drops the login
#[test]
fn the_login_is_dropped_only_on_401_or_403() {
    for (status, expected) in [
        (200, LoginStatus::Valid),
        (401, LoginStatus::Invalid),
        (403, LoginStatus::Invalid),
        (404, LoginStatus::Unknown),
        (500, LoginStatus::Unknown),
    ] {
        let src = source(MockTransport::new().route("Users/u1", status, "{}"));
        assert_eq!(run(src.check_login()), expected, "status {status}");
    }
    let offline =
        source(MockTransport::new().route_error("Users/u1", ErrorKind::Network { code: -1009 }));
    assert_eq!(run(offline.check_login()), LoginStatus::Unknown);
}

#[test]
fn the_probe_asks_the_user_and_names_the_server() {
    let src = source(
        MockTransport::new()
            .route("Users/Me", 200, r#"{"Id":"u1"}"#)
            .route(
                "System/Info",
                200,
                r#"{"Version":"10.10.3","ServerName":"Home"}"#,
            ),
    );
    assert_eq!(run(src.probe()).unwrap(), "Jellyfin 10.10.3");
    assert_eq!(calls(&src), ["GET /Users/Me", "GET /System/Info"]);
    // A user who may not read System/Info still gets the public one.
    let src = source(
        MockTransport::new()
            .route("Users/Me", 200, "{}")
            .route("System/Info/Public", 200, r#"{"Version":"10.9.0"}"#)
            .route("System/Info", 403, "{}"),
    );
    assert_eq!(run(src.probe()).unwrap(), "Jellyfin 10.9.0");
    // A refused token stops at Users/Me.
    let src = source(MockTransport::new().route("Users/Me", 401, "{}"));
    let err = run(src.probe()).unwrap_err();
    assert_eq!(LoginStatus::from_error(&err), LoginStatus::Invalid);
    assert_eq!(calls(&src), ["GET /Users/Me"]);
}

#[test]
fn sign_out_clears_the_session_at_the_server() {
    let src = source(MockTransport::new());
    run(src.sign_out());
    assert_eq!(calls(&src), ["POST /Sessions/Logout"]);
    assert!(src.session().is_none());
}

// ---------------------------------------------------------------- pages and lists

// "Zum Album" / "Zum Künstler": a Jellyfin track keeps its album id and its first artist's id
#[test]
fn a_jellyfin_track_keeps_its_album_and_artist_ids() {
    let src = source(MockTransport::new().route("Items/al1", 200, ALBUM).route(
        "Items",
        200,
        ALBUM_SONGS,
    ));
    let detail = run(src.album("al1")).unwrap();
    let ids = |t: &Track| (t.album_id.clone(), t.artist_id.clone());
    assert_eq!(
        ids(&detail.tracks[0]),
        (Some("al1".into()), Some("ar1".into()))
    );
    assert_eq!(
        ids(&detail.tracks[1]),
        (Some("al1".into()), Some("ar1".into()))
    );
    // No artist named by the server: the album is known, the artist is not.
    assert_eq!(ids(&detail.tracks[2]), (Some("al1".into()), None));
}

// Every artist of a song can be tapped, not only the first; a song without any names none.
#[test]
fn a_jellyfin_song_and_album_name_every_artist_with_its_id() {
    let src = source(MockTransport::new().route("Items/al1", 200, ALBUM).route(
        "Items",
        200,
        ALBUM_SONGS,
    ));
    let detail = run(src.album("al1")).unwrap();
    let lina = ArtistRef::new("ar1", "Lina Brenner");
    assert_eq!(detail.album.artist_links(), std::slice::from_ref(&lina));
    assert_eq!(detail.tracks[0].artist_links(), std::slice::from_ref(&lina));
    assert_eq!(
        detail.tracks[1].artist_links(),
        [lina, ArtistRef::new("ar9", "Gast")]
    );
    assert!(detail.tracks[2].artist_links().is_empty());
}

// QuellenTests.album: format, cover, heart, broken entries fall out one by one
#[test]
fn an_album_with_tracks_reads_each_field_and_drops_broken_entries() {
    let src = source(MockTransport::new().route("Items/al1", 200, ALBUM).route(
        "Items",
        200,
        ALBUM_SONGS,
    ));
    let detail = run(src.album("al1")).unwrap();
    let album = &detail.album;
    assert_eq!(album.title, "Nachtfahrt");
    assert_eq!(album.artist.as_deref(), Some("Lina Brenner"));
    assert_eq!(album.artist_id.as_deref(), Some("ar1"));
    assert_eq!(album.year, Some(2024));
    assert_eq!(album.genres, ["Synth-Pop"]);
    assert_eq!(album.track_count, Some(10));
    assert_eq!(album.duration_secs, Some(2460.0));
    assert!(album.favourite);
    assert_eq!(
        album.image,
        Some(ImageRef {
            id: "al1".into(),
            tag: Some("tagAl1".into()),
            backdrop: false
        })
    );

    // The fourth entry has no id, the third a broken run time.
    let ids: Vec<&str> = detail.tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["l1", "l2", "l3"]);
    let first = &detail.tracks[0];
    let format = first.format.as_ref().unwrap();
    assert_eq!(format.codec.as_deref(), Some("flac"));
    assert_eq!(format.container.as_deref(), Some("flac"));
    assert_eq!(format.bitrate_kbps, Some(2400));
    assert_eq!(format.bit_depth, Some(24));
    assert_eq!(format.sample_rate_hz, Some(96000));
    assert_eq!(format.channels, Some(2));
    assert_eq!(first.image.as_ref().map(|i| i.id.as_str()), Some("al1"));
    assert_eq!(first.duration_secs, Some(192.0));
    assert_eq!(first.play_count, Some(3));
    assert_eq!(first.source_id.as_deref(), Some("l1"));
    assert_eq!(first.size_bytes, Some(58_000_000));
    // The MP4 list becomes the extension, not "mov".
    assert_eq!(
        detail.tracks[1]
            .format
            .as_ref()
            .unwrap()
            .container
            .as_deref(),
        Some("m4a")
    );
    assert_eq!(
        detail.tracks[1].artist.as_deref(),
        Some("Lina Brenner, Gast")
    );
    assert_eq!(detail.tracks[1].has_lyrics, Some(true));
    assert_eq!(detail.tracks[2].duration_secs, None);
    // An Ogg file plays as it is: the engine decodes Vorbis and Opus itself.
    let route = src.play_route(&detail.tracks[2], "s", None).unwrap();
    assert_eq!(route.kind, PlayKind::Direct);

    // Every request carries the user and the token.
    for request in requests(&src) {
        assert_eq!(
            query(&request).get("userId").map(String::as_str),
            Some("u1")
        );
        assert!(
            request
                .headers
                .iter()
                .any(|(n, v)| n == "Authorization" && v.contains(r#"Token="tok""#))
        );
    }
}

#[test]
fn a_measured_lufs_gives_the_gain_when_the_server_sends_none_and_the_gain_wins_when_both_come() {
    let songs = r#"{"Items":[{"Id":"l1","Name":"x","Type":"Audio","LUFS":-10.5},{"Id":"l2","Name":"y","Type":"Audio","LUFS":-10.5,"NormalizationGain":-2.0},{"Id":"l3","Name":"z","Type":"Audio"}],"TotalRecordCount":3}"#;
    let head = r#"{"Id":"al1","Name":"A","Type":"MusicAlbum"}"#;
    let src = source(
        MockTransport::new()
            .route("Items/al1", 200, head)
            .route("Items", 200, songs),
    );
    let detail = run(src.album("al1")).unwrap();
    assert_eq!(detail.tracks[0].gains.unwrap().track, Some(-7.5));
    assert_eq!(detail.tracks[1].gains.unwrap().track, Some(-2.0));
    assert_eq!(detail.tracks[2].gains, None);
}

#[test]
fn the_album_level_sits_at_the_album_and_holds_for_every_track() {
    let head = r#"{"Id":"al1","Name":"A","Type":"MusicAlbum","NormalizationGain":-7.5}"#;
    let songs = r#"{"Items":[{"Id":"l1","Name":"x","Type":"Audio","NormalizationGain":-3.0},{"Id":"l2","Name":"y","Type":"Audio"}],"TotalRecordCount":2}"#;
    let src = source(
        MockTransport::new()
            .route("Items/al1", 200, head)
            .route("Items", 200, songs),
    );
    let detail = run(src.album("al1")).unwrap();
    let first: Loudness = detail.tracks[0].gains.unwrap();
    assert_eq!((first.track, first.album), (Some(-3.0), Some(-7.5)));
    let second: Loudness = detail.tracks[1].gains.unwrap();
    assert_eq!((second.track, second.album), (None, Some(-7.5)));
    // Without the count of the head, the tracks give it.
    assert_eq!(detail.album.track_count, Some(2));
}

#[test]
fn a_missing_item_is_not_found() {
    let src = source(MockTransport::new().route("Items/nope", 404, "{}"));
    assert_eq!(run(src.album("nope")).unwrap_err(), MusicError::NotFound);
}

#[test]
fn albums_are_asked_by_sort_with_the_jellyfin_names_and_paged() {
    let page = r#"{"Items":[{"Id":"a","Name":"A","Type":"MusicAlbum","ChildCount":9},{"Id":"b","Name":"B","Type":"MusicAlbum"}],"TotalRecordCount":5}"#;
    for (sort, by, order) in [
        (
            AlbumSort::New,
            "DateCreated,SortName",
            Some("Descending,Ascending"),
        ),
        (AlbumSort::Name, "SortName", Some("Ascending")),
        (AlbumSort::Artist, "AlbumArtist,SortName", Some("Ascending")),
        (
            AlbumSort::Year,
            "ProductionYear,SortName",
            Some("Descending,Ascending"),
        ),
        (AlbumSort::Random, "Random", None),
    ] {
        let src = source(MockTransport::new().route("Items", 200, page));
        let mut q = ListQuery::new(sort);
        q.count = 2;
        q.offset = 2;
        q.filter.only_favourites = true;
        q.filter.only_unheard = true;
        let found = run(src.albums(q)).unwrap();
        assert_eq!(found.items.len(), 2);
        assert_eq!(found.total, Some(5));
        assert_eq!(found.next_offset, Some(4));
        let asked = query(&requests(&src)[0]);
        assert_eq!(asked["IncludeItemTypes"], "MusicAlbum");
        assert_eq!(asked["Recursive"], "true");
        assert_eq!(asked["SortBy"], by);
        assert_eq!(asked.get("SortOrder").map(String::as_str), order);
        assert_eq!(asked["Filters"], "IsFavorite,IsUnplayed");
        assert_eq!(
            (asked["StartIndex"].as_str(), asked["Limit"].as_str()),
            ("2", "2")
        );
        assert_eq!(asked["EnableUserData"], "true");
    }
}

#[test]
fn tracks_by_play_state_ask_only_for_played_ones() {
    let src = source(MockTransport::new().route("Items", 200, ALBUM_SONGS));
    let found = run(src.tracks(ListQuery::new(TrackSort::MostPlayed))).unwrap();
    assert_eq!(found.items.len(), 3);
    let asked = query(&requests(&src)[0]);
    assert_eq!(asked["IncludeItemTypes"], "Audio");
    assert_eq!(
        (asked["SortBy"].as_str(), asked["Filters"].as_str()),
        ("PlayCount", "IsPlayed")
    );
    assert!(asked["Fields"].contains("MediaSources"));
}

#[test]
fn artists_are_the_album_artists_of_the_chosen_library() {
    let answer = r#"{"Items":[{"Id":"ar1","Name":"Lina Brenner","ImageTags":{"Primary":"p"},"BackdropImageTags":["b"],"ChildCount":3,"UserData":{"IsFavorite":true}}],"TotalRecordCount":1}"#;
    let src = source(MockTransport::new().route("Artists/AlbumArtists", 200, answer));
    src.select_library(Some("m1".into()));
    let mut q = ListQuery::new(ArtistSort::Name);
    q.filter.only_favourites = true;
    let page = run(src.artists(q)).unwrap();
    let artist = &page.items[0];
    assert_eq!(
        (artist.id.as_str(), artist.name.as_str()),
        ("ar1", "Lina Brenner")
    );
    assert_eq!(artist.album_count, Some(3));
    assert!(artist.favourite);
    assert_eq!(
        artist.image.as_ref().and_then(|i| i.tag.as_deref()),
        Some("p")
    );
    let hero = artist.hero_image.as_ref().unwrap();
    assert!(hero.backdrop);
    assert_eq!(hero.tag.as_deref(), Some("b"));
    let asked = query(&requests(&src)[0]);
    assert_eq!(asked["parentId"], "m1");
    assert_eq!(asked["isFavorite"], "true");
    assert_eq!(page.next_offset, None);
}

#[test]
fn the_artist_page_falls_back_to_featured_albums_and_ranks_genres() {
    let head = r#"{"Id":"ar1","Name":"Gast","Type":"MusicArtist"}"#;
    let albums = r#"{"Items":[
        {"Id":"a","Name":"A","Type":"MusicAlbum","Genres":["Rock","Pop"],"ProductionYear":2020},
        {"Id":"b","Name":"B","Type":"MusicAlbum","Genres":["Pop"],"ProductionYear":2019}],"TotalRecordCount":2}"#;
    let nothing = r#"{"Items":[],"TotalRecordCount":0}"#;
    let count = r#"{"Items":[],"TotalRecordCount":17}"#;
    let src = source(
        MockTransport::new()
            .route("Items/ar1", 200, head)
            .route("Items", 200, nothing) // as album artist: none
            .route("Items", 200, albums) // as a guest: two
            .route("Items", 200, count),
    );
    let detail = run(src.artist("ar1")).unwrap();
    assert_eq!(detail.albums.len(), 2);
    assert_eq!(detail.artist.album_count, Some(2));
    assert_eq!(detail.track_count, Some(17));
    assert_eq!(detail.genres, ["Pop", "Rock"]);
    let asked: Vec<HashMap<String, String>> = requests(&src).iter().map(query).collect();
    assert_eq!(asked[1]["AlbumArtistIds"], "ar1");
    assert_eq!(asked[2]["ArtistIds"], "ar1");
}

#[test]
fn an_artists_tracks_are_one_request_with_the_newest_albums_first() {
    let answer = r#"{"Items":[
        {"Id":"t1","Name":"old","Type":"Audio","ProductionYear":2001},
        {"Id":"t2","Name":"new a","Type":"Audio","ProductionYear":2020},
        {"Id":"t3","Name":"new b","Type":"Audio","ProductionYear":2020}],"TotalRecordCount":3}"#;
    let src = source(MockTransport::new().route("Items", 200, answer));
    let artist = swiftly_music::Artist::new("ar1", "X");
    let tracks = run(src.all_tracks(&artist)).unwrap();
    assert_eq!(
        tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["t2", "t3", "t1"]
    );
    let asked = query(&requests(&src)[0]);
    assert_eq!(
        asked["SortBy"],
        "Album,ParentIndexNumber,IndexNumber,SortName"
    );
    assert_eq!(asked["ArtistIds"], "ar1");
}

#[test]
fn an_artist_with_more_tracks_than_one_answer_holds_is_read_to_the_end() {
    let page = |id: &str| {
        format!(
            r#"{{"Items":[{{"Id":"{id}","Name":"x","Type":"Audio"}},{{"Name":"broken"}}],"TotalRecordCount":3001}}"#
        )
    };
    let src = source(
        MockTransport::new()
            .route("Items", 200, &page("t1"))
            .route("Items", 200, &page("t2"))
            .route("Items", 200, &page("t3")),
    );
    let tracks = run(src.all_tracks(&swiftly_music::Artist::new("ar1", "X"))).unwrap();
    assert_eq!(tracks.len(), 3);
    let starts: Vec<String> = requests(&src)
        .iter()
        .map(|r| query(r)["StartIndex"].clone())
        .collect();
    assert_eq!(starts, ["0", "1500", "3000"]);
}

/// A server that answers every start with its first page is asked twice, not for ever.
#[test]
fn a_server_that_ignores_the_start_is_not_asked_for_ever() {
    let answer = r#"{"Items":[{"Id":"t1","Name":"x","Type":"Audio"}],"TotalRecordCount":9000}"#;
    let src = source(MockTransport::new().route("Items", 200, answer));
    let tracks = run(src.all_tracks(&swiftly_music::Artist::new("ar1", "X"))).unwrap();
    assert_eq!(tracks.len(), 1);
    assert_eq!(requests(&src).len(), 2);
}

#[test]
fn the_most_heard_tracks_of_an_artist_leave_out_what_was_never_played() {
    let answer = r#"{"Items":[
        {"Id":"t1","Name":"a","Type":"Audio","UserData":{"PlayCount":9}},
        {"Id":"t2","Name":"b","Type":"Audio","UserData":{"PlayCount":0}}],"TotalRecordCount":2}"#;
    let src = source(MockTransport::new().route("Items", 200, answer));
    let tracks = run(src.top_tracks(&swiftly_music::Artist::new("ar1", "X"), 5)).unwrap();
    assert_eq!(tracks.len(), 1);
    let asked = query(&requests(&src)[0]);
    assert_eq!(
        (
            asked["Filters"].as_str(),
            asked["SortBy"].as_str(),
            asked["Limit"].as_str()
        ),
        ("IsPlayed", "PlayCount", "5")
    );
}

#[test]
fn genres_come_with_their_counts() {
    let answer = r#"{"Items":[{"Id":"g1","Name":"Synth-Pop","AlbumCount":4,"SongCount":40,"ImageTags":{"Primary":"t"}}],"TotalRecordCount":1}"#;
    let src = source(MockTransport::new().route("MusicGenres", 200, answer));
    let genres = run(src.genres()).unwrap();
    assert_eq!(genres[0].name, "Synth-Pop");
    assert_eq!(
        (genres[0].album_count, genres[0].track_count),
        (Some(4), Some(40))
    );
    assert_eq!(genres[0].image.as_ref().map(|i| i.id.as_str()), Some("g1"));
}

// QuellenTests: recently played albums come from the songs, in the order they were heard
#[test]
fn recently_played_albums_come_from_the_songs_in_their_order() {
    let src = source(
        MockTransport::new()
            .route("Items", 200, PLAYED_SONGS)
            .route("Items", 200, ALBUMS_BY_ID),
    );
    let page = run(src.albums(ListQuery {
        count: 8,
        ..ListQuery::new(AlbumSort::RecentlyPlayed)
    }))
    .unwrap();
    let ids: Vec<&str> = page.items.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["alB", "alA", "alC"]);
    assert_eq!(
        page.items[0].last_played,
        Some(secs("2026-09-23T10:00:00Z"))
    );
    let songs = query(&requests(&src)[0]);
    assert_eq!(songs["IncludeItemTypes"], "Audio");
    assert_eq!(songs["SortBy"], "DatePlayed");
    assert_eq!(songs["Filters"], "IsPlayed");
    assert_eq!(songs["Limit"], "800");
    assert_eq!(query(&requests(&src)[1])["Ids"], "alB,alA,alC");
}

// QuellenTests: at least half of the songs played, counted at the same songs, no further request
#[test]
fn recently_played_keeps_only_albums_with_at_least_half_played() {
    let src = source(
        MockTransport::new()
            .route("Items", 200, PLAYED_SONGS)
            .route("Items", 200, ALBUMS_BY_ID_COUNTED),
    );
    // alB: 2 of 4, alA: 1 of 4, alC: 1 of 1.
    let albums = run(src.recently_played(8)).unwrap();
    let ids: Vec<&str> = albums.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["alB", "alC"]);
    assert_eq!(requests(&src).len(), 2);
}

// The start grid: one heard song brings its album (listening inside a playlist), the half rule is off
#[test]
fn recently_heard_albums_keep_albums_with_a_single_heard_song() {
    let src = source(
        MockTransport::new()
            .route("Items", 200, PLAYED_SONGS)
            .route("Items", 200, ALBUMS_BY_ID_COUNTED),
    );
    // alB: 2 of 4, alA: 1 of 4, alC: 1 of 1: all three, newest first.
    let albums = run(src.recently_heard_albums(8)).unwrap();
    let ids: Vec<&str> = albums.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["alB", "alA", "alC"]);
    assert_eq!(requests(&src).len(), 2);
}

#[test]
fn the_most_played_albums_sort_the_songs_by_count() {
    let src = source(
        MockTransport::new()
            .route("Items", 200, PLAYED_SONGS)
            .route("Items", 200, ALBUMS_BY_ID),
    );
    run(src.frequent_albums(3)).unwrap();
    assert_eq!(query(&requests(&src)[0])["SortBy"], "PlayCount");
}

#[test]
fn recently_added_albums_are_the_newest() {
    let src = source(MockTransport::new().route("Items", 200, ALBUMS_BY_ID));
    let albums = run(src.recently_added(3)).unwrap();
    assert_eq!(albums.len(), 3);
    let asked = query(&requests(&src)[0]);
    assert_eq!(
        (asked["SortBy"].as_str(), asked["SortOrder"].as_str()),
        ("DateCreated,SortName", "Descending,Ascending")
    );
    assert_eq!(asked["Limit"], "3");
}

// QuellenTests.hoerbuecher
#[test]
fn a_folder_with_parts_is_one_book_and_a_folder_of_single_files_are_many() {
    let src = source(MockTransport::new().route("Items", 200, AUDIOBOOKS));
    let books = run(src.audiobooks()).unwrap();
    let titles: Vec<&str> = books.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Der Sandmann", "Effi Briest", "Der Schimmelreiter"]
    );
    assert_eq!(books[0].id, "ordner:ordnerSand");
    assert_eq!(books[0].part_count, Some(2));
    assert_eq!(books[0].duration_secs, Some(1200.0));
    assert_eq!(books[0].author.as_deref(), Some("E. T. A. Hoffmann"));
    assert_eq!(books[1].id, "teil:h3");
    assert_eq!(
        books[2].image,
        Some(ImageRef {
            id: "h4".into(),
            tag: Some("t4".into()),
            backdrop: false
        })
    );
    // Without an own picture: the folder's.
    assert_eq!(books[1].image, Some(ImageRef::new("ordnerViele")));
    assert_eq!(query(&requests(&src)[0])["IncludeItemTypes"], "AudioBook");

    let src = source(MockTransport::new().route("Items", 200, AUDIOBOOK_SAND));
    let detail = run(src.audiobook("ordner:ordnerSand")).unwrap();
    assert_eq!(detail.audiobook.id, "ordner:ordnerSand");
    let ids: Vec<&str> = detail.parts.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["h1", "h2"]);
    // The remembered place comes along.
    assert_eq!(detail.parts[0].resume_secs, Some(120.0));
    assert!(detail.parts[0].is_audiobook_part);
    // Progress and the part "Weiterhören" resumes in come from the parts' saved places.
    assert_eq!(detail.audiobook.resume_part, Some(0));
    assert!(!detail.audiobook.finished);
    assert!(detail.audiobook.progress_secs.is_some_and(|p| p >= 120.0));
    assert_eq!(query(&requests(&src)[0])["ParentId"], "ordnerSand");
}

#[test]
fn whether_there_are_audiobooks_asks_for_one() {
    for (answer, expected) in [
        (r#"{"Items":[],"TotalRecordCount":0}"#, false),
        (
            r#"{"Items":[{"Id":"h","Name":"x","Type":"AudioBook"}],"TotalRecordCount":3}"#,
            true,
        ),
    ] {
        let src = source(MockTransport::new().route("Items", 200, answer));
        assert_eq!(run(src.has_audiobooks()), expected);
        assert_eq!(query(&requests(&src)[0])["Limit"], "1");
    }
    let broken = source(MockTransport::new().route("Items", 500, "{}"));
    assert!(!run(broken.has_audiobooks()));
}

// ---------------------------------------------------------------- libraries

#[test]
fn the_libraries_are_the_music_views() {
    let src = source(MockTransport::new().route("UserViews", 200, USER_VIEWS));
    let libraries = run(src.libraries()).unwrap();
    let ids: Vec<&str> = libraries.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2"]);
    assert_eq!(libraries[1].name, "Klassik");
    assert_eq!(src.selected_library(), None);
}

#[test]
fn one_library_narrows_lists_and_search_but_not_single_pages() {
    let list = r#"{"Items":[],"TotalRecordCount":0}"#;
    let src = source(
        MockTransport::new()
            .route("Items/al1", 200, ALBUM)
            .route("Artists", 200, list)
            .route("Items", 200, list),
    );
    src.select_library(Some("m1".into()));
    assert_eq!(src.selected_library().as_deref(), Some("m1"));
    run(src.albums(ListQuery::new(AlbumSort::Name))).unwrap();
    run(src.tracks(ListQuery::new(TrackSort::Name))).unwrap();
    run(src.playlists()).unwrap();
    run(src.search("nacht")).unwrap();
    run(src.album("al1")).unwrap();
    let asked: Vec<(String, HashMap<String, String>)> = requests(&src)
        .iter()
        .map(|r| (r.url.path().to_owned(), query(r)))
        .collect();
    let find = |kind: &str| {
        asked
            .iter()
            .find(|(_, q)| {
                q.get("IncludeItemTypes").map(String::as_str) == Some(kind)
                    && q.get("searchTerm").is_none()
            })
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(find("MusicAlbum")["ParentId"], "m1");
    assert_eq!(find("Audio")["ParentId"], "m1");
    assert!(!find("Playlist").contains_key("ParentId"));
    // Search: songs and albums are narrowed, playlists are not, the artists get `parentId`.
    let searched = |kind: &str| {
        asked
            .iter()
            .find(|(_, q)| {
                q.get("IncludeItemTypes").map(String::as_str) == Some(kind)
                    && q.get("searchTerm").is_some()
            })
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(searched("Audio")["ParentId"], "m1");
    assert_eq!(searched("MusicAlbum")["ParentId"], "m1");
    assert!(!searched("Playlist").contains_key("ParentId"));
    let artists = asked.iter().find(|(path, _)| path == "/Artists").unwrap();
    assert_eq!(artists.1["parentId"], "m1");
    assert_eq!(artists.1["searchTerm"], "nacht");
    // The album page asks by its own folder, not by the library.
    let tracks_of_album = asked
        .iter()
        .rev()
        .find(|(_, q)| q.get("ParentId").map(String::as_str) == Some("al1"));
    assert!(tracks_of_album.is_some());
    src.select_library(None);
    assert_eq!(src.selected_library(), None);
}

#[test]
fn search_asks_four_things_with_their_limits() {
    let songs = r#"{"Items":[{"Id":"t","Name":"Nachtfahrt","Type":"Audio"}],"TotalRecordCount":1}"#;
    let src = source(MockTransport::new().route("Items", 200, songs).route(
        "Artists",
        200,
        r#"{"Items":[{"Id":"ar1","Name":"Nacht"}],"TotalRecordCount":1}"#,
    ));
    let found = run(src.search("nacht")).unwrap();
    assert!(!found.is_empty());
    assert_eq!(found.artists[0].name, "Nacht");
    let limits: Vec<(String, String)> = requests(&src)
        .iter()
        .map(|r| {
            let q = query(r);
            (
                q.get("IncludeItemTypes")
                    .cloned()
                    .unwrap_or_else(|| "Artists".into()),
                q["Limit"].clone(),
            )
        })
        .collect();
    assert_eq!(
        limits,
        [
            ("Audio".to_owned(), "25".to_owned()),
            ("MusicAlbum".to_owned(), "12".to_owned()),
            ("Playlist".to_owned(), "8".to_owned()),
            ("Artists".to_owned(), "6".to_owned()),
        ]
    );
}

// ---------------------------------------------------------------- mixes

#[test]
fn an_instant_mix_asks_the_item_and_a_genre_mix_is_a_random_pick() {
    let mix = r#"{"Items":[{"Id":"t1","Name":"a","Type":"Audio"},{"Id":"t2","Name":"b","Type":"Audio"}],"TotalRecordCount":2}"#;
    let src = source(
        MockTransport::new()
            .route("Items/al1/InstantMix", 200, mix)
            .route("Items", 200, mix),
    );
    let album = Album::new("al1", "A");
    let tracks = run(src.instant_mix(&MixTarget::Album(album), 20)).unwrap();
    assert_eq!(tracks.len(), 2);
    let asked = query(&requests(&src)[0]);
    assert_eq!(requests(&src)[0].url.path(), "/Items/al1/InstantMix");
    assert_eq!(
        (asked["Limit"].as_str(), asked["userId"].as_str()),
        ("20", "u1")
    );

    run(src.instant_mix(&MixTarget::Genre("Synth-Pop".into()), 20)).unwrap();
    let genre = query(&requests(&src)[1]);
    assert_eq!(genre["Genres"], "Synth-Pop");
    assert_eq!(genre["SortBy"], "Random");
    assert_eq!(genre["Limit"], "20");
    assert_eq!(genre["IncludeItemTypes"], "Audio");
}

#[test]
fn a_song_mix_is_the_instant_mix_of_the_song_with_the_song_first() {
    let mix = r#"{"Items":[{"Id":"t2","Name":"b","Type":"Audio"},{"Id":"t1","Name":"a","Type":"Audio"},{"Id":"t3","Name":"c","Type":"Audio"}],"TotalRecordCount":3}"#;
    let src = source(MockTransport::new().route("Items/t1/InstantMix", 200, mix));
    let seed = Track::new("t1", "a");
    let tracks = run(src.similar_songs(&seed, 20)).unwrap();
    let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2", "t3"], "the seed once, in front");
    let asked = query(&requests(&src)[0]);
    assert_eq!(requests(&src)[0].url.path(), "/Items/t1/InstantMix");
    assert_eq!(
        (asked["Limit"].as_str(), asked["userId"].as_str()),
        ("20", "u1")
    );
    // An instant mix for a track target is the same call.
    let again = run(src.instant_mix(&MixTarget::Track(seed), 2)).unwrap();
    assert_eq!(again.len(), 2);
}

// ---------------------------------------------------------------- lyrics

// QuellenTests.liedtext
#[test]
fn lyrics_are_ordered_by_time_and_a_404_means_none() {
    let src = source(
        MockTransport::new()
            .route("Audio/l2/Lyrics", 200, LYRICS)
            .route("Audio/gibtsnicht/Lyrics", 404, "{}"),
    );
    let text = run(src.lyrics(&Track::new("l2", ""))).unwrap().unwrap();
    assert!(text.is_synced());
    let times: Vec<Option<f64>> = text.lines().iter().map(|l| l.time_secs).collect();
    assert_eq!(times, [Some(0.0), Some(4.2), Some(8.0), Some(9.05)]);
    assert!(text.lines()[2].is_pause());
    assert_eq!(
        run(src.lyrics(&Track::new("gibtsnicht", ""))).unwrap(),
        None
    );
}

// QuellenTests.liedtextUngetaktet: without `Start`, or the same time everywhere, a text is not synced
#[test]
fn lyrics_without_timing_are_not_synced() {
    let src = source(
        MockTransport::new()
            .route("Audio/u1/Lyrics", 200, LYRICS_UNSYNCED)
            .route("Audio/u2/Lyrics", 200, LYRICS_ZERO_TIMES),
    );
    let without = run(src.lyrics(&Track::new("u1", ""))).unwrap().unwrap();
    assert!(!without.is_synced());
    assert_eq!(without.lines().len(), 4);
    assert_eq!(without.current_line(30.0, 0.0), None);
    let zero = run(src.lyrics(&Track::new("u2", ""))).unwrap().unwrap();
    assert!(!zero.is_synced());
    assert_eq!(
        zero.lines()[0].text,
        "Die Stadt geht aus, Laterne f\u{fc}r Laterne"
    );
}

#[test]
fn a_text_without_a_word_is_none_and_a_server_error_is_an_error() {
    let src = source(
        MockTransport::new()
            .route("Audio/e/Lyrics", 200, r#"{"Lyrics":[{"Text":" "}]}"#)
            .route("Audio/x/Lyrics", 500, "{}"),
    );
    assert_eq!(run(src.lyrics(&Track::new("e", ""))).unwrap(), None);
    assert!(run(src.lyrics(&Track::new("x", ""))).is_err());
}

// ---------------------------------------------------------------- favourites

// FavoritTests.neuerWeg
#[test]
fn favourites_use_user_favorite_items_and_off_is_a_delete() {
    let src = source(MockTransport::new().route("UserFavoriteItems/l1", 200, HEART));
    run(src.set_favourite(&FavouriteTarget::Track("l1".into()), true)).unwrap();
    run(src.set_favourite(&FavouriteTarget::Track("l1".into()), false)).unwrap();
    assert_eq!(
        calls(&src),
        ["POST /UserFavoriteItems/l1", "DELETE /UserFavoriteItems/l1"]
    );
    assert!(requests(&src).iter().all(|r| query(r)["userId"] == "u1"));
}

// FavoritTests.alterWeg
#[test]
fn on_jellyfin_10_8_the_old_path_follows_the_404_and_is_then_used_at_once() {
    let src = source(
        MockTransport::new()
            .route("UserFavoriteItems/l1", 404, "")
            .route("Users/u1/FavoriteItems/l1", 200, HEART)
            .route("Users/u1/FavoriteItems/al1", 200, HEART),
    );
    run(src.set_favourite(&FavouriteTarget::Track("l1".into()), true)).unwrap();
    run(src.set_favourite(&FavouriteTarget::Album("al1".into()), false)).unwrap();
    assert_eq!(
        calls(&src),
        [
            "POST /UserFavoriteItems/l1",
            "POST /Users/u1/FavoriteItems/l1",
            "DELETE /Users/u1/FavoriteItems/al1",
        ]
    );
}

// FavoritTests.nachsetzen
#[test]
fn the_heart_is_set_again_after_progress_and_stopped_and_then_no_more() {
    let src = source(MockTransport::new().route("UserFavoriteItems/l1", 200, HEART));
    run(async {
        src.report(PlayReport::Started(state("l1"))).await;
        src.set_favourite(&FavouriteTarget::Track("l1".into()), true)
            .await
            .unwrap();
        src.report(PlayReport::Progress(state("l1"))).await;
        src.report(PlayReport::Progress(state("l2"))).await;
        src.report(PlayReport::Stopped(state("l1"))).await;
        src.report(PlayReport::Started(state("l1"))).await;
    });
    assert_eq!(
        calls(&src),
        [
            "POST /Sessions/Playing",
            "POST /UserFavoriteItems/l1",
            "POST /Sessions/Playing/Progress",
            "POST /UserFavoriteItems/l1",
            "POST /Sessions/Playing/Progress",
            "POST /Sessions/Playing/Stopped",
            "POST /UserFavoriteItems/l1",
            "POST /Sessions/Playing",
        ]
    );
}

// FavoritTests.nachsetzenAus
#[test]
fn a_heart_switched_off_is_set_off_again_with_a_delete() {
    let src = source(MockTransport::new().route("UserFavoriteItems/l1", 200, HEART));
    run(async {
        src.report(PlayReport::Started(state("l1"))).await;
        src.set_favourite(&FavouriteTarget::Track("l1".into()), false)
            .await
            .unwrap();
        src.report(PlayReport::Stopped(state("l1"))).await;
    });
    assert_eq!(
        calls(&src),
        [
            "POST /Sessions/Playing",
            "DELETE /UserFavoriteItems/l1",
            "POST /Sessions/Playing/Stopped",
            "DELETE /UserFavoriteItems/l1",
        ]
    );
}

/// Switched here while something else played, changed back elsewhere since, then played: the reports leave it alone.
#[test]
fn the_heart_of_a_song_that_does_not_play_is_not_set_again_when_it_plays_later() {
    let src = source(MockTransport::new().route("UserFavoriteItems/l1", 200, HEART));
    run(async {
        src.report(PlayReport::Started(state("l2"))).await;
        src.set_favourite(&FavouriteTarget::Track("l1".into()), true)
            .await
            .unwrap();
        src.report(PlayReport::Stopped(state("l2"))).await;
        src.report(PlayReport::Started(state("l1"))).await;
        src.report(PlayReport::Progress(state("l1"))).await;
    });
    assert_eq!(
        calls(&src),
        [
            "POST /Sessions/Playing",
            "POST /UserFavoriteItems/l1",
            "POST /Sessions/Playing/Stopped",
            "POST /Sessions/Playing",
            "POST /Sessions/Playing/Progress",
        ]
    );
}

// FavoritTests.albumNicht
#[test]
fn an_album_heart_is_not_set_again_only_tracks_play() {
    let src = source(MockTransport::new().route("UserFavoriteItems/l1", 200, HEART));
    run(async {
        src.set_favourite(&FavouriteTarget::Album("l1".into()), true)
            .await
            .unwrap();
        src.report(PlayReport::Progress(state("l1"))).await;
    });
    assert_eq!(
        calls(&src),
        [
            "POST /UserFavoriteItems/l1",
            "POST /Sessions/Playing/Progress"
        ]
    );
}

// FavoritTests.keinWeg: the error arrives, so the heart jumps back; nothing sets it again behind the user's back
#[test]
fn a_heart_that_could_not_be_set_gives_the_error_and_is_not_set_again_later() {
    let src = source(
        MockTransport::new()
            .route("UserFavoriteItems/l1", 500, "")
            .route("Users/u1/FavoriteItems/l1", 500, ""),
    );
    run(src.report(PlayReport::Started(state("l1"))));
    let sent = run(src.set_favourite(&FavouriteTarget::Track("l1".into()), true));
    assert!(sent.is_err());
    let before = requests(&src).len();
    run(src.report(PlayReport::Progress(state("l1"))));
    assert_eq!(requests(&src).len(), before + 1, "only the report itself");
}

// FavoritTests.lieblingssongs
#[test]
fn the_favourite_songs_are_all_hearts_even_outside_the_chosen_library() {
    let src = source(MockTransport::new().route("Items", 200, LIKED));
    src.select_library(Some("musik1".into()));
    let tracks = run(src.favourite_tracks()).unwrap();
    let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["l1", "l9"]);
    assert!(tracks.iter().all(|t| t.favourite));
    let asked = query(&requests(&src)[0]);
    assert!(!asked.contains_key("ParentId"));
    assert_eq!(asked["Filters"], "IsFavorite");
    assert_eq!(asked["Recursive"], "true");
    assert_eq!(asked["EnableUserData"], "true");
    assert_eq!(asked["userId"], "u1");
}

// ---------------------------------------------------------------- playing

fn flac(id: &str) -> Track {
    Track {
        format: Some(swiftly_music::AudioFormat {
            codec: Some("flac".into()),
            container: Some("flac".into()),
            ..Default::default()
        }),
        ..Track::new(id, "")
    }
}

// QuellenTests.abspielwegDirekt
#[test]
fn the_direct_address_is_the_file_with_extension_static_and_api_key() {
    let src = source(MockTransport::new());
    let track = Track {
        source_id: Some("q1".into()),
        ..flac("l1")
    };
    let route = src.play_route(&track, "s-1", None).unwrap();
    assert_eq!(route.kind, PlayKind::Direct);
    let url = swiftly_net::Url::parse(&route.address).unwrap();
    assert_eq!(url.path(), "/Audio/l1/stream.flac");
    let q = url_query(&route.address);
    assert_eq!(q["static"], "true");
    assert_eq!(q["ApiKey"], "tok");
    assert!(!q.contains_key("api_key"));
    assert_eq!(q["mediaSourceId"], "q1");
    assert_eq!(q["playSessionId"], "s-1");
    assert_eq!(q["deviceId"], "g");
    assert_eq!(route.mime.as_deref(), Some("audio/flac"));
    assert_eq!(route.session.as_deref(), Some("s-1"));
    assert!(route.transcode.is_none());

    let ogg = Track {
        format: Some(swiftly_music::AudioFormat {
            codec: Some("wmav2".into()),
            container: Some("asf".into()),
            ..Default::default()
        }),
        ..Track::new("l3", "")
    };
    let converted = src.play_route(&ogg, "s-2", None).unwrap();
    assert_eq!(converted.kind, PlayKind::Transcoded);
    assert_eq!(
        swiftly_net::Url::parse(&converted.address).unwrap().path(),
        "/Audio/l3/stream.mp3"
    );
    let q = url_query(&converted.address);
    assert_eq!(q["audioCodec"], "mp3");
    assert_eq!(q["audioBitRate"], "320000");
    assert_eq!(q["static"], "false");
    assert_eq!(converted.mime.as_deref(), Some("audio/mpeg"));
    let target = converted.transcode.unwrap();
    assert_eq!((target.codec.as_str(), target.bitrate_kbps), ("mp3", 320));

    // For downloading, without a play session: the original.
    let download = src.download_route(&track, None).unwrap();
    assert!(!url_query(&download.address).contains_key("playSessionId"));
    assert_eq!(download.kind, PlayKind::Direct);
    assert_eq!(download.session, None);

    // With a top rate even FLAC is converted, at the rate of the limit.
    let capped = src.play_route(&track, "s-3", Some(128)).unwrap();
    assert_eq!(capped.kind, PlayKind::Transcoded);
    assert_eq!(url_query(&capped.address)["audioBitRate"], "128000");
}

// AushandelnTests.aushandeln
#[test]
fn after_negotiating_what_the_server_says_holds() {
    let src = source(MockTransport::new().route("Items/l1/PlaybackInfo", 200, PLAYBACK_INFO));
    let track = flac("l1");
    assert_eq!(
        src.play_route(&track, "s", None).unwrap().kind,
        PlayKind::Direct
    );
    run(src.prepare(std::slice::from_ref(&track), None));
    let asked = requests(&src).pop().unwrap();
    assert_eq!(format!("{:?}", asked.method), "Post");
    assert_eq!(asked.url.path(), "/Items/l1/PlaybackInfo");
    assert_eq!(query(&asked)["AutoOpenLiveStream"], "false");
    assert!(body(&asked)["DeviceProfile"]["DirectPlayProfiles"].is_array());
    let route = src.play_route(&track, "s", None).unwrap();
    assert_eq!(route.kind, PlayKind::Transcoded);
    assert_eq!(url_query(&route.address)["audioBitRate"], "192000");
    // Downloaded is the original all the same.
    assert_eq!(
        src.download_route(&track, None).unwrap().kind,
        PlayKind::Direct
    );
    // It is asked once per track.
    run(src.prepare(&[track], None));
    assert_eq!(requests(&src).len(), 1);
}

#[test]
fn when_the_server_does_not_answer_the_own_rule_holds() {
    let src = source(MockTransport::new().route("Items/l1/PlaybackInfo", 500, "{}"));
    let track = flac("l1");
    run(src.prepare(std::slice::from_ref(&track), None));
    assert_eq!(
        src.play_route(&track, "s", None).unwrap().kind,
        PlayKind::Direct
    );
}

// QuellenTests.meldung
#[test]
fn reports_carry_jellyfins_field_names_and_the_kind_of_playback() {
    let src = source(MockTransport::new());
    let mut s = state("l1");
    s.track.source_id = Some("q1".into());
    s.position_secs = 98.4;
    s.paused = true;
    s.kind = PlayKind::Transcoded;
    s.session = Some("s-1".into());
    s.shuffled = true;
    run(async {
        src.report(PlayReport::Started(s.clone())).await;
        src.report(PlayReport::Progress(s.clone())).await;
        src.report(PlayReport::Stopped(s.clone())).await;
        src.report(PlayReport::Heard {
            track: s.track.clone(),
            started: 0,
        })
        .await;
    });
    assert_eq!(
        calls(&src),
        [
            "POST /Sessions/Playing",
            "POST /Sessions/Playing/Progress",
            "POST /Sessions/Playing/Stopped"
        ]
    );
    let all = requests(&src);
    let start = body(&all[0]);
    assert_eq!(start["ItemId"], "l1");
    assert_eq!(start["MediaSourceId"], "q1");
    assert_eq!(start["PlaySessionId"], "s-1");
    assert_eq!(start["PositionTicks"], 984_000_000_i64);
    assert_eq!(start["IsPaused"], true);
    assert_eq!(start["CanSeek"], true);
    assert_eq!(start["PlayMethod"], "Transcode");
    assert_eq!(start["PlaybackOrder"], "Shuffle");
    assert_eq!(start["RepeatMode"], "RepeatNone");
    assert_eq!(start["VolumeLevel"], 100);
    assert_eq!(start["IsMuted"], false);
    assert!(start.get("EventName").is_none());
    assert!(start.get("NowPlayingQueue").is_none());
    assert_eq!(body(&all[1])["EventName"], "pause");
    let stop = body(&all[2]);
    assert_eq!(stop["PositionTicks"], 984_000_000_i64);
    assert_eq!(stop["Failed"], false);
    assert!(stop.get("IsPaused").is_none());
}

#[test]
fn a_running_track_reports_the_queue_the_repeat_mode_and_the_volume() {
    let src = source(MockTransport::new());
    let mut s = state("b");
    s.paused = false;
    s.queue = vec!["a".into(), "b".into(), "c".into()];
    s.index = Some(1);
    s.repeat = Repeat::One;
    s.volume = 35;
    s.muted = true;
    run(src.report(PlayReport::Progress(s)));
    let sent = body(&requests(&src)[0]);
    assert_eq!(sent["RepeatMode"], "RepeatOne");
    assert_eq!(sent["EventName"], "timeupdate");
    assert_eq!(sent["VolumeLevel"], 35);
    assert_eq!(sent["IsMuted"], true);
    let queue = sent["NowPlayingQueue"].as_array().unwrap();
    assert_eq!(queue.len(), 3);
    assert_eq!(queue[1]["Id"], "b");
    assert_eq!(queue[1]["PlaylistItemId"], "playlistItem1");
    assert_eq!(sent["PlaylistItemId"], "playlistItem1");
}

#[test]
fn a_late_listen_is_marked_as_played_at_its_time_and_a_live_one_is_not_sent() {
    let src = source(MockTransport::new());
    let track = Track::new("l1", "");
    let at = secs("2026-09-23T10:00:00Z");
    run(src.scrobble(&track, at, false)).unwrap();
    assert!(requests(&src).is_empty());
    run(src.scrobble(&track, at, true)).unwrap();
    let sent = &requests(&src)[0];
    assert_eq!(calls(&src), ["POST /UserPlayedItems/l1"]);
    let q = query(sent);
    assert_eq!(q["datePlayed"], "2026-09-23T10:00:00Z");
    assert_eq!(q["userId"], "u1");
}

#[test]
fn a_listen_whose_reports_never_reach_the_server_is_not_taken_as_counted() {
    let away = source(MockTransport::new().route_error(
        "Sessions/Playing/Progress",
        ErrorKind::Transport(TransportReason::NoHttpResponse),
    ));
    let track = Track::new("a", "");
    run(away.report(PlayReport::Progress(state("a"))));
    assert!(run(away.scrobble(&track, 0, false)).is_err());
    // Another song says nothing about this one, and a report that got through takes it back.
    assert!(run(away.scrobble(&Track::new("b", ""), 0, false)).is_ok());
    run(away.report(PlayReport::Started(state("a"))));
    assert!(run(away.scrobble(&track, 0, false)).is_ok());
}

// ---------------------------------------------------------------- playlists

#[test]
fn a_playlist_with_fewer_songs_than_counted_keeps_the_count_of_the_server() {
    let src = source(
        MockTransport::new()
            .route("Items/p1", 200, PLAYLIST_HEAD)
            .route(
                "Playlists/p1/Items",
                200,
                r#"{"Items":[{"Id":"t1","Name":"a","Type":"Audio"}],"TotalRecordCount":1}"#,
            ),
    );
    let detail = run(src.playlist("p1")).unwrap();
    assert_eq!(detail.tracks.len(), 1);
    assert_eq!(detail.playlist.track_count, Some(3));
}

#[test]
fn a_large_playlist_is_read_in_parts_to_its_end() {
    // The second part begins with the last song of the first: somebody added one meanwhile.
    let part = |from: usize, to: usize| {
        let rows: Vec<String> = (from..to)
            .map(|i| {
                format!(r#"{{"Id":"t{i}","Name":"n","Type":"Audio","PlaylistItemId":"e{i}"}}"#)
            })
            .collect();
        format!(
            r#"{{"Items":[{}],"TotalRecordCount":1100}}"#,
            rows.join(",")
        )
    };
    let src = source(
        MockTransport::new()
            .route("Items/p1", 200, PLAYLIST_HEAD)
            .route("Playlists/p1/Items", 200, &part(0, 500))
            .route("Playlists/p1/Items", 200, &part(499, 999))
            .route("Playlists/p1/Items", 200, &part(999, 1099)),
    );
    let detail = run(src.playlist("p1")).unwrap();
    let ids: Vec<String> = detail.tracks.iter().map(|t| t.id.clone()).collect();
    let all: Vec<String> = (0..1099).map(|i| format!("t{i}")).collect();
    assert_eq!(ids, all);
    assert_eq!(detail.entry_ids.len(), 1099);
    let starts: Vec<String> = requests(&src)[1..]
        .iter()
        .map(|r| query(r)["StartIndex"].clone())
        .collect();
    assert_eq!(starts, ["0", "500", "1000"]);
}

#[test]
fn a_playlist_has_entry_ids_and_removing_goes_by_them() {
    let src = source(
        MockTransport::new()
            .route("Items/p1", 200, PLAYLIST_HEAD)
            .route("Playlists/p1/Items", 200, PLAYLIST_ITEMS),
    );
    let detail = run(src.playlist("p1")).unwrap();
    assert_eq!(detail.playlist.name, "Sommer");
    assert_eq!(detail.playlist.track_count, Some(3));
    let entries: Vec<&str> = detail.entry_ids.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(entries, ["e1", "e2", "e3"]);
    assert_eq!(
        detail.tracks[0].id, detail.tracks[2].id,
        "the same track stands twice"
    );

    let src2 = source(MockTransport::new());
    // The second "Eins" (position 2) goes, not the first: by entry id.
    run(src2.remove_from_playlist("p1", &[2], &detail)).unwrap();
    let sent = &requests(&src2)[0];
    assert_eq!(calls(&src2), ["DELETE /Playlists/p1/Items"]);
    assert_eq!(query(sent)["entryIds"], "e3");
    run(src2.remove_from_playlist("p1", &[0, 1, 9], &detail)).unwrap();
    assert_eq!(query(&requests(&src2)[1])["entryIds"], "e1,e2");

    run(src2.move_in_playlist("p1", 0, 2, &detail)).unwrap();
    assert_eq!(
        calls(&src2).last().unwrap(),
        "POST /Playlists/p1/Items/e1/Move/2"
    );
    let before = requests(&src2).len();
    run(src2.move_in_playlist("p1", 7, 2, &detail)).unwrap();
    assert_eq!(
        requests(&src2).len(),
        before,
        "a place that is not there sends nothing"
    );
}

#[test]
fn playlists_are_created_renamed_extended_and_deleted() {
    let src = source(MockTransport::new().route("Playlists", 200, PLAYLIST_NEW));
    let tracks = [
        Track {
            duration_secs: Some(100.0),
            ..Track::new("a", "A")
        },
        Track {
            duration_secs: Some(50.5),
            ..Track::new("b", "B")
        },
    ];
    let made: Playlist = run(src.create_playlist("Sommer", &tracks)).unwrap();
    assert_eq!((made.id.as_str(), made.name.as_str()), ("p9", "Sommer"));
    assert_eq!(
        (made.track_count, made.duration_secs),
        (Some(2), Some(150.5))
    );
    assert!(made.changed.is_some());
    let created = body(&requests(&src)[0]);
    assert_eq!(created["Name"], "Sommer");
    assert_eq!(created["Ids"], serde_json::json!(["a", "b"]));
    assert_eq!(created["UserId"], "u1");
    assert_eq!(created["MediaType"], "Audio");

    run(src.rename_playlist("p9", "Winter")).unwrap();
    assert_eq!(
        body(&requests(&src)[1]),
        serde_json::json!({"Name": "Winter"})
    );
    let many: Vec<Track> = (0..120).map(|i| Track::new(format!("t{i}"), "")).collect();
    run(src.append_to_playlist("p9", &many)).unwrap();
    run(src.delete_playlist("p9")).unwrap();
    assert_eq!(
        calls(&src)[2..],
        [
            "POST /Playlists/p9/Items",
            "POST /Playlists/p9/Items",
            "POST /Playlists/p9/Items",
            "DELETE /Items/p9"
        ]
    );
    let sizes: Vec<usize> = requests(&src)[2..5]
        .iter()
        .map(|r| query(r)["ids"].split(',').count())
        .collect();
    assert_eq!(
        sizes,
        [50, 50, 20],
        "bundles of fifty: the ids stand in the address"
    );
}

#[test]
fn playlists_of_the_server_are_audio_playlists_by_name() {
    let answer = r#"{"Items":[{"Id":"p1","Name":"Sommer","Type":"Playlist","ChildCount":3,"RunTimeTicks":18000000000,"DateCreated":"2026-09-20T18:02:11.1234567Z","UserData":{"IsFavorite":true}}],"TotalRecordCount":1}"#;
    let src = source(MockTransport::new().route("Items", 200, answer));
    let lists = run(src.playlists()).unwrap();
    assert_eq!(lists[0].track_count, Some(3));
    assert_eq!(lists[0].duration_secs, Some(1800.0));
    assert!(lists[0].favourite);
    assert_eq!(lists[0].changed, Some(secs("2026-09-20T18:02:11.1234567Z")));
    let asked = query(&requests(&src)[0]);
    assert_eq!(
        (
            asked["IncludeItemTypes"].as_str(),
            asked["MediaTypes"].as_str()
        ),
        ("Playlist", "Audio")
    );
}

// ---------------------------------------------------------------- pictures

#[test]
fn cover_addresses_come_in_tiers_and_carry_the_token() {
    let src = source(MockTransport::new());
    let cover = ImageRef {
        id: "al1".into(),
        tag: Some("tagAl1".into()),
        backdrop: false,
    };
    for (edge, tier) in [
        (100, "120"),
        (250, "300"),
        (301, "600"),
        (999, "1000"),
        (1500, "1200"),
    ] {
        let address = src.image_url(&cover, edge).unwrap();
        let url = swiftly_net::Url::parse(&address).unwrap();
        assert_eq!(url.path(), "/Items/al1/Images/Primary");
        let q = url_query(&address);
        assert_eq!(
            (q["fillWidth"].as_str(), q["fillHeight"].as_str()),
            (tier, tier),
            "edge {edge}"
        );
        assert_eq!((q["tag"].as_str(), q["ApiKey"].as_str()), ("tagAl1", "tok"));
    }
    let backdrop = ImageRef {
        backdrop: true,
        ..cover
    };
    let hero = src.hero_image_url(&backdrop, 800).unwrap();
    assert_eq!(
        swiftly_net::Url::parse(&hero).unwrap().path(),
        "/Items/al1/Images/Backdrop"
    );
    assert_eq!(url_query(&hero)["maxWidth"], "1000");
    let profile = src.profile_image_url(64).unwrap();
    assert_eq!(
        swiftly_net::Url::parse(&profile).unwrap().path(),
        "/Users/u1/Images/Primary"
    );
    assert_eq!(url_query(&profile)["fillWidth"], "120");
    src.client().set_session(None);
    assert!(
        src.image_url(&ImageRef::new("x"), 100).is_none(),
        "no token, no address"
    );
}

#[test]
fn the_capabilities_name_every_sort_and_both_favourites() {
    let caps = source(MockTransport::new()).capabilities();
    assert_eq!(caps.album_sorts.len(), 7);
    assert_eq!(caps.track_sorts.len(), 5);
    assert!(caps.artist_favourites && caps.playlist_favourites && !caps.server_queue);
}

#[test]
fn a_playlist_that_answers_without_its_songs_keeps_the_count_of_the_server() {
    let src = source(
        MockTransport::new()
            .route("Items/p1", 200, PLAYLIST_HEAD)
            .route("Playlists/p1/Items", 200, "{}"),
    );
    let detail = run(src.playlist("p1")).unwrap();
    assert!(detail.tracks.is_empty());
    assert_eq!(
        detail.playlist.track_count,
        Some(3),
        "not an empty playlist"
    );
}

#[test]
fn a_random_draw_asks_the_server_for_the_order_and_only_so_many() {
    let src =
        source(MockTransport::new().route("Items", 200, r#"{"Items":[],"TotalRecordCount":0}"#));
    run(src.tracks(ListQuery {
        count: 200,
        ..ListQuery::new(TrackSort::Random)
    }))
    .unwrap();
    let sent = requests(&src);
    assert_eq!(sent.len(), 1);
    let q = query(&sent[0]);
    assert_eq!(
        (q["SortBy"].as_str(), q["Limit"].as_str()),
        ("Random", "200")
    );
}

#[test]
fn every_quality_changes_the_address_when_streaming_and_when_downloading() {
    let src = source(MockTransport::new());
    let track = flac("l1");
    for kbps in [320, 256, 192, 128] {
        for route in [
            src.play_route(&track, "s", Some(kbps)).unwrap(),
            src.download_route(&track, Some(kbps)).unwrap(),
        ] {
            assert_eq!(route.kind, PlayKind::Transcoded);
            assert_eq!(
                url_query(&route.address)["audioBitRate"],
                (kbps * 1000).to_string()
            );
            assert_eq!(route.transcode.map(|t| t.bitrate_kbps), Some(kbps));
        }
    }
    assert_eq!(
        src.play_route(&track, "s", None).unwrap().kind,
        PlayKind::Direct
    );
}

#[test]
fn what_the_server_said_for_the_mobile_network_does_not_hold_on_wifi() {
    let src = source(MockTransport::new().route("Items/l1/PlaybackInfo", 200, PLAYBACK_INFO));
    let track = flac("l1");
    run(src.prepare(std::slice::from_ref(&track), Some(128)));
    let mobile = src.play_route(&track, "s", Some(128)).unwrap();
    assert_eq!(url_query(&mobile.address)["audioBitRate"], "128000");
    // Wi-Fi with the original: the answer to the question with a limit is not used ...
    assert_eq!(
        src.play_route(&track, "s", None).unwrap().kind,
        PlayKind::Direct
    );
    // ... and the server is asked again.
    run(src.prepare(&[track], None));
    assert_eq!(requests(&src).len(), 2);
}

#[test]
fn a_genre_without_counts_asks_its_albums_and_songs_for_their_totals() {
    let src = source(
        MockTransport::new()
            .route("Items", 200, r#"{"Items":[],"TotalRecordCount":12}"#)
            .route("Items", 200, r#"{"Items":[],"TotalRecordCount":140}"#),
    );
    let genre = swiftly_music::model::Genre {
        name: "Hip-Hop".into(),
        variants: vec!["Hip-Hop".into(), "Hip hop".into()],
        ..Default::default()
    };
    assert_eq!(
        run(src.genre_counts(&genre)).unwrap(),
        (Some(12), Some(140))
    );
    let asked: Vec<HashMap<String, String>> = requests(&src).iter().map(query).collect();
    assert_eq!(asked[0]["IncludeItemTypes"], "MusicAlbum");
    assert_eq!(asked[1]["IncludeItemTypes"], "Audio");
    assert!(
        asked
            .iter()
            .all(|q| q["Genres"] == "Hip-Hop|Hip hop" && q["Limit"] == "1")
    );
}

/// The mix of "J-Pop" finds the songs whose only genre is "Holiday, J-Pop, J-Rock", in one request.
#[test]
fn a_genre_inside_a_longer_server_name_is_its_own_genre_and_its_mix_asks_for_both() {
    let genres = r#"{"Items":[{"Id":"g1","Name":"Holiday, J-Pop, J-Rock"},{"Id":"g2","Name":"J-Pop"},{"Id":"g3","Name":"Folk, World, & Country"},{"Id":"g4","Name":"R&B/Soul"}],"TotalRecordCount":4}"#;
    let songs = r#"{"Items":[{"Id":"t1","Name":"a","Type":"Audio","Genres":["Holiday, J-Pop, J-Rock"]}],"TotalRecordCount":1}"#;
    let src = source(
        MockTransport::new()
            .route("MusicGenres", 200, genres)
            .route("Items", 200, songs),
    );
    let names: Vec<String> = run(src.genres())
        .unwrap()
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(
        names,
        [
            "Holiday",
            "J-Pop",
            "J-Rock",
            "Folk, World, & Country",
            "R&B/Soul"
        ]
    );
    let mix = run(swiftly_music::genre_mix::genre_mix(&src, "J-Pop", 50)).unwrap();
    assert_eq!(mix.len(), 1);
    let asked = requests(&src);
    assert_eq!(
        asked.len(),
        3,
        "the list twice, then one request for the songs"
    );
    let last = query(&asked[2]);
    assert_eq!(last["Genres"], "Holiday, J-Pop, J-Rock|J-Pop");
    assert_eq!(
        (last["SortBy"].as_str(), last["Limit"].as_str()),
        ("Random", "50")
    );
}

#[test]
fn an_albums_genre_text_is_taken_apart() {
    let albums = r#"{"Items":[{"Id":"a","Name":"A","Type":"MusicAlbum","Genres":["Holiday; J-Pop / J-Rock","Folk, World, & Country","j-pop"]}],"TotalRecordCount":1}"#;
    let src = source(MockTransport::new().route("Items", 200, albums));
    let page = run(src.albums(ListQuery::new(AlbumSort::New))).unwrap();
    assert_eq!(
        page.items[0].genres,
        ["Holiday", "J-Pop", "J-Rock", "Folk, World, & Country"]
    );
}
