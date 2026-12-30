//! Decoding of every model through the endpoint that returns it, from Navidrome-shaped fixtures,
//! plus the lenient cases and the error envelope.
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::{client, fixture, mock, query};
use futures_executor::block_on;
use swiftly_net::{HttpResponse, MockTransport};
use swiftly_subsonic::{
    Album, AlbumList, Extension, RandomSongsQuery, SearchQuery, Song, SubsonicError, Timestamp,
    has_extension,
};

fn ts(text: &str) -> Timestamp {
    Timestamp::parse(text).expect(text)
}

#[test]
fn artists_all_groups_in_one_list_with_star_as_date() {
    let c = client(mock());
    let artists = block_on(c.artists()).expect("artists");
    let names: Vec<&str> = artists.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["2 Mello", "Back On Earth", "Binaerpilot"]);
    assert!(artists[0].starred.is_some());
    assert_eq!(artists[1].album_count, Some(3));
    assert!(
        artists[1]
            .cover_art
            .as_deref()
            .is_some_and(|c| c.starts_with("ar-"))
    );
    let grouped = block_on(c.artists_by_index()).expect("grouped");
    assert!(!grouped.index.is_empty());
}

#[test]
fn artists_with_ids_as_numbers_numbers_as_text_and_one_entry_as_object() {
    let c = client(MockTransport::new().route(
        "getArtists.view",
        200,
        &fixture("getArtists_zahlen.json"),
    ));
    let artists = block_on(c.artists()).expect("artists");
    let ids: Vec<&str> = artists.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        ids,
        ["123", "b1"],
        "the entry without an id drops out, the lone object is a list"
    );
    assert_eq!(artists[0].album_count, Some(3));
    assert_eq!(
        artists[0].starred,
        Some(ts("2013-11-02T12:30:00Z")),
        "no zone means UTC"
    );
}

#[test]
fn artist_with_albums() {
    let c = client(mock());
    let found = block_on(c.artist("04HrSORpypcLGNUdQp37gn")).expect("artist");
    assert_eq!(found.artist.name, "Back On Earth");
    assert_eq!(found.albums.len(), 2);
    assert!(
        found
            .albums
            .iter()
            .all(|a| a.artist_id.as_deref() == Some("04HrSORpypcLGNUdQp37gn"))
    );
    assert_eq!(
        query(&c.transport().requests()[0])["id"],
        "04HrSORpypcLGNUdQp37gn"
    );
}

#[test]
fn album_list_counts_dates_and_request_values() {
    let c = client(mock());
    let albums = block_on(c.album_list(&AlbumList::Newest, 2, 0)).expect("albums");
    assert_eq!(albums.len(), 2);
    let first = &albums[0];
    assert_eq!(first.song_count, Some(11));
    assert_eq!(first.duration, Some(2954));
    assert_eq!(first.year, Some(2013));
    assert_eq!(first.is_compilation, Some(true));
    assert_eq!(first.artist_line().as_deref(), Some("Various Artists"));
    let created = first.created.expect("created");
    assert_eq!(created.nanos, 315_688_846, "nanoseconds survive");
    let q = query(&c.transport().requests()[0]);
    assert_eq!(
        (q["type"].as_str(), q["size"].as_str(), q["offset"].as_str()),
        ("newest", "2", "0")
    );
}

#[test]
fn album_list_kinds_and_clamps() {
    let c = client(mock());
    block_on(c.album_list(&AlbumList::ByYear { from: 2030, to: 0 }, 9999, 40)).expect("by year");
    block_on(c.album_list(&AlbumList::ByGenre("Synth Pop".into()), 0, 0)).expect("by genre");
    let requests = c.transport().requests();
    let year = query(&requests[0]);
    assert_eq!(year["type"], "byYear");
    assert_eq!(
        (year["fromYear"].as_str(), year["toYear"].as_str()),
        ("2030", "0")
    );
    assert_eq!(
        (year["size"].as_str(), year["offset"].as_str()),
        ("500", "40"),
        "page is clamped"
    );
    let genre = query(&requests[1]);
    assert_eq!(
        (
            genre["type"].as_str(),
            genre["genre"].as_str(),
            genre["size"].as_str()
        ),
        ("byGenre", "Synth Pop", "1")
    );
    for (kind, name) in [
        (AlbumList::Recent, "recent"),
        (AlbumList::Frequent, "frequent"),
        (AlbumList::Random, "random"),
        (AlbumList::Starred, "starred"),
        (AlbumList::ByName, "alphabeticalByName"),
        (AlbumList::ByArtist, "alphabeticalByArtist"),
        (AlbumList::Highest, "highest"),
    ] {
        block_on(c.album_list(&kind, 5, 0)).expect("list");
        let last = c.transport().last_request().expect("request");
        assert_eq!(query(&last)["type"], name);
    }
}

#[test]
fn album_with_songs_depth_zero_means_unknown() {
    let c = client(mock());
    let album = block_on(c.album("4QZO6nBGty9odiq7pUok5n")).expect("album");
    assert_eq!(album.name, "Love (All I Was Able To Say)");
    assert_eq!(album.songs.len(), 2);
    let song = &album.songs[0];
    assert_eq!(song.title, "Love");
    assert_eq!(song.suffix.as_deref(), Some("mp3"));
    assert_eq!(song.content_type.as_deref(), Some("audio/mpeg"));
    assert_eq!(song.sampling_rate, Some(44100));
    assert_eq!(
        song.bit_depth, None,
        "Navidrome writes 0 for what it does not know"
    );
    assert_eq!(song.bit_rate, Some(188));
    assert_eq!(song.duration, Some(189));
    assert_eq!(song.track, Some(1));
    assert_eq!(song.album_id.as_deref(), Some("4QZO6nBGty9odiq7pUok5n"));
}

#[test]
fn album_that_does_not_exist_reports_70() {
    let c = client(MockTransport::new().route("getAlbum.view", 200, &fixture("fehler70.json")));
    let error = block_on(c.album("nope")).expect_err("error");
    assert!(error.is_not_found(), "{error:?}");
    // The server may also send an `ok` without an album: that is 70 as well.
    let c = client(MockTransport::new().fallback(HttpResponse::new(200, fixture("ping.json"))));
    assert!(block_on(c.album("x")).expect_err("error").is_not_found());
    assert!(block_on(c.artist("x")).expect_err("error").is_not_found());
    assert!(block_on(c.playlist("x")).expect_err("error").is_not_found());
}

#[test]
fn playlists_and_one_playlist() {
    let c = client(mock());
    let list = block_on(c.playlists()).expect("playlists");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].song_count, Some(11));
    assert_eq!(list[1].is_public, Some(true));
    let one = block_on(c.playlist("pl-1")).expect("playlist");
    assert_eq!(one.name, "Ashlizzlle");
    assert_eq!(one.songs.len(), 2);
}

#[test]
fn search_splits_artists_albums_songs() {
    let c = client(mock());
    let mut search = SearchQuery::new("back");
    search.artist_count = 2;
    search.album_count = 2;
    search.song_count = 2;
    let found = block_on(c.search(&search)).expect("search");
    assert_eq!(
        (found.artists.len(), found.albums.len(), found.songs.len()),
        (1, 1, 2)
    );
    let q = query(&c.transport().requests()[0]);
    assert_eq!(
        (q["query"].as_str(), q["artistCount"].as_str()),
        ("back", "2")
    );
}

#[test]
fn empty_search_pages_through_offsets() {
    let c = client(mock());
    let mut search = SearchQuery::new("");
    (
        search.artist_count,
        search.album_count,
        search.song_count,
        search.song_offset,
    ) = (0, 0, 100, 200);
    block_on(c.search(&search)).expect("search");
    let q = query(&c.transport().requests()[0]);
    assert_eq!(q["query"], "");
    assert_eq!(q["songOffset"], "200");
    assert!(!q.contains_key("albumOffset") && !q.contains_key("artistOffset"));
}

#[test]
fn random_similar_and_top_songs() {
    let c = client(mock());
    assert_eq!(
        block_on(c.random_songs(&RandomSongsQuery {
            count: 2,
            ..Default::default()
        }))
        .expect("random")
        .len(),
        2
    );
    assert_eq!(
        block_on(c.similar_songs("04HrSORpypcLGNUdQp37gn", 20))
            .expect("similar")
            .len(),
        2
    );
    assert!(
        block_on(c.top_songs("Back On Earth", 20))
            .expect("top")
            .is_empty(),
        "an empty container"
    );
    let requests = c.transport().requests();
    assert_eq!(query(&requests[1])["id"], "04HrSORpypcLGNUdQp37gn");
    assert_eq!(query(&requests[2])["artist"], "Back On Earth");
    let q = RandomSongsQuery {
        count: 600,
        genre: Some("Rock".into()),
        from_year: Some(1990),
        to_year: Some(1999),
    };
    block_on(c.random_songs(&q)).expect("random");
    let last = query(&c.transport().last_request().expect("request"));
    assert_eq!(
        (
            last["size"].as_str(),
            last["genre"].as_str(),
            last["fromYear"].as_str(),
            last["toYear"].as_str()
        ),
        ("500", "Rock", "1990", "1999")
    );
}

#[test]
fn starred_with_release_types_and_hi_res() {
    let c = client(mock());
    let starred = block_on(c.starred()).expect("starred");
    let artist_ids: Vec<&str> = starred.artists.iter().map(|a| a.id.as_str()).collect();
    let album_ids: Vec<&str> = starred.albums.iter().map(|a| a.id.as_str()).collect();
    assert_eq!((artist_ids, album_ids), (vec!["ar1"], vec!["al1", "al2"]));
    assert_eq!(starred.albums[1].release_types, ["EP"]);
    let song = &starred.songs[0];
    assert_eq!(
        (song.bit_depth, song.sampling_rate),
        (Some(24), Some(96000))
    );
    assert!(song.starred.is_some());
}

#[test]
fn structured_lyrics_synced_with_offset_and_unsynced() {
    let c = client(mock());
    let lyrics = block_on(c.lyrics_by_song_id("l1")).expect("lyrics");
    assert_eq!(lyrics.len(), 2);
    let synced = &lyrics[0];
    assert!(synced.synced);
    assert_eq!((synced.offset, synced.lang.as_deref()), (-100, Some("deu")));
    let starts: Vec<Option<i64>> = synced.lines.iter().map(|l| l.start).collect();
    assert_eq!(starts, [Some(0), Some(4200), Some(9050), Some(13800)]);
    assert_eq!(
        synced.lines[2].value,
        "Halt nicht an, die Straße kennt den Weg"
    );
    assert_eq!(synced.display_title.as_deref(), Some("Nachtfahrt"));
    let plain = &lyrics[1];
    assert!(!plain.synced && plain.lines.iter().all(|l| l.start.is_none()));
}

#[test]
fn legacy_lyrics_and_empty_ones() {
    let c = client(mock());
    let text = block_on(c.lyrics("Lina Brenner", "Nachtfahrt"))
        .expect("lyrics")
        .expect("some");
    assert_eq!(text.value.split('\n').count(), 4);
    assert_eq!(text.artist.as_deref(), Some("Lina Brenner"));
    let empty = client(
        MockTransport::new()
            .route(
                "getLyricsBySongId.view",
                200,
                &fixture("getLyricsBySongId_leer.json"),
            )
            .route("getLyrics.view", 200, &fixture("getLyrics_leer.json")),
    );
    assert!(
        block_on(empty.lyrics_by_song_id("x"))
            .expect("lyrics")
            .is_empty()
    );
    assert!(block_on(empty.lyrics("a", "b")).expect("lyrics").is_none());
}

#[test]
fn extensions_and_a_server_without_them() {
    let c = client(mock());
    let list = block_on(c.extensions()).expect("extensions");
    assert!(
        list.iter()
            .any(|e| e.name == Extension::SONG_LYRICS && e.versions.contains(&1))
    );
    assert!(has_extension(&list, "songLyrics") && !has_extension(&list, "apiKeyAuthentication"));
    for answer in [
        (200, fixture("fehler70.json")),
        (404, "not found".to_owned()),
    ] {
        let none = client(MockTransport::new().route(
            "getOpenSubsonicExtensions.view",
            answer.0,
            &answer.1,
        ));
        assert!(block_on(none.extensions()).expect("empty list").is_empty());
    }
}

#[test]
fn music_folders_with_numeric_ids() {
    let c = client(mock());
    let folders = block_on(c.music_folders()).expect("folders");
    let ids: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!((ids, names), (vec!["1", "2"], vec!["Musik", "Hörspiele"]));
}

#[test]
fn now_playing_lists_each_client_and_empty_is_no_error() {
    let c = client(mock());
    let all = block_on(c.now_playing()).expect("now playing");
    let seen: Vec<(&str, Option<&str>, Option<&str>, i64)> = all
        .iter()
        .map(|e| {
            (
                e.song.title.as_str(),
                e.username.as_deref(),
                e.player_name.as_deref(),
                e.minutes_ago,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("Owl Farm", Some("demo"), Some("Feishin"), 2),
            ("Drift", Some("other"), Some("Symfonium"), 0)
        ]
    );
    assert_eq!(all[0].player_id.as_deref(), Some("7"));
    let none = client(MockTransport::new().route(
        "getNowPlaying.view",
        200,
        &fixture("getNowPlaying_leer.json"),
    ));
    assert!(block_on(none.now_playing()).expect("no error").is_empty());
}

#[test]
fn play_queue_read_and_empty() {
    let c = client(mock());
    let queue = block_on(c.play_queue()).expect("queue").expect("some");
    let ids: Vec<&str> = queue.songs.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["0eAAnXekI5EhEZaTc7fEwe", "3fBzYpG1Mx8Tn2AqWcLd0e"]);
    assert_eq!(queue.current.as_deref(), Some("3fBzYpG1Mx8Tn2AqWcLd0e"));
    assert_eq!(queue.position, 73_500);
    assert_eq!(queue.changed_by.as_deref(), Some("Feishin"));
    assert_eq!(queue.username.as_deref(), Some("demo"));
    assert_eq!(queue.changed, Some(ts("2026-09-24T09:12:03.52Z")));
    let none = client(MockTransport::new().route(
        "getPlayQueue.view",
        200,
        &fixture("getPlayQueue_leer.json"),
    ));
    assert!(block_on(none.play_queue()).expect("no error").is_none());
}

#[test]
fn server_info_names() {
    let c = client(mock());
    let info = block_on(c.ping()).expect("ping");
    assert!(info.open_subsonic);
    assert_eq!(info.display_name(), "Navidrome 0.64.0");
    assert_eq!(info.server_type.as_deref(), Some("navidrome"));
    let old = client(MockTransport::new().route("ping.view", 200, &fixture("ping_subsonic.json")));
    let info = block_on(old.ping()).expect("ping");
    assert!(!info.open_subsonic);
    assert_eq!(info.display_name(), "Subsonic 1.16.1");
}

// ---- lenient decoding of single models --------------------------------------------------

#[test]
fn song_reads_each_field_on_its_own() {
    let song: Song = serde_json::from_str(
        r#"{"id": 77, "title": "T", "year": "2024", "track": "0", "bitDepth": 0, "duration": "x",
            "isVideo": "false", "genre": "", "starred": "garbage", "coverArt": "",
            "replayGain": {"trackGain": "-6.5", "albumPeak": 0.98},
            "artists": [{"id": "a", "name": "A"}, {"name": "no id"}], "size": 1234.0}"#,
    )
    .expect("song");
    assert_eq!(song.id, "77");
    assert_eq!(song.year, Some(2024));
    assert_eq!(song.track, None, "0 is unknown");
    assert_eq!(song.bit_depth, None);
    assert_eq!(
        song.duration, None,
        "a broken field is missing, the song stays"
    );
    assert_eq!(song.is_video, Some(false));
    assert_eq!(
        (song.genre, song.starred, song.cover_art),
        (None, None, None)
    );
    assert_eq!(song.size, Some(1234));
    let gain = song.replay_gain.expect("gain");
    assert_eq!(
        (gain.track_gain, gain.album_peak, gain.album_gain),
        (Some(-6.5), Some(0.98), None)
    );
    assert_eq!(song.artists.len(), 1);
    assert!(serde_json::from_str::<Song>(r#"{"title": "no id"}"#).is_err());
    assert!(serde_json::from_str::<Song>(r#"{"id": ""}"#).is_err());
}

#[test]
fn album_old_folder_names_genres_and_artist_line() {
    let album: Album = serde_json::from_str(
        r#"{"id": "a", "title": "Folder name", "year": 0, "genre": "Rock",
            "genres": [{"name": "Rock"}, {"name": ""}], "releaseTypes": ["EP", ""],
            "song": {"id": "s1"}, "isCompilation": "true",
            "artists": [{"id": "1", "name": "A"}, {"id": "2", "name": "B"}]}"#,
    )
    .expect("album");
    assert_eq!(album.name, "Folder name");
    assert_eq!(album.year, None);
    assert_eq!(album.genres, ["Rock"]);
    assert_eq!(album.all_genres(), ["Rock"]);
    assert_eq!(album.release_types, ["EP"]);
    assert_eq!(album.songs.len(), 1, "a lone object is a list of one");
    assert_eq!(album.is_compilation, Some(true));
    assert_eq!(album.artist_line().as_deref(), Some("A, B"));
    let only_old: Album = serde_json::from_str(
        r#"{"id": "b", "genre": "Pop", "artist": "X", "displayArtist": "Y feat. X"}"#,
    )
    .expect("album");
    assert_eq!(only_old.all_genres(), ["Pop"]);
    assert_eq!(only_old.artist_line().as_deref(), Some("Y feat. X"));
}

// ---- the envelope -----------------------------------------------------------------------

fn failure(status: u16, body: &str) -> SubsonicError {
    let c = client(MockTransport::new().route("getAlbum.view", status, body));
    block_on(c.album("x")).expect_err("must fail")
}

#[test]
fn error_envelope_carries_code_and_message() {
    let error = failure(200, &fixture("fehler40.json"));
    assert_eq!(
        error,
        SubsonicError::Server {
            code: 40,
            message: Some("Wrong username or password".into())
        }
    );
    assert!(error.is_wrong_credentials() && !error.requires_password());
    assert!(failure(200, &fixture("fehler41.json")).requires_password());
    assert!(
        failure(
            200,
            r#"{"subsonic-response":{"status":"failed","error":{"code":42}}}"#
        )
        .requires_password()
    );
    assert!(
        failure(
            200,
            r#"{"subsonic-response":{"status":"failed","error":{"code":50}}}"#
        )
        .is_not_authorized()
    );
    assert!(
        failure(
            200,
            r#"{"subsonic-response":{"status":"failed","error":{"code":44}}}"#
        )
        .is_invalid_api_key()
    );
    assert!(
        failure(
            200,
            r#"{"subsonic-response":{"status":"failed","error":{"code":"30"}}}"#
        )
        .is_incompatible_version()
    );
    assert_eq!(
        failure(200, r#"{"subsonic-response":{"status":"failed"}}"#),
        SubsonicError::server(0)
    );
    // An error envelope wins over an HTTP error status.
    assert!(failure(500, &fixture("fehler70.json")).is_not_found());
}

#[test]
fn a_web_page_a_proxy_or_garbage_is_not_subsonic() {
    assert_eq!(
        failure(200, &fixture("keinSubsonic.html")),
        SubsonicError::NotSubsonic
    );
    assert_eq!(failure(200, r#"{"other": 1}"#), SubsonicError::NotSubsonic);
    assert_eq!(
        failure(502, &fixture("keinSubsonic.html")),
        SubsonicError::Http(502)
    );
    assert_eq!(failure(404, r#"{"other": 1}"#), SubsonicError::Http(404));
    assert!(matches!(failure(200, "[1, 2]"), SubsonicError::Decode(_)));
    assert!(matches!(
        failure(
            200,
            r#"{"subsonic-response":{"status":"ok","album":"a string"}}"#
        ),
        SubsonicError::Decode(_)
    ));
}

#[test]
fn missing_containers_are_empty_not_errors() {
    let c = client(MockTransport::new().route(
        "getAlbumList2.view",
        200,
        r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#,
    ));
    assert!(
        block_on(c.album_list(&AlbumList::Newest, 10, 0))
            .expect("empty")
            .is_empty()
    );
    let nulled = client(MockTransport::new().route(
        "getAlbumList2.view",
        200,
        r#"{"subsonic-response":{"status":"ok","albumList2":null}}"#,
    ));
    assert!(
        block_on(nulled.album_list(&AlbumList::Newest, 10, 0))
            .expect("empty")
            .is_empty()
    );
}
