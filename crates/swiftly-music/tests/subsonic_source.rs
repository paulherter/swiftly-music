//! `SubsonicMusic` through the `MusicSource` trait, against recorded answers (`MockTransport`).
//! Ported from the old app's Subsonic source tests (same values), plus the rules of the brief.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;

use futures_executor::block_on;
use swiftly_music::source::{
    AlbumSort, ArtistSort, FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError,
    MusicSource, PlayKind, PlayReport, PlaybackState, PlaylistDetail, ServerFilter, TrackSort,
};
use swiftly_music::{
    AccountKey, Album, AlbumKind, Artist, ArtistRef, AudioFormat, ImageRef, Playlist, SourceKind,
    SubsonicMusic, Track,
};
use swiftly_net::{ErrorKind, HttpRequest, MockTransport};
use swiftly_queue::play_rule;
use swiftly_subsonic::{Credentials, SubsonicClient};

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../swiftly-subsonic/tests/fixtures/", $name))
    };
}

const BASE: &str = "https://music.example.org";

type Source = SubsonicMusic<MockTransport>;

fn route(mock: MockTransport, endpoint: &str, body: &str) -> MockTransport {
    mock.route(&format!("{endpoint}.view"), 200, body)
}

fn source(mock: MockTransport) -> Source {
    let credentials = Credentials::new(BASE, "demo", "demo").expect("credentials");
    SubsonicMusic::new(SubsonicClient::new(mock, credentials).with_salt("abc")).with_shuffle_seed(1)
}

fn envelope(body: &str) -> String {
    format!(
        r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0","openSubsonic":true,{body}}}}}"#
    )
}

fn requests(source: &Source) -> Vec<HttpRequest> {
    source.client().transport().requests()
}

fn endpoint(request: &HttpRequest) -> String {
    request
        .url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or_default()
        .trim_end_matches(".view")
        .to_owned()
}

fn endpoints(source: &Source) -> Vec<String> {
    requests(source).iter().map(endpoint).collect()
}

fn calls(source: &Source, name: &str) -> Vec<HttpRequest> {
    requests(source)
        .into_iter()
        .filter(|r| endpoint(r) == name)
        .collect()
}

fn query(request: &HttpRequest) -> HashMap<String, String> {
    request
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn all(request: &HttpRequest, name: &str) -> Vec<String> {
    request
        .url
        .query_pairs()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .collect()
}

fn track(id: &str) -> Track {
    Track::new(id, format!("Lied {id}"))
}

fn flac() -> AudioFormat {
    AudioFormat {
        codec: Some("flac".into()),
        container: Some("flac".into()),
        ..AudioFormat::default()
    }
}

/// An album answer with songs `(id, artistId, playCount)`.
fn album_answer(id: &str, songs: &[(&str, &str, i64)]) -> String {
    let entries: Vec<String> = songs
        .iter()
        .enumerate()
        .map(|(n, (song, artist, plays))| {
            format!(
                r#"{{"id":"{song}","title":"T {song}","albumId":"{id}","artistId":"{artist}","track":{},"playCount":{plays},"suffix":"mp3"}}"#,
                n + 1
            )
        })
        .collect();
    envelope(&format!(
        r#""album":{{"id":"{id}","name":"A {id}","songCount":{},"song":[{}]}}"#,
        songs.len(),
        entries.join(",")
    ))
}

// ---------------------------------------------------------------- the account

#[test]
fn it_says_what_it_is_and_what_it_can() {
    let s = source(MockTransport::new());
    assert_eq!(s.kind(), SourceKind::Subsonic);
    assert_eq!(s.user_name(), "demo");
    assert_eq!(
        s.account().key(),
        AccountKey::new("https://music.example.org/", "demo").key()
    );
    let caps = s.capabilities();
    assert_eq!(caps.album_sorts.len(), 7);
    assert_eq!(caps.track_sorts, [TrackSort::Name, TrackSort::Random]);
    assert!(caps.artist_favourites && caps.server_queue && !caps.playlist_favourites);
    assert!(endpoints(&s).is_empty());
}

#[test]
fn what_the_api_cannot_do_is_unsupported_and_asks_nothing() {
    let s = source(MockTransport::new());
    assert_eq!(
        block_on(s.audiobook("x")).unwrap_err(),
        MusicError::Unsupported
    );
    assert!(block_on(s.audiobooks()).unwrap().is_empty());
    assert!(!block_on(s.has_audiobooks()));
    assert_eq!(
        block_on(s.set_favourite(&FavouriteTarget::Playlist("p".into()), true)).unwrap_err(),
        MusicError::Unsupported
    );
    assert!(endpoints(&s).is_empty());
}

#[test]
fn the_stored_sign_in_is_checked_by_ping() {
    let valid = source(route(MockTransport::new(), "ping", fixture!("ping.json")));
    assert_eq!(block_on(valid.check_login()), LoginStatus::Valid);
    let wrong = source(route(
        MockTransport::new(),
        "ping",
        fixture!("fehler40.json"),
    ));
    assert_eq!(block_on(wrong.check_login()), LoginStatus::Invalid);
    let offline =
        source(MockTransport::new().route_error("ping.view", ErrorKind::Network { code: -1009 }));
    assert_eq!(block_on(offline.check_login()), LoginStatus::Unknown);
}

#[test]
fn the_probe_pings_and_names_the_server() {
    let ok = source(route(MockTransport::new(), "ping", fixture!("ping.json")));
    let name = block_on(ok.probe()).expect("probe");
    assert!(!name.is_empty());
    assert_eq!(endpoints(&ok), ["ping"]);
    let wrong = source(route(
        MockTransport::new(),
        "ping",
        fixture!("fehler40.json"),
    ));
    let err = block_on(wrong.probe()).unwrap_err();
    assert_eq!(LoginStatus::from_error(&err), LoginStatus::Invalid);
}

// ---------------------------------------------------------------- library and pages

// "Album: Format aus Endung, Favorit aus dem Stern"
#[test]
fn an_album_has_its_format_from_the_extension() {
    let s = source(route(
        MockTransport::new(),
        "getAlbum",
        fixture!("getAlbum.json"),
    ));
    let detail = block_on(s.album("4QZO6nBGty9odiq7pUok5n")).unwrap();
    assert_eq!(detail.album.title, "Love (All I Was Able To Say)");
    assert_eq!(detail.tracks.len(), 2);
    let t = &detail.tracks[0];
    let format = t.format.as_ref().unwrap();
    assert_eq!(format.codec.as_deref(), Some("mp3"));
    assert_eq!(format.container.as_deref(), Some("mp3"));
    assert_eq!(format.mime.as_deref(), Some("audio/mpeg"));
    assert_eq!(t.duration_secs, Some(189.0));
    assert!(t.image.as_ref().unwrap().id.starts_with("mf-"));
    assert_eq!(detail.album.track_count, Some(2));
}

// "Favoriten mit Veröffentlichungsart"
#[test]
fn favourite_tracks_carry_their_format() {
    let s = source(route(
        MockTransport::new(),
        "getStarred2",
        fixture!("getStarred2.json"),
    ));
    let asked = ListQuery {
        filter: ServerFilter {
            only_favourites: true,
            ..ServerFilter::default()
        },
        ..ListQuery::new(TrackSort::Name)
    };
    let page = block_on(s.tracks(asked)).unwrap();
    let ids: Vec<&str> = page.items.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["l1"]);
    assert!(page.items[0].favourite);
    let f = page.items[0].format.as_ref().unwrap();
    assert_eq!(
        (f.bit_depth, f.sample_rate_hz, f.bitrate_kbps),
        (Some(24), Some(96_000), Some(1411))
    );
    let rule = play_rule::AudioFormat {
        codec: f.codec.clone(),
        container: f.container.clone(),
        bit_depth: f.bit_depth.map(i64::from),
        sample_rate: f.sample_rate_hz.map(i64::from),
        bitrate: f.bitrate_kbps.map(i64::from),
        ..play_rule::AudioFormat::default()
    };
    assert_eq!(
        play_rule::format_label(Some(&rule), '.').as_deref(),
        Some("FLAC 24/96")
    );
    assert_eq!(block_on(s.favourite_tracks()).unwrap().len(), 1);
}

#[test]
fn album_lists_map_kind_and_sort() {
    let s = source(route(
        MockTransport::new(),
        "getAlbumList2",
        fixture!("getAlbumList2.json"),
    ));
    let asked = ListQuery {
        count: 2,
        ..ListQuery::new(AlbumSort::Year)
    };
    let page = block_on(s.albums(asked)).unwrap();
    assert_eq!(page.items.len(), 2);
    // A compilation flag without release types is a compilation.
    assert_eq!(page.items[0].kind, Some(AlbumKind::Compilation));
    assert!(!page.items[0].favourite);
    assert!(page.items[0].last_played.is_some() && page.items[0].play_count == Some(8920));
    // A full page: the next one starts after it.
    assert_eq!(page.next_offset, Some(2));
    let q = query(&calls(&s, "getAlbumList2")[0]);
    assert_eq!(q["type"], "byYear");
    assert_eq!(
        (q["fromYear"].as_str(), q["toYear"].as_str()),
        ("9999", "0")
    );
    assert_eq!((q["size"].as_str(), q["offset"].as_str()), ("2", "0"));
    assert!(!q.contains_key("musicFolderId"));
}

#[test]
fn every_album_order_asks_its_list() {
    let s = source(route(
        MockTransport::new(),
        "getAlbumList2",
        fixture!("getAlbumList2.json"),
    ));
    for (sort, kind) in [
        (AlbumSort::New, "newest"),
        (AlbumSort::Name, "alphabeticalByName"),
        (AlbumSort::Artist, "alphabeticalByArtist"),
        (AlbumSort::RecentlyPlayed, "recent"),
        (AlbumSort::MostPlayed, "frequent"),
        (AlbumSort::Random, "random"),
    ] {
        block_on(s.albums(ListQuery::new(sort))).unwrap();
        let last = calls(&s, "getAlbumList2").pop().unwrap();
        assert_eq!(query(&last)["type"], kind);
    }
    let starred = ListQuery {
        filter: ServerFilter {
            only_favourites: true,
            ..ServerFilter::default()
        },
        ..ListQuery::new(AlbumSort::Name)
    };
    block_on(s.albums(starred)).unwrap();
    assert_eq!(
        query(&calls(&s, "getAlbumList2").pop().unwrap())["type"],
        "starred"
    );
}

// "Ungehört sortiert selbst aus und zählt beim Server weiter"
#[test]
fn unheard_is_sorted_out_here_and_counts_on_at_the_server() {
    let s = source(route(
        MockTransport::new(),
        "getAlbumList2",
        fixture!("getAlbumList2.json"),
    ));
    let asked = ListQuery {
        filter: ServerFilter {
            only_unheard: true,
            ..ServerFilter::default()
        },
        count: 10,
        ..ListQuery::new(AlbumSort::Name)
    };
    let page = block_on(s.albums(asked)).unwrap();
    // Both albums of the sample were heard already.
    assert!(page.items.is_empty());
    assert_eq!(page.next_offset, None);
    // A server page of 100 unheard albums fills a page of one: it goes on after 100.
    let hundred: Vec<String> = (0..100)
        .map(|n| format!(r#"{{"id":"u{n}","name":"U {n}"}}"#))
        .collect();
    let answer = envelope(&format!(
        r#""albumList2":{{"album":[{}]}}"#,
        hundred.join(",")
    ));
    let s = source(route(MockTransport::new(), "getAlbumList2", &answer));
    let asked = ListQuery {
        filter: ServerFilter {
            only_unheard: true,
            ..ServerFilter::default()
        },
        count: 1,
        offset: 40,
        ..ListQuery::new(AlbumSort::New)
    };
    let page = block_on(s.albums(asked)).unwrap();
    assert_eq!(page.items.len(), 100);
    assert_eq!(page.next_offset, Some(140));
    let q = query(&calls(&s, "getAlbumList2")[0]);
    assert_eq!((q["size"].as_str(), q["offset"].as_str()), ("100", "40"));
}

#[test]
fn artists_come_whole_and_are_paged_from_memory() {
    let s = source(route(
        MockTransport::new(),
        "getArtists",
        fixture!("getArtists.json"),
    ));
    let first = block_on(s.artists(ListQuery {
        count: 2,
        ..ListQuery::new(ArtistSort::Name)
    }))
    .unwrap();
    assert_eq!(first.items.len(), 2);
    assert_eq!((first.total, first.next_offset), (Some(3), Some(2)));
    let second = block_on(s.artists(ListQuery {
        offset: 2,
        count: 2,
        ..ListQuery::new(ArtistSort::Name)
    }))
    .unwrap();
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.next_offset, None);
    assert_eq!(
        calls(&s, "getArtists").len(),
        1,
        "the second page comes from memory"
    );
    // "2 Mello" is the only one with a star in the sample.
    let starred = block_on(s.artists(ListQuery {
        filter: ServerFilter {
            only_favourites: true,
            ..ServerFilter::default()
        },
        ..ListQuery::new(ArtistSort::Name)
    }))
    .unwrap();
    let names: Vec<&str> = starred.items.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["2 Mello"]);
    assert!(starred.items[0].favourite);
    assert_eq!((starred.total, starred.next_offset), (Some(1), None));
}

#[test]
fn an_artist_page_has_albums_newest_first_and_counts() {
    let s = source(route(
        MockTransport::new(),
        "getArtist",
        fixture!("getArtist.json"),
    ));
    let detail = block_on(s.artist("04HrSORpypcLGNUdQp37gn")).unwrap();
    let years: Vec<_> = detail.albums.iter().map(|a| a.year).collect();
    assert_eq!(years, [Some(2011), Some(2010)]);
    assert_eq!(detail.artist.album_count, Some(2));
    assert_eq!(detail.track_count, Some(6));
    assert_eq!(detail.artist.name, "Back On Earth");
    assert!(detail.artist.image.is_some());
}

#[test]
fn a_playlist_has_positions_as_entry_ids() {
    let s = source(route(
        MockTransport::new(),
        "getPlaylist",
        fixture!("getPlaylist.json"),
    ));
    let detail = block_on(s.playlist("0NYKm1AySipSUAG3ysi6ap")).unwrap();
    assert_eq!(detail.tracks.len(), 2);
    let entries: Vec<&str> = detail.entry_ids.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(entries, ["0", "1"]);
    // The recorded list is cut to two songs; the count stays the server's.
    assert_eq!(detail.playlist.track_count, Some(11));
    assert_eq!(detail.playlist.owner.as_deref(), Some("demo"));
}

#[test]
fn the_start_page_asks_the_three_lists() {
    let s = source(route(
        MockTransport::new(),
        "getAlbumList2",
        fixture!("getAlbumList2.json"),
    ));
    block_on(s.recently_added(8)).unwrap();
    block_on(s.recently_played(8)).unwrap();
    assert_eq!(block_on(s.frequent_albums(8)).unwrap().len(), 2);
    let kinds: Vec<String> = calls(&s, "getAlbumList2")
        .iter()
        .map(|r| query(r)["type"].clone())
        .collect();
    assert_eq!(kinds, ["newest", "recent", "frequent"]);
    assert_eq!(query(&calls(&s, "getAlbumList2")[0])["size"], "8");
}

#[test]
fn tracks_are_the_search_with_an_empty_term_page_by_page() {
    let s = source(route(
        MockTransport::new(),
        "search3",
        fixture!("search3.json"),
    ));
    let page = block_on(s.tracks(ListQuery {
        count: 2,
        ..ListQuery::new(TrackSort::Name)
    }))
    .unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_offset, Some(2));
    let q = query(&calls(&s, "search3")[0]);
    assert_eq!(q["query"], "");
    assert_eq!(
        (q["artistCount"].as_str(), q["albumCount"].as_str()),
        ("0", "0")
    );
    assert_eq!(q["songCount"], "2");
    assert!(!q.contains_key("songOffset"));
    let last = block_on(s.tracks(ListQuery {
        offset: 2,
        count: 5,
        ..ListQuery::new(TrackSort::Name)
    }))
    .unwrap();
    assert_eq!(last.next_offset, None);
    assert_eq!(query(&calls(&s, "search3")[1])["songOffset"], "2");
}

#[test]
fn unheard_tracks_are_filtered_here() {
    let answer = envelope(
        r#""searchResult3":{"song":[{"id":"a","title":"A","playCount":0},{"id":"b","title":"B","playCount":5},{"id":"c","title":"C"}]}"#,
    );
    let s = source(route(MockTransport::new(), "search3", &answer));
    let page = block_on(s.tracks(ListQuery {
        filter: ServerFilter {
            only_unheard: true,
            ..ServerFilter::default()
        },
        count: 10,
        ..ListQuery::new(TrackSort::Name)
    }))
    .unwrap();
    let ids: Vec<&str> = page.items.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert_eq!(query(&calls(&s, "search3")[0])["songCount"], "200");
}

#[test]
fn random_tracks_come_from_get_random_songs() {
    let s = source(route(
        MockTransport::new(),
        "getRandomSongs",
        fixture!("getRandomSongs.json"),
    ));
    let page = block_on(s.tracks(ListQuery {
        count: 30,
        ..ListQuery::new(TrackSort::Random)
    }))
    .unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_offset, None);
    assert_eq!(query(&calls(&s, "getRandomSongs")[0])["size"], "30");
}

// Navidrome (OpenSubsonic): every song row keeps its album id and artist id for "Zum Album" / "Zum Künstler".
#[test]
fn a_subsonic_track_keeps_its_album_and_artist_ids() {
    let s = source(route(
        MockTransport::new(),
        "getRandomSongs",
        fixture!("getRandomSongs.json"),
    ));
    let page = block_on(s.tracks(ListQuery::new(TrackSort::Random))).unwrap();
    assert_eq!(
        page.items[0].album_id.as_deref(),
        Some("62P26JyEMotWs11zrXpJ0F")
    );
    assert_eq!(
        page.items[0].artist_id.as_deref(),
        Some("2Y3qQA6zJC3ObbBrF9ZBoV")
    );
    assert_eq!(
        page.items[1].album_id.as_deref(),
        Some("5zd0ZviSlLJr7U1hmx1ivh")
    );
    assert_eq!(
        page.items[1].artist_id.as_deref(),
        Some("3Vy6szDT2gBLGKc8yCcf5r")
    );
}

// OpenSubsonic lists every artist with an id; an old server names one, and exactly that one stays.
#[test]
fn a_subsonic_song_and_album_name_every_artist_with_its_id() {
    let answer = envelope(
        r#""album":{"id":"al","name":"Duett","artist":"Anna","artistId":"a",
            "artists":[{"id":"a","name":"Anna"},{"id":"b","name":"Ben"}],
            "song":[
              {"id":"s1","title":"Neu","artist":"Anna","artistId":"a",
               "artists":[{"id":"a","name":"Anna"},{"id":"c","name":"Cleo"}]},
              {"id":"s2","title":"Alt","artist":"Anna","artistId":"a"}]}"#,
    );
    let s = source(route(MockTransport::new(), "getAlbum", &answer));
    let detail = block_on(s.album("al")).unwrap();
    let anna = ArtistRef::new("a", "Anna");
    assert_eq!(
        detail.album.artist_links(),
        [anna.clone(), ArtistRef::new("b", "Ben")]
    );
    assert_eq!(
        detail.tracks[0].artist_links(),
        [anna.clone(), ArtistRef::new("c", "Cleo")]
    );
    assert_eq!(detail.tracks[1].artist_links(), [anna]);
}

#[test]
fn genres_and_libraries() {
    let genres = envelope(
        r#""genres":{"genre":[{"value":"Pop","songCount":120,"albumCount":9},{"value":"Jazz","songCount":4,"albumCount":1}]}"#,
    );
    let s = source(route(
        route(MockTransport::new(), "getGenres", &genres),
        "getMusicFolders",
        fixture!("getMusicFolders.json"),
    ));
    let g = block_on(s.genres()).unwrap();
    assert_eq!(g[0].name, "Pop");
    assert_eq!((g[0].album_count, g[0].track_count), (Some(9), Some(120)));
    let libs = block_on(s.libraries()).unwrap();
    assert_eq!(
        libs.iter()
            .map(|l| (l.id.as_str(), l.name.as_str()))
            .collect::<Vec<_>>(),
        [("1", "Musik"), ("2", "Hörspiele")]
    );
}

// "musicFolderId only on lists and search"
#[test]
fn the_chosen_library_goes_only_on_lists_and_search() {
    let mock = route(
        route(
            route(
                MockTransport::new(),
                "getAlbumList2",
                fixture!("getAlbumList2.json"),
            ),
            "search3",
            fixture!("search3.json"),
        ),
        "getAlbum",
        fixture!("getAlbum.json"),
    );
    let s = source(mock);
    assert_eq!(s.selected_library(), None);
    s.select_library(Some("1".into()));
    assert_eq!(s.selected_library().as_deref(), Some("1"));
    block_on(s.albums(ListQuery::new(AlbumSort::New))).unwrap();
    block_on(s.search("x")).unwrap();
    block_on(s.album("a")).unwrap();
    assert_eq!(query(&calls(&s, "getAlbumList2")[0])["musicFolderId"], "1");
    assert_eq!(query(&calls(&s, "search3")[0])["musicFolderId"], "1");
    assert!(!query(&calls(&s, "getAlbum")[0]).contains_key("musicFolderId"));
}

#[test]
fn choosing_another_library_drops_the_remembered_artists() {
    let s = source(route(
        MockTransport::new(),
        "getArtists",
        fixture!("getArtists.json"),
    ));
    let page = |offset| ListQuery {
        offset,
        count: 1,
        ..ListQuery::new(ArtistSort::Name)
    };
    block_on(s.artists(page(0))).unwrap();
    block_on(s.artists(page(1))).unwrap();
    assert_eq!(calls(&s, "getArtists").len(), 1);
    s.select_library(Some("2".into()));
    block_on(s.artists(page(1))).unwrap();
    assert_eq!(calls(&s, "getArtists").len(), 2);
    assert_eq!(query(&calls(&s, "getArtists")[1])["musicFolderId"], "2");
}

// ---------------------------------------------------------------- top tracks, all tracks, mix

#[test]
fn top_tracks_are_the_own_play_counts_over_at_most_twelve_albums() {
    // 14 albums, a1 the most played; the three unplayed ones come last.
    let albums: Vec<String> = (1..=14)
        .map(|n| {
            let plays = if n >= 12 { 0 } else { 100 - n };
            format!(r#"{{"id":"a{n}","name":"A{n}","playCount":{plays}}}"#)
        })
        .collect();
    let artist = envelope(&format!(
        r#""artist":{{"id":"ar","name":"Ar","album":[{}]}}"#,
        albums.join(",")
    ));
    // The first album asked holds the tracks; the others are empty.
    let mock = route(MockTransport::new(), "getArtist", &artist)
        .route(
            "getAlbum.view",
            200,
            &album_answer(
                "x",
                &[
                    ("s1", "ar", 10),
                    ("s2", "other", 99),
                    ("s3", "ar", 0),
                    ("s4", "ar", 40),
                ],
            ),
        )
        .route("getAlbum.view", 200, &album_answer("y", &[]));
    let s = source(mock);
    let tracks = block_on(s.top_tracks(&Artist::new("ar", "Ar"), 10)).unwrap();
    // The other artist's track and the unplayed one are out; the rest by play count.
    let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["s4", "s1"]);
    let asked: Vec<String> = calls(&s, "getAlbum")
        .iter()
        .map(|r| query(r)["id"].clone())
        .collect();
    assert_eq!(
        asked.len(),
        11,
        "the twelve most played, minus the unplayed a12 among them"
    );
    assert!(!asked.contains(&"a12".to_owned()) && !asked.contains(&"a13".to_owned()));
    assert_eq!(asked[0], "a1");
}

#[test]
fn an_artist_none_of_whose_albums_came_is_an_error_and_one_broken_album_is_not() {
    let artist = Artist::new("04HrSORpypcLGNUdQp37gn", "x");
    let head = || {
        route(
            MockTransport::new(),
            "getArtist",
            fixture!("getArtist.json"),
        )
    };
    let gone = source(head().route("getAlbum.view", 500, ""));
    assert!(block_on(gone.all_tracks(&artist)).is_err());
    let half = source(head().route("getAlbum.view", 404, "").route(
        "getAlbum.view",
        200,
        fixture!("getAlbum.json"),
    ));
    assert_eq!(block_on(half.all_tracks(&artist)).unwrap().len(), 2);
}

// "Alle Lieder eines Künstlers: Album für Album, das neueste zuerst"
#[test]
fn all_tracks_of_an_artist_go_album_by_album_newest_first() {
    let second = fixture!("getAlbum.json")
        .replace("12CyVV6UsF1YXW0YbJQiRe", "y1")
        .replace("2xJwxz2WW63FHly9I6Yv8X", "y2");
    let mock = route(
        MockTransport::new(),
        "getArtist",
        fixture!("getArtist.json"),
    )
    .route("getAlbum.view", 200, fixture!("getAlbum.json"))
    .route("getAlbum.view", 200, &second);
    let s = source(mock);
    let tracks = block_on(s.all_tracks(&Artist::new("04HrSORpypcLGNUdQp37gn", "x"))).unwrap();
    // Two albums, two tracks each from the file.
    assert_eq!(tracks.len(), 4);
    let numbers: Vec<_> = tracks.iter().map(|t| t.track_number).collect();
    assert_eq!(numbers, [Some(1), Some(2), Some(1), Some(2)]);
    let asked: Vec<String> = calls(&s, "getAlbum")
        .iter()
        .map(|r| query(r)["id"].clone())
        .collect();
    assert_eq!(asked, ["0T2ybWQjvdxqwNOncne6N6", "4QZO6nBGty9odiq7pUok5n"]);
    assert_eq!(
        tracks[0].id, "12CyVV6UsF1YXW0YbJQiRe",
        "the first answer belongs to the newest album"
    );
}

// "Sofortmix: ähnliche Lieder, sonst Zufall aus dem Künstler"
#[test]
fn an_instant_mix_is_similar_tracks_else_the_artists_own() {
    let artist = || MixTarget::Artist {
        id: "04HrSORpypcLGNUdQp37gn".into(),
        name: "x".into(),
    };
    let with_similar = source(route(
        MockTransport::new(),
        "getSimilarSongs2",
        fixture!("getSimilarSongs2.json"),
    ));
    assert_eq!(
        block_on(with_similar.instant_mix(&artist(), 50))
            .unwrap()
            .len(),
        2
    );

    let without = source(route(
        route(
            route(
                MockTransport::new(),
                "getSimilarSongs2",
                &envelope(r#""similarSongs2":{}"#),
            ),
            "getArtist",
            fixture!("getArtist.json"),
        ),
        "getAlbum",
        fixture!("getAlbum.json"),
    ));
    let mix = block_on(without.instant_mix(&artist(), 50)).unwrap();
    // Two albums with the same two tracks: without doubles.
    let ids: std::collections::HashSet<&str> = mix.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), mix.len());
    assert_eq!(mix.len(), 2);
    assert!(endpoints(&without).contains(&"getArtist".to_owned()));
}

#[test]
fn a_track_mix_starts_with_the_track_and_a_genre_mix_is_random_of_the_genre() {
    let mock = route(
        route(
            route(MockTransport::new(), "getAlbum", fixture!("getAlbum.json")),
            "getSimilarSongs2",
            fixture!("getSimilarSongs2.json"),
        ),
        "getRandomSongs",
        fixture!("getRandomSongs.json"),
    );
    let s = source(mock);
    let t = Track {
        album_id: Some("4QZO6nBGty9odiq7pUok5n".into()),
        artist_id: Some("04HrSORpypcLGNUdQp37gn".into()),
        ..track("12CyVV6UsF1YXW0YbJQiRe")
    };
    let mix = block_on(s.instant_mix(&MixTarget::Track(t), 10)).unwrap();
    let ids: Vec<&str> = mix.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "12CyVV6UsF1YXW0YbJQiRe",
            "2xJwxz2WW63FHly9I6Yv8X",
            "53vQzAEzroawpZRiQeDSuG"
        ]
    );

    let genre = block_on(s.instant_mix(&MixTarget::Genre("Jazz".into()), 7)).unwrap();
    assert_eq!(genre.len(), 2);
    let q = query(&calls(&s, "getRandomSongs")[0]);
    assert_eq!((q["genre"].as_str(), q["size"].as_str()), ("Jazz", "7"));

    // An album without an artist id falls to its genre.
    let album = Album {
        genres: vec!["Pop".into()],
        ..Album::new("al", "Al")
    };
    block_on(s.instant_mix(&MixTarget::Album(album), 3)).unwrap();
    assert_eq!(query(&calls(&s, "getRandomSongs")[1])["genre"], "Pop");
}

// "Mix zu diesem Song": the song itself, then what the server finds similar to it.
#[test]
fn a_song_mix_asks_the_server_for_similar_songs_of_the_song_and_leads_with_it() {
    let similar = envelope(
        r#""similarSongs":{"song":[{"id":"s1","title":"One"},{"id":"seed","title":"Seed"},{"id":"s2","title":"Two"}]}"#,
    );
    let s = source(route(MockTransport::new(), "getSimilarSongs", &similar));
    let seed = Track {
        artist_id: Some("art".into()),
        ..track("seed")
    };
    let mix = block_on(s.similar_songs(&seed, 10)).unwrap();
    let ids: Vec<&str> = mix.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        ["seed", "s1", "s2"],
        "the seed once, in front, no doubles"
    );
    let asked = calls(&s, "getSimilarSongs");
    assert_eq!(asked.len(), 1);
    assert_eq!(query(&asked[0])["id"], "seed");
    assert_eq!(query(&asked[0])["count"], "10");
    assert!(
        calls(&s, "getSimilarSongs2").is_empty(),
        "the song's own answer was enough"
    );
    // The count cuts the list, the seed stays.
    assert_eq!(block_on(s.similar_songs(&seed, 2)).unwrap().len(), 2);
}

#[test]
fn a_song_mix_falls_back_to_the_artist_then_to_the_genre() {
    // Nothing similar to the song: its artist's similar songs.
    let s = source(route(
        route(
            MockTransport::new(),
            "getSimilarSongs2",
            fixture!("getSimilarSongs2.json"),
        ),
        "getSimilarSongs",
        &envelope(r#""similarSongs":{}"#),
    ));
    let seed = Track {
        artist_id: Some("04HrSORpypcLGNUdQp37gn".into()),
        ..track("seed")
    };
    let mix = block_on(s.similar_songs(&seed, 10)).unwrap();
    assert_eq!(mix.len(), 3);
    assert_eq!(mix[0].id, "seed");
    assert_eq!(
        query(&calls(&s, "getSimilarSongs2")[0])["id"],
        "04HrSORpypcLGNUdQp37gn"
    );

    // No artist id either: a random pick of the genre.
    let s = source(route(
        route(
            MockTransport::new(),
            "getRandomSongs",
            fixture!("getRandomSongs.json"),
        ),
        "getSimilarSongs",
        &envelope(r#""similarSongs":{}"#),
    ));
    let seed = Track {
        genre: Some("Jazz".into()),
        ..track("seed")
    };
    let mix = block_on(s.similar_songs(&seed, 5)).unwrap();
    assert_eq!(mix.len(), 3, "the seed and the two random songs");
    assert_eq!(mix[0].id, "seed");
    let q = query(&calls(&s, "getRandomSongs")[0]);
    assert_eq!((q["genre"].as_str(), q["size"].as_str()), ("Jazz", "5"));

    // Nothing at all: the seed alone, no error.
    let s = source(route(
        MockTransport::new(),
        "getSimilarSongs",
        &envelope(r#""similarSongs":{}"#),
    ));
    let mix = block_on(s.similar_songs(&track("seed"), 5)).unwrap();
    assert_eq!(mix.len(), 1);
}

#[test]
fn a_playlist_mix_uses_its_most_common_artist_else_shuffles_its_tracks() {
    let list = envelope(
        r#""playlist":{"id":"p","name":"P","entry":[{"id":"a","title":"A","artistId":"x"},{"id":"b","title":"B","artistId":"y"},{"id":"c","title":"C","artistId":"y"}]}"#,
    );
    let s = source(route(
        route(MockTransport::new(), "getPlaylist", &list),
        "getSimilarSongs2",
        &envelope(r#""similarSongs2":{}"#),
    ));
    let mix = block_on(s.instant_mix(&MixTarget::Playlist(Playlist::new("p", "P")), 10)).unwrap();
    assert_eq!(mix.len(), 3, "no similar tracks: its own tracks, shuffled");
    assert_eq!(query(&calls(&s, "getSimilarSongs2")[0])["id"], "y");
}

// ---------------------------------------------------------------- search, lyrics

#[test]
fn the_search_adds_playlists_from_the_own_list() {
    let s = source(route(
        route(MockTransport::new(), "search3", fixture!("search3.json")),
        "getPlaylists",
        fixture!("getPlaylists.json"),
    ));
    let found = block_on(s.search("NIGHT")).unwrap();
    assert_eq!(found.tracks.len(), 2);
    assert_eq!((found.albums.len(), found.artists.len()), (1, 1));
    let names: Vec<&str> = found.playlists.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Cassette · Night"]);
    let q = query(&calls(&s, "search3")[0]);
    assert_eq!(
        (
            q["artistCount"].as_str(),
            q["albumCount"].as_str(),
            q["songCount"].as_str()
        ),
        ("6", "12", "25")
    );
    // An empty term is the whole collection: no playlist matches it, none is asked.
    let all = block_on(s.search("")).unwrap();
    assert!(all.playlists.is_empty());
    assert_eq!(calls(&s, "getPlaylists").len(), 1);
}

// "Liedtext getaktet, mit Versatz — der Server kennt songLyrics"
#[test]
fn timed_lyrics_carry_the_offset() {
    let s = source(route(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("getOpenSubsonicExtensions.json"),
        ),
        "getLyricsBySongId",
        fixture!("getLyricsBySongId.json"),
    ));
    let mut t = track("x");
    t.title = "Nachtfahrt".into();
    t.artist = Some("Lina Brenner".into());
    let lyrics = block_on(s.lyrics(&t)).unwrap().expect("lyrics");
    assert!(lyrics.is_synced());
    // An offset of -100 means 0.1 s later.
    let times: Vec<Option<f64>> = lyrics.lines().iter().map(|l| l.time_secs).collect();
    assert_eq!(times, [Some(0.1), Some(4.3), Some(9.15), Some(13.9)]);
    // The current line follows the time: at 5 s the second.
    assert_eq!(lyrics.current_line(5.0, 0.0), Some(1));
}

// "Liedtext ungetaktet über songLyrics: synced false"
#[test]
fn untimed_lyrics_stay_untimed() {
    let answer = envelope(
        r#""lyricsList":{"structuredLyrics":[{"lang":"xxx","synced":false,"line":[{"value":"eins"},{"value":"zwei"},{"value":"drei"}]}]}"#,
    );
    let s = source(route(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("getOpenSubsonicExtensions.json"),
        ),
        "getLyricsBySongId",
        &answer,
    ));
    let lyrics = block_on(s.lyrics(&track("x"))).unwrap().expect("lyrics");
    assert!(!lyrics.is_synced());
    assert_eq!(lyrics.lines().len(), 3);
}

#[test]
fn without_song_lyrics_the_old_call_by_artist_and_title_is_used() {
    let mut t = track("x");
    t.title = "Nachtfahrt".into();
    t.artist = Some("Lina Brenner".into());
    // The server lists no extensions: straight to getLyrics.
    let s = source(route(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("fehler70.json"),
        ),
        "getLyrics",
        fixture!("getLyrics.json"),
    ));
    let lyrics = block_on(s.lyrics(&t)).unwrap().expect("lyrics");
    assert!(
        lyrics
            .lines()
            .iter()
            .any(|l| l.text.starts_with("Die Stadt geht aus"))
    );
    assert_eq!(endpoints(&s), ["getOpenSubsonicExtensions", "getLyrics"]);
    let q = query(&calls(&s, "getLyrics")[0]);
    assert_eq!(
        (q["artist"].as_str(), q["title"].as_str()),
        ("Lina Brenner", "Nachtfahrt")
    );
    // No artist: nothing to ask.
    assert_eq!(block_on(s.lyrics(&track("y"))).unwrap(), None);
}

#[test]
fn no_lyrics_is_none_and_no_error() {
    let mut t = track("x");
    t.artist = Some("A".into());
    let empty = source(route(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("fehler70.json"),
        ),
        "getLyrics",
        fixture!("getLyrics_leer.json"),
    ));
    assert_eq!(block_on(empty.lyrics(&t)).unwrap(), None);
    let missing = source(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("fehler70.json"),
        )
        .route("getLyrics.view", 404, ""),
    );
    assert_eq!(block_on(missing.lyrics(&t)).unwrap(), None);
    let not_found = source(route(
        route(
            MockTransport::new(),
            "getOpenSubsonicExtensions",
            fixture!("fehler70.json"),
        ),
        "getLyrics",
        fixture!("fehler70.json"),
    ));
    assert_eq!(block_on(not_found.lyrics(&t)).unwrap(), None);
}

// ---------------------------------------------------------------- hearts and playlists

// "120 Lieder: drei Aufrufe von star, ohne Aufruf nichts"
#[test]
fn many_hearts_go_in_bundles_of_fifty() {
    let s = source(route(
        route(MockTransport::new(), "star", fixture!("ping.json")),
        "unstar",
        fixture!("ping.json"),
    ));
    let ids: Vec<String> = (1..=120).map(|n| format!("l{n}")).collect();
    block_on(s.set_favourites(&ids, true)).unwrap();
    block_on(s.set_favourites(&[], false)).unwrap();
    block_on(s.set_favourites(&["l1".into(), "l2".into()], false)).unwrap();
    assert_eq!(endpoints(&s), ["star", "star", "star", "unstar"]);
    let sizes: Vec<usize> = requests(&s).iter().map(|r| all(r, "id").len()).collect();
    assert_eq!(sizes, [50, 50, 20, 2]);
}

#[test]
fn a_single_heart_names_what_it_is_for() {
    let s = source(route(
        route(MockTransport::new(), "star", fixture!("ping.json")),
        "unstar",
        fixture!("ping.json"),
    ));
    block_on(s.set_favourite(&FavouriteTarget::Track("t".into()), true)).unwrap();
    block_on(s.set_favourite(&FavouriteTarget::Album("al".into()), true)).unwrap();
    block_on(s.set_favourite(&FavouriteTarget::Artist("ar".into()), false)).unwrap();
    let r = requests(&s);
    assert_eq!(
        (endpoint(&r[0]), query(&r[0])["id"].clone()),
        ("star".into(), "t".into())
    );
    assert_eq!(query(&r[1])["albumId"], "al");
    assert_eq!(
        (endpoint(&r[2]), query(&r[2])["artistId"].clone()),
        ("unstar".into(), "ar".into())
    );
}

/// A server that holds the playlist "p" with these songs and takes every change.
fn playlist_server(songs: &[&str]) -> Source {
    let entries: Vec<String> = songs
        .iter()
        .map(|id| format!(r#"{{"id":"{id}","title":"Lied {id}"}}"#))
        .collect();
    let held = envelope(&format!(
        r#""playlist":{{"id":"p","name":"P","songCount":{},"entry":[{}]}}"#,
        songs.len(),
        entries.join(",")
    ));
    source(route(
        route(
            route(MockTransport::new(), "getPlaylist", &held),
            "createPlaylist",
            fixture!("getPlaylist.json"),
        ),
        "updatePlaylist",
        fixture!("ping.json"),
    ))
}

#[test]
fn a_playlist_changed_elsewhere_meanwhile_is_not_written_over() {
    let before = PlaylistDetail::with_positions(
        Playlist::new("p", "P"),
        vec![track("a"), track("b"), track("c")],
    );
    // A song more, a song less, another order.
    for now in [&["a", "b", "c", "d"][..], &["a", "c"], &["b", "a", "c"]] {
        let s = playlist_server(now);
        let moved = block_on(s.move_in_playlist("p", 2, 0, &before)).unwrap_err();
        let removed = block_on(s.remove_from_playlist("p", &[1], &before)).unwrap_err();
        assert!(moved.is_playlist_changed() && removed.is_playlist_changed());
        assert_eq!(endpoints(&s), ["getPlaylist", "getPlaylist"], "{now:?}");
    }
}

// "Subsonic: Verschieben schreibt die ganze Folge neu, Entfernen nach Stelle"
#[test]
fn moving_rewrites_the_whole_order_and_removing_goes_by_position_descending() {
    let s = playlist_server(&["a", "b", "c"]);
    let before = PlaylistDetail::with_positions(
        Playlist::new("p", "P"),
        vec![track("a"), track("b"), track("c")],
    );
    block_on(s.move_in_playlist("p", 2, 0, &before)).unwrap();
    block_on(s.remove_from_playlist("p", &[0, 2, 0], &before)).unwrap();
    // The playlist is read right before each change.
    assert_eq!(
        endpoints(&s),
        [
            "getPlaylist",
            "createPlaylist",
            "getPlaylist",
            "updatePlaylist"
        ]
    );
    let r = requests(&s);
    assert_eq!(query(&r[1])["playlistId"], "p");
    assert_eq!(all(&r[1], "songId"), ["c", "a", "b"]);
    assert_eq!(all(&r[3], "songIndexToRemove"), ["2", "0"]);
}

#[test]
fn adding_and_creating_use_bundles_of_fifty() {
    let tracks: Vec<Track> = (1..=120).map(|n| track(&format!("t{n}"))).collect();
    let s = source(route(
        route(
            MockTransport::new(),
            "updatePlaylist",
            fixture!("ping.json"),
        ),
        "createPlaylist",
        fixture!("getPlaylist.json"),
    ));
    block_on(s.append_to_playlist("p", &tracks)).unwrap();
    let sizes: Vec<usize> = calls(&s, "updatePlaylist")
        .iter()
        .map(|r| all(r, "songIdToAdd").len())
        .collect();
    assert_eq!(sizes, [50, 50, 20]);
    assert_eq!(query(&calls(&s, "updatePlaylist")[0])["playlistId"], "p");

    let created = block_on(s.create_playlist("Sommer", &tracks[..60])).unwrap();
    assert_eq!(created.id, "0NYKm1AySipSUAG3ysi6ap");
    assert_eq!(created.track_count, Some(60));
    let create = &calls(&s, "createPlaylist")[0];
    assert_eq!(all(create, "songId").len(), 50);
    assert_eq!(query(create)["name"], "Sommer");
    assert_eq!(calls(&s, "updatePlaylist").len(), 4, "the other ten follow");
}

#[test]
fn an_older_server_answers_ok_and_the_playlist_is_found_by_name() {
    let s = source(route(
        route(
            MockTransport::new(),
            "createPlaylist",
            fixture!("ping.json"),
        ),
        "getPlaylists",
        fixture!("getPlaylists.json"),
    ));
    let created = block_on(s.create_playlist("Cassette · Night", &[track("a")])).unwrap();
    assert_eq!(created.id, "79OJTXhvlNP5EvPVm0yxKY");
    let nothing = block_on(s.create_playlist("Gibt es nicht", &[]));
    assert!(matches!(nothing, Err(MusicError::Server { code: 70, .. })));
}

#[test]
fn renaming_and_deleting_a_playlist() {
    let s = source(route(
        route(
            MockTransport::new(),
            "updatePlaylist",
            fixture!("ping.json"),
        ),
        "deletePlaylist",
        fixture!("ping.json"),
    ));
    block_on(s.rename_playlist("p", "Neu")).unwrap();
    block_on(s.delete_playlist("p")).unwrap();
    let r = requests(&s);
    assert_eq!(
        (
            query(&r[0])["playlistId"].as_str(),
            query(&r[0])["name"].as_str()
        ),
        ("p", "Neu")
    );
    assert_eq!(
        (endpoint(&r[1]), query(&r[1])["id"].clone()),
        ("deletePlaylist".into(), "p".into())
    );
}

// ---------------------------------------------------------------- playback

// "Abspielweg: roh oder MP3, mit Medientyp"
#[test]
fn the_play_route_is_raw_or_mp3_with_a_media_type() {
    let s = source(MockTransport::new());
    let mp3 = Track {
        format: Some(AudioFormat {
            codec: Some("mp3".into()),
            container: Some("mp3".into()),
            mime: Some("audio/mpeg".into()),
            ..AudioFormat::default()
        }),
        ..track("a")
    };
    let direct = s.play_route(&mp3, "s", None).unwrap();
    assert_eq!(direct.kind, PlayKind::Direct);
    assert!(direct.address.contains("format=raw"));
    assert_eq!(direct.mime.as_deref(), Some("audio/mpeg"));
    assert_eq!(direct.session, None);
    let ogg = Track {
        format: Some(AudioFormat {
            codec: Some("wmav2".into()),
            container: Some("wma".into()),
            ..AudioFormat::default()
        }),
        ..track("b")
    };
    let converted = s.play_route(&ogg, "s", None).unwrap();
    assert_eq!(converted.kind, PlayKind::Transcoded);
    assert!(converted.address.contains("format=mp3"));
    assert!(converted.address.contains("maxBitRate=320"));
    assert!(converted.address.contains("estimateContentLength=true"));
    assert_eq!(converted.mime.as_deref(), Some("audio/mpeg"));
    assert_eq!(
        converted.transcode.as_ref().map(|t| t.bitrate_kbps),
        Some(320)
    );
    let download = s.download_route(&mp3, None).unwrap();
    assert!(download.address.contains("/rest/download.view"));
    assert_eq!(download.kind, PlayKind::Direct);
    assert!(
        s.download_route(&ogg, None)
            .unwrap()
            .address
            .contains("stream.view")
    );
}

// "Jellyfin und Subsonic tragen die Grenze in die Adresse"
#[test]
fn the_network_limit_goes_into_the_address() {
    let s = source(MockTransport::new());
    let lossless = Track {
        format: Some(flac()),
        ..track("a")
    };
    let route = s.play_route(&lossless, "s", Some(192)).unwrap();
    assert_eq!(route.kind, PlayKind::Transcoded);
    assert!(route.address.contains("maxBitRate=192"));
    assert_eq!(route.transcode.as_ref().map(|t| t.bitrate_kbps), Some(192));
    assert_eq!(
        s.play_route(&lossless, "s", None).unwrap().kind,
        PlayKind::Direct
    );
    // Downloading does not follow the network: the original, or what the user chose for downloads.
    assert_eq!(
        s.download_route(&lossless, None).unwrap().kind,
        PlayKind::Direct
    );
    for kbps in [320, 256, 192, 128] {
        for route in [
            s.play_route(&lossless, "s", Some(kbps)).unwrap(),
            s.download_route(&lossless, Some(kbps)).unwrap(),
        ] {
            assert_eq!(route.kind, PlayKind::Transcoded);
            assert!(route.address.contains(&format!("maxBitRate={kbps}")));
        }
    }
    // An unknown rate under a limit: rather convert than spend the data.
    let unknown = Track {
        format: Some(AudioFormat {
            codec: Some("mp3".into()),
            container: Some("mp3".into()),
            ..AudioFormat::default()
        }),
        ..track("b")
    };
    let route = s.play_route(&unknown, "s", Some(128)).unwrap();
    assert_eq!(route.transcode.as_ref().map(|t| t.bitrate_kbps), Some(128));
}

// "Subsonic ohne Endung: am Format oder Medientyp erkannt": the raw route has no extension
#[test]
fn a_direct_flac_route_has_no_extension_but_a_media_type() {
    let s = source(MockTransport::new());
    let t = Track {
        format: Some(flac()),
        ..track("a")
    };
    let route = s.play_route(&t, "s", None).unwrap();
    assert_eq!(route.mime.as_deref(), Some("audio/flac"));
    assert!(route.address.contains("/rest/stream.view?"));
}

#[test]
fn covers_are_asked_in_the_five_sizes() {
    let s = source(MockTransport::new());
    let cover = ImageRef::new("al-1");
    for (edge, size) in [
        (100, "120"),
        (300, "300"),
        (450, "600"),
        (900, "1000"),
        (5000, "1200"),
    ] {
        let url = s.image_url(&cover, edge).unwrap();
        assert!(url.contains("/rest/getCoverArt.view?"), "{url}");
        assert!(url.contains(&format!("size={size}")), "{url} for {edge}");
        assert!(url.contains("id=al-1"));
    }
    assert_eq!(s.image_url(&cover, 300), s.hero_image_url(&cover, 300));
    let avatar = s.profile_image_url(64).unwrap();
    assert!(avatar.contains("getAvatar.view") && avatar.contains("username=demo"));
}

// "Subsonic: der Nachtrag scrobbelt mit Zeitpunkt, ein Fehler kommt an"
#[test]
fn a_late_scrobble_carries_the_time_and_an_error_arrives() {
    let s = source(route(
        MockTransport::new(),
        "scrobble",
        fixture!("ping.json"),
    ));
    block_on(s.scrobble(&track("x"), 1_000_000, true)).unwrap();
    let q = query(&calls(&s, "scrobble")[0]);
    assert_eq!(
        (
            q["id"].as_str(),
            q["time"].as_str(),
            q["submission"].as_str()
        ),
        ("x", "1000000", "true")
    );
    let offline = source(
        MockTransport::new().route_error("scrobble.view", ErrorKind::Network { code: -1009 }),
    );
    let error = block_on(offline.scrobble(&track("y"), 5, true)).unwrap_err();
    assert!(matches!(error, MusicError::Net(_)));
}

#[test]
fn a_report_scrobbles_at_the_start_and_when_heard_and_nothing_else() {
    let s = source(route(
        MockTransport::new(),
        "scrobble",
        fixture!("ping.json"),
    ));
    let state = PlaybackState::new(track("x"), 0.0, false, PlayKind::Direct);
    block_on(s.report(PlayReport::Started(state.clone())));
    block_on(s.report(PlayReport::Progress(state.clone())));
    block_on(s.report(PlayReport::Heard {
        track: track("x"),
        started: 42_000,
    }));
    block_on(s.report(PlayReport::Stopped(state)));
    let r = calls(&s, "scrobble");
    assert_eq!(r.len(), 2);
    let start = query(&r[0]);
    assert_eq!(start["submission"], "false");
    assert!(!start.contains_key("time"));
    let heard = query(&r[1]);
    assert_eq!(
        (heard["submission"].as_str(), heard["time"].as_str()),
        ("true", "42000")
    );
    assert_eq!(endpoints(&s).len(), 2);
}

#[test]
fn replay_gain_becomes_the_loudness_of_the_track() {
    let answer = envelope(
        r#""album":{"id":"a","name":"A","song":[{"id":"s","title":"S","replayGain":{"trackGain":-6.5,"albumGain":-7.0,"trackPeak":0.98}},{"id":"t","title":"T","replayGain":{}}]}"#,
    );
    let s = source(route(MockTransport::new(), "getAlbum", &answer));
    let detail = block_on(s.album("a")).unwrap();
    let gains = detail.tracks[0].gains.expect("gains");
    assert_eq!(
        (gains.track, gains.album, gains.track_peak),
        (Some(-6.5), Some(-7.0), Some(0.98))
    );
    assert_eq!(detail.tracks[1].gains, None);
}

#[test]
fn the_fallback_gain_is_only_used_for_a_track_without_any_measured_gain() {
    let answer = envelope(
        r#""album":{"id":"a","name":"A","song":[{"id":"s","title":"S","replayGain":{"fallbackGain":-4.0}},{"id":"t","title":"T","replayGain":{"trackGain":-6.5,"fallbackGain":-4.0}},{"id":"u","title":"U","replayGain":{"albumGain":-7.0,"fallbackGain":-4.0}}]}"#,
    );
    let s = source(route(MockTransport::new(), "getAlbum", &answer));
    let detail = block_on(s.album("a")).unwrap();
    let track = |i: usize| detail.tracks[i].gains.expect("gains").track;
    assert_eq!(track(0), Some(-4.0));
    assert_eq!(track(1), Some(-6.5));
    assert_eq!(track(2), None, "the album gain serves it");
}

// ---------------------------------------------------------------- the saved queue

#[test]
fn the_saved_queue_is_read_in_our_terms() {
    let s = source(route(
        MockTransport::new(),
        "getPlayQueue",
        fixture!("getPlayQueue.json"),
    ));
    let queue = block_on(s.server_queue()).unwrap().expect("queue");
    assert_eq!(queue.tracks.len(), 2);
    assert_eq!(queue.current.as_deref(), Some("3fBzYpG1Mx8Tn2AqWcLd0e"));
    assert_eq!(queue.position_ms, 73_500);
    assert_eq!(queue.changed_by.as_deref(), Some("Feishin"));
    assert_eq!(queue.user.as_deref(), Some("demo"));
    assert!(queue.changed.is_some());
    let empty = source(route(
        MockTransport::new(),
        "getPlayQueue",
        fixture!("getPlayQueue_leer.json"),
    ));
    assert_eq!(block_on(empty.server_queue()).unwrap(), None);
}

#[test]
fn now_playing_is_read_in_our_terms() {
    let s = source(route(
        MockTransport::new(),
        "getNowPlaying",
        fixture!("getNowPlaying.json"),
    ));
    let all = block_on(s.now_playing()).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].track.title, "Owl Farm");
    assert_eq!(all[0].user.as_deref(), Some("demo"));
    assert_eq!(all[0].client.as_deref(), Some("Feishin"));
    assert_eq!(
        (all[0].client_id.as_deref(), all[0].minutes_ago),
        (Some("7"), 2)
    );
}

#[test]
fn a_current_track_that_is_not_in_the_list_means_the_first() {
    let answer = envelope(
        r#""playQueue":{"entry":[{"id":"a","title":"A"},{"id":"b","title":"B"}],"current":"gone","position":5000}"#,
    );
    let s = source(route(MockTransport::new(), "getPlayQueue", &answer));
    let queue = block_on(s.server_queue()).unwrap().expect("queue");
    assert_eq!(queue.current.as_deref(), Some("a"));
}

#[test]
fn saving_keeps_at_most_200_ids_around_the_current_track() {
    let s = source(route(
        MockTransport::new(),
        "savePlayQueue",
        fixture!("savePlayQueue.json"),
    ));
    let ids: Vec<String> = (0..250).map(|n| format!("id_{n}")).collect();
    block_on(s.save_server_queue(&ids, Some("id_230"), 12_345)).unwrap();
    let first = &calls(&s, "savePlayQueue")[0];
    let sent = all(first, "id");
    assert_eq!(sent.len(), 200);
    assert_eq!((sent[0].as_str(), sent[199].as_str()), ("id_50", "id_249"));
    let q = query(first);
    assert_eq!(
        (q["current"].as_str(), q["position"].as_str()),
        ("id_230", "12345")
    );
    // Without a current track: no place either.
    block_on(s.save_server_queue(&ids[..3], None, 9)).unwrap();
    let second = query(&calls(&s, "savePlayQueue")[1]);
    assert!(!second.contains_key("current") && !second.contains_key("position"));
}

#[test]
fn a_failed_call_reports_the_servers_error() {
    let s = source(route(
        MockTransport::new(),
        "getAlbum",
        fixture!("fehler70.json"),
    ));
    let error = block_on(s.album("x")).unwrap_err();
    assert!(
        matches!(error, MusicError::Server { code: 70, .. }),
        "{error}"
    );
}

#[test]
fn a_playlist_that_answers_without_its_songs_keeps_the_count_of_the_server() {
    let s = source(route(
        MockTransport::new(),
        "getPlaylist",
        r#"{"subsonic-response":{"status":"ok","version":"1.16.1","playlist":{"id":"p1","name":"Sommer","songCount":3}}}"#,
    ));
    let detail = block_on(s.playlist("p1")).unwrap();
    assert!(detail.tracks.is_empty());
    assert_eq!(
        detail.playlist.track_count,
        Some(3),
        "not an empty playlist"
    );
}

#[test]
fn a_playlist_with_fewer_songs_than_counted_keeps_the_count_of_the_server() {
    let s = source(route(
        MockTransport::new(),
        "getPlaylist",
        r#"{"subsonic-response":{"status":"ok","version":"1.16.1","playlist":{"id":"p1","name":"Sommer","songCount":3,"entry":[{"id":"t1","title":"a"}]}}}"#,
    ));
    let detail = block_on(s.playlist("p1")).unwrap();
    assert_eq!(detail.tracks.len(), 1);
    assert_eq!(detail.playlist.track_count, Some(3));
}

/// "J-Pop" also stands in "Holiday, J-Pop": both server names are asked for, one request each.
#[test]
fn a_genre_mix_asks_for_every_server_name_that_holds_the_genre() {
    let genres = envelope(
        r#""genres":{"genre":[{"value":"Holiday, J-Pop","songCount":3,"albumCount":1},{"value":"J-Pop","songCount":20,"albumCount":2},{"value":"R&B/Soul","songCount":4,"albumCount":1}]}"#,
    );
    let s = source(route(
        route(MockTransport::new(), "getGenres", &genres),
        "getRandomSongs",
        fixture!("getRandomSongs.json"),
    ));
    let list = block_on(s.genres()).unwrap();
    let seen: Vec<(&str, Option<u32>)> = list
        .iter()
        .map(|g| (g.name.as_str(), g.album_count))
        .collect();
    assert_eq!(
        seen,
        [
            ("Holiday", Some(1)),
            ("J-Pop", Some(3)),
            ("R&B/Soul", Some(1))
        ]
    );

    let mix = block_on(swiftly_music::genre_mix::genre_mix(&s, "J-Pop", 7)).unwrap();
    assert_eq!(mix.len(), 2, "both answers hold the same two songs");
    let asked: Vec<String> = calls(&s, "getRandomSongs")
        .iter()
        .map(|r| query(r)["genre"].clone())
        .collect();
    assert_eq!(asked, ["Holiday, J-Pop", "J-Pop"]);

    // The fallback of an album without an artist id goes the same way.
    let album = Album {
        genres: vec!["Holiday".into()],
        ..Album::new("al", "Al")
    };
    block_on(s.instant_mix(&MixTarget::Album(album), 3)).unwrap();
    assert_eq!(
        query(&calls(&s, "getRandomSongs")[2])["genre"],
        "Holiday, J-Pop"
    );
}
