#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{NOW, RecordingSink, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Album, AlbumKind, Artist, Genre, ImageRef, Playlist, SourceKind, Track,
};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    AlbumVm, ArtistIntent, ArtistScreen, ArtistVm, FAVOURITES_TINT_KEY, GenreIntent, GenreScreen,
    GenreVm, ListEnd, MissingRelease, MissingReleases, RailKind, RailListIntent, RailListScreen,
    RailListVm, TileTarget, TrackListIntent, TrackListKind, TrackListScreen, TrackListTarget,
    TrackListVm,
};
use swiftly_net::MockTransport;

type Playlist1 = TrackListVm<MockTransport>;

fn track(id: &str, artist_id: &str, album_id: &str, plays: u32, genre: &str) -> Track {
    Track {
        artist: Some(artist_id.to_uppercase()),
        artist_id: Some(artist_id.into()),
        album_id: Some(album_id.into()),
        image: Some(ImageRef::new(album_id)),
        play_count: Some(plays),
        genre: Some(genre.into()),
        duration_secs: Some(200.0),
        ..Track::new(id, format!("Song {id}"))
    }
}

fn album(id: &str, artist_id: &str, year: i32, genre: &str) -> Album {
    Album {
        artist: Some(artist_id.to_uppercase()),
        artist_id: Some(artist_id.into()),
        year: Some(year),
        genres: vec![genre.into()],
        image: Some(ImageRef::new(id)),
        added: Some(NOW - 3_600_000),
        ..Album::new(id, format!("Album {id}"))
    }
}

/// A Jellyfin-like server (it has playlist and artist hearts): artists ar1 (hero photo) and ar2,
/// albums a1 (Pop), a2 (a single of ar1), a3 (Rock); songs t1 (a favourite), t2, t3; playlist p1.
fn jelly() -> MockSource {
    let single = Album {
        kind: Some(AlbumKind::Single),
        ..album("a2", "ar1", 2024, "Pop")
    };
    let mut t1 = track("t1", "ar1", "a1", 9, "Pop");
    t1.favourite = true;
    let tracks = vec![
        t1,
        track("t2", "ar1", "a1", 3, "Pop"),
        track("t3", "ar2", "a3", 1, "Rock"),
    ];
    let p1 = Playlist {
        track_count: Some(2),
        ..Playlist::new("p1", "Road trip")
    };
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        album("a1", "ar1", 2023, "Pop"),
        single,
        album("a3", "ar2", 2020, "Rock"),
    ])
    .with_artists(vec![
        Artist {
            image: Some(ImageRef::new("ar1")),
            hero_image: Some(ImageRef::new("ar1h")),
            album_count: Some(2),
            ..Artist::new("ar1", "Anna")
        },
        Artist::new("ar2", "Ben"),
    ])
    .with_tracks(tracks.clone())
    .with_playlists(vec![PlaylistDetail::with_positions(
        p1,
        vec![tracks[0].clone(), tracks[2].clone()],
    )])
    .with_genres(vec![
        Genre {
            name: "Pop".into(),
            album_count: Some(2),
            track_count: Some(2),
            ..Genre::default()
        },
        Genre {
            name: "Rock".into(),
            ..Genre::default()
        },
    ])
}

fn list_vm(
    rig: &common::Rig,
    target: TrackListTarget,
    tag: &str,
) -> (Playlist1, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = TrackListVm::new(
        rig.core.clone(),
        Locale::parse(tag),
        target,
        sink.clone(),
        now(),
    );
    vm.send(TrackListIntent::Load);
    rig.spawner.run_all();
    (vm, sink)
}

fn playlist() -> TrackListTarget {
    TrackListTarget::Playlist { id: "p1".into() }
}

fn rows(vm: &Playlist1) -> Vec<swiftly_music_vm::SongRow> {
    match &vm.view().screen {
        TrackListScreen::Loaded { rows, .. } => rows.clone(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

// ---------------------------------------------------------------- playlist, favourites, mix

#[test]
fn a_playlist_has_a_head_with_a_mosaic_and_song_rows() {
    let (rig, _s) = rig_with(jelly());
    let (vm, _sink) = list_vm(&rig, playlist(), "de");
    let TrackListScreen::Loaded { head, rows } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.kind, TrackListKind::Playlist);
    assert_eq!(head.title, "Road trip");
    assert_eq!(head.facts, "2 Songs \u{b7} 7 Min.");
    assert_eq!(
        head.mosaic.len(),
        4,
        "two covers fill the four fields (A B / B A)"
    );
    assert!(head.tint_key.is_some());
    assert_eq!(
        head.favourite,
        Some(false),
        "a Jellyfin playlist has a heart"
    );
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].index, rows[0].title.as_str()), (0, "Song t1"));
    assert_eq!(rows[0].duration.as_deref(), Some("3:20"));
    assert!(rows[0].favourite && !rows[1].favourite);
    assert_eq!(vm.view().play_label, "Abspielen");
}

#[test]
fn the_marker_of_a_list_follows_the_player_and_a_foreign_song_rings_nothing() {
    let (rig, _s) = rig_with(jelly());
    let (vm, _sink) = list_vm(&rig, playlist(), "de");
    let playing = || -> Vec<bool> {
        match &vm.view().screen {
            TrackListScreen::Loaded { rows, .. } => rows.iter().map(|r| r.playing).collect(),
            other => panic!("expected Loaded, got {other:?}"),
        }
    };
    let plays = |id: Option<&str>| {
        vm.send(TrackListIntent::SetPlaying {
            track_id: id.map(str::to_owned),
        });
    };
    let seen = vm.version();
    plays(Some("a song of another list"));
    assert_eq!(vm.version(), seen);
    let ids: Vec<String> = match &vm.view().screen {
        TrackListScreen::Loaded { rows, .. } => rows.iter().map(|r| r.id.clone()).collect(),
        other => panic!("expected Loaded, got {other:?}"),
    };
    plays(Some(&ids[0]));
    assert_eq!(playing(), [true, false]);
    plays(Some(&ids[1]));
    assert_eq!(playing(), [false, true]);
    plays(None);
    assert_eq!(playing(), [false, false]);
    // The page built anew says the same.
    plays(Some(&ids[1]));
    vm.send(TrackListIntent::ToggleSongHeart { index: 0 });
    assert_eq!(playing(), [false, true]);
}

/// Not a check but a yardstick: what a song change costs a long open list.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn measure_the_cost_of_a_song_change_in_a_long_list() {
    for n in [200, 5_000] {
        let songs: Vec<Track> = (0..n)
            .map(|i| Track {
                favourite: true,
                ..track(&format!("t{i}"), "ar1", &format!("a{}", i / 12), 1, "Pop")
            })
            .collect();
        let (rig, _s) = rig_with(jelly().with_tracks(songs));
        let (vm, _sink) = list_vm(&rig, TrackListTarget::Favourites, "de");
        let change = |id: &str| {
            let t = std::time::Instant::now();
            vm.send(TrackListIntent::SetPlaying {
                track_id: Some(id.to_owned()),
            });
            t.elapsed()
        };
        let (foreign, own) = (change("elsewhere"), change("t7"));
        println!("MEASURE list {n}: a song of another list {foreign:?}, one of this list {own:?}");
    }
}

#[test]
fn lieblingssongs_list_the_hearted_songs_and_have_no_cover_or_playlist_heart() {
    let (rig, _s) = rig_with(jelly());
    let (vm, _sink) = list_vm(&rig, TrackListTarget::Favourites, "de");
    let TrackListScreen::Loaded { head, rows } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.kind, TrackListKind::Favourites);
    assert_eq!(head.title, "Lieblingssongs");
    assert!(head.mosaic.is_empty() && head.cover.is_none());
    assert_eq!(head.tint_key.as_deref(), Some(FAVOURITES_TINT_KEY));
    let tint = rig
        .core
        .tint(FAVOURITES_TINT_KEY)
        .expect("seeded, no picture needed");
    assert!(
        tint.chroma > 0.05,
        "the accent is a colour, not a grey: {tint:?}"
    );
    assert_eq!(head.favourite, None);
    assert_eq!(rows.len(), 1);
}

#[test]
fn a_mix_says_which_kind_it_is_and_is_not_put_into_the_recent_list() {
    let (rig, _s) = rig_with(jelly());
    let artist = TrackListTarget::Mix {
        target: MixSuggestionTarget::Artist {
            id: "ar1".into(),
            name: "Anna".into(),
        },
    };
    let (vm, sink) = list_vm(&rig, artist, "de");
    let TrackListScreen::Loaded { head, rows } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.kind, TrackListKind::ArtistMix);
    assert_eq!(head.caption.as_deref(), Some("Künstler-Mix"));
    assert_eq!(head.title, "Anna");
    assert_eq!(rows.len(), 2);
    vm.send(TrackListIntent::PlayFrom { index: 1 });
    let request = &sink.requests()[0];
    assert_eq!((request.start, request.tracks.len()), (1, 2));
    assert_eq!(request.collection.id, "ar1");
    assert!(
        rig.core
            .active_store()
            .expect("store")
            .load_recent()
            .is_empty()
    );

    let genre = TrackListTarget::Mix {
        target: MixSuggestionTarget::Genre("Rock".into()),
    };
    let (vm, _sink) = list_vm(&rig, genre, "en");
    let TrackListScreen::Loaded { head, .. } = &vm.view().screen else {
        panic!("expected Loaded");
    };
    assert_eq!(head.kind, TrackListKind::GenreMix);
    assert_eq!(head.caption.as_deref(), Some("Genre mix"));
}

#[test]
fn a_playlist_plays_all_shuffled_or_from_a_row_and_is_remembered() {
    let (rig, _s) = rig_with(jelly());
    let (vm, sink) = list_vm(&rig, playlist(), "de");
    vm.send(TrackListIntent::PlayAll);
    vm.send(TrackListIntent::Shuffle);
    vm.send(TrackListIntent::PlayFrom { index: 1 });
    vm.send(TrackListIntent::PlayFrom { index: 9 });
    let requests = sink.requests();
    assert_eq!(requests.len(), 3, "an index past the end plays nothing");
    assert!(!requests[0].shuffle && requests[1].shuffle);
    assert_eq!(requests[2].start, 1);
    assert_eq!(requests[0].collection.id, "p1");
    let recent = rig.core.active_store().expect("store").load_recent();
    assert_eq!(recent[0].id, "p1");
}

#[test]
fn a_swipe_on_a_song_row_plays_it_next_or_adds_it_to_the_queue() {
    let (rig, _s) = rig_with(jelly());
    let (vm, sink) = list_vm(&rig, playlist(), "de");
    let id = |i: usize| rows(&vm)[i].id.clone();
    vm.send(TrackListIntent::PlayNext { index: 1 });
    vm.send(TrackListIntent::AddToQueue { index: 0 });
    vm.send(TrackListIntent::PlayNext { index: 9 });
    assert_eq!(
        sink.enqueued(),
        vec![(vec![id(1)], true), (vec![id(0)], false)],
        "a row past the end does nothing"
    );
    assert!(sink.requests().is_empty(), "no new queue is started");
}

#[test]
fn one_heart_is_the_same_heart_on_every_screen_and_a_refusal_flips_all_back() {
    let (rig, source) = rig_with(jelly());
    let (list, _sink) = list_vm(&rig, playlist(), "de");
    let (mix, _sink2) = list_vm(
        &rig,
        TrackListTarget::Mix {
            target: MixSuggestionTarget::Artist {
                id: "ar1".into(),
                name: "Anna".into(),
            },
        },
        "de",
    );
    let album = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "a1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    album.send(swiftly_music_vm::AlbumIntent::Load);
    rig.spawner.run_all();
    // Song t2 is index 1 on the mix, not on the playlist: heart it on the mix.
    assert!(!rows(&mix)[1].favourite);
    mix.send(TrackListIntent::ToggleSongHeart { index: 1 });
    assert!(rows(&mix)[1].favourite, "flips at once");
    // A second tap while the request is in flight is ignored, on any screen.
    mix.send(TrackListIntent::ToggleSongHeart { index: 1 });
    assert!(rows(&mix)[1].favourite);
    rig.spawner.run_all();
    assert!(rows(&mix)[1].favourite);
    let hearted = |vm: &swiftly_music_vm::AlbumVm<MockTransport>| match &vm.view().screen {
        swiftly_music_vm::AlbumScreen::Loaded { rows, .. } => rows[1].favourite,
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert!(hearted(&album), "the album page shows the same heart");
    assert_eq!(
        source
            .calls()
            .iter()
            .filter(|c| c.starts_with("set_favourite track:t2"))
            .count(),
        1
    );

    // The server refuses the next flip: the tapping screen says why, every screen flips back.
    source.fail_call("set_favourite", Some(MusicError::Http { status: 500 }));
    assert!(rows(&list)[0].favourite);
    list.send(TrackListIntent::ToggleSongHeart { index: 0 });
    assert!(!rows(&list)[0].favourite);
    rig.spawner.run_all();
    assert!(rows(&list)[0].favourite, "back");
    assert!(rows(&mix)[0].favourite, "the mix flipped back too");
    assert!(list.view().notice.is_some());
    list.send(TrackListIntent::DismissNotice);
    assert!(list.view().notice.is_none());
}

#[test]
fn the_playlist_heart_flips_optimistically_and_goes_back_on_refusal() {
    let (rig, source) = rig_with(jelly());
    let (vm, _sink) = list_vm(&rig, playlist(), "de");
    let heart = |vm: &Playlist1| match &vm.view().screen {
        TrackListScreen::Loaded { head, .. } => head.favourite,
        other => panic!("expected Loaded, got {other:?}"),
    };
    vm.send(TrackListIntent::TogglePlaylistHeart);
    assert_eq!(heart(&vm), Some(true));
    rig.spawner.run_all();
    assert_eq!(heart(&vm), Some(true));
    source.fail_call("set_favourite", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::TogglePlaylistHeart);
    rig.spawner.run_all();
    assert_eq!(heart(&vm), Some(true), "the server said no");
    assert!(vm.view().notice.is_some());
}

#[test]
fn a_failing_list_says_why_and_retries() {
    let (rig, source) = rig_with(jelly());
    source.fail_call("playlist", Some(MusicError::NotFound));
    let (vm, _sink) = list_vm(&rig, playlist(), "de");
    assert!(matches!(vm.view().screen, TrackListScreen::Error { .. }));
    source.fail_call("playlist", None);
    vm.send(TrackListIntent::Retry);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, TrackListScreen::Loaded { .. }));
}

#[test]
fn an_empty_playlist_has_its_head_and_says_so() {
    let source = jelly().with_playlists(vec![PlaylistDetail::with_positions(
        Playlist::new("e", "Leer"),
        Vec::new(),
    )]);
    let (rig, _s) = rig_with(source);
    let (vm, _sink) = list_vm(&rig, TrackListTarget::Playlist { id: "e".into() }, "de");
    let TrackListScreen::Empty { head, title } = &vm.view().screen else {
        panic!("expected Empty, got {:?}", vm.view().screen);
    };
    assert_eq!(head.title, "Leer");
    assert_eq!(title, "Hier ist noch nichts");
}

// ---------------------------------------------------------------- artist

struct Missing;

impl MissingReleases for Missing {
    fn missing(
        &self,
        _id: &str,
        name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<MissingRelease>> + Send>> {
        let title = format!("{name} Live");
        Box::pin(async move {
            vec![MissingRelease {
                key: String::new(),
                title,
                year: Some(2025),
                kind: Some(AlbumKind::Live),
                image_url: None,
                artist: String::new(),
                image_auth: None,
                phase: swiftly_music_vm::RequestPhase::Idle,
            }]
        })
    }
}

fn artist_vm(rig: &common::Rig) -> (ArtistVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        sink.clone(),
        now(),
    );
    (vm, sink)
}

#[test]
fn an_artist_page_has_head_top_songs_albums_singles_and_the_missing_seam() {
    let (rig, _s) = rig_with(jelly());
    let (vm, _sink) = artist_vm(&rig);
    vm.set_missing_releases(Arc::new(Missing));
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded {
        head,
        top_songs,
        albums,
        singles,
        missing,
        ..
    } = &vm.view().screen
    else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.name, "Anna");
    assert!(
        head.hero
            .as_ref()
            .and_then(|h| h.px600.as_deref())
            .is_some_and(|u| u.contains("ar1h"))
    );
    assert_eq!(head.facts, "2 Alben \u{b7} 2 Songs");
    assert_eq!(head.genres, vec!["Pop".to_owned()]);
    assert_eq!(head.favourite, Some(false));
    assert_eq!(
        top_songs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["t1", "t2"],
        "most played first"
    );
    assert_eq!(
        albums.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["a1"]
    );
    assert_eq!(
        singles.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["a2"]
    );
    assert_eq!(albums[0].line.as_deref(), Some("2023"));
    assert_eq!(missing[0].title, "Anna Live");
    assert_eq!(vm.view().top_songs_title, "Top-Songs");
    assert_eq!(vm.view().singles_title, "Singles");
}

#[test]
fn artist_playing_hearts_and_shuffle_go_out_and_a_failing_top_list_does_not_block_the_page() {
    let (rig, source) = rig_with(jelly());
    let (vm, sink) = artist_vm(&rig);
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    vm.send(ArtistIntent::PlayFrom { index: 1 });
    vm.send(ArtistIntent::Shuffle);
    rig.spawner.run_all();
    let requests = sink.requests();
    assert_eq!(
        (requests[0].start, requests[0].collection.id.as_str()),
        (1, "ar1")
    );
    assert!(requests[1].shuffle);
    assert_eq!(requests[1].tracks.len(), 2, "all songs of the artist");
    vm.send(ArtistIntent::ToggleArtistHeart);
    rig.spawner.run_all();
    let ArtistScreen::Loaded { head, .. } = &vm.view().screen else {
        panic!("expected Loaded");
    };
    assert_eq!(head.favourite, Some(true));
    assert!(
        source
            .calls()
            .iter()
            .any(|c| c == "set_favourite artist:ar1 true")
    );

    let (rig2, source2) = rig_with(jelly());
    source2.fail_call("top_tracks", Some(MusicError::Http { status: 500 }));
    let (vm2, _sink) = artist_vm(&rig2);
    vm2.send(ArtistIntent::Load);
    rig2.spawner.run_all();
    let ArtistScreen::Loaded {
        top_songs, albums, ..
    } = &vm2.view().screen
    else {
        panic!("expected Loaded, got {:?}", vm2.view().screen);
    };
    assert!(top_songs.is_empty() && albums.len() == 1);
}

#[test]
fn play_on_an_artist_nobody_heard_yet_plays_the_albums_in_their_order() {
    let (rig, source) = rig_with(jelly());
    source.fail_call("top_tracks", Some(MusicError::Http { status: 500 }));
    let (vm, sink) = artist_vm(&rig);
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    // There is no such row; only "Abspielen" itself falls back to the albums.
    vm.send(ArtistIntent::PlayFrom { index: 1 });
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    vm.send(ArtistIntent::PlayTop);
    rig.spawner.run_all();
    let requests = sink.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tracks.len(), 2, "all songs of the artist");
    assert_eq!((requests[0].start, requests[0].shuffle), (0, false));
    assert_eq!(requests[0].collection.id, "ar1");

    source.fail_call("all_tracks", Some(MusicError::Http { status: 500 }));
    vm.send(ArtistIntent::PlayTop);
    rig.spawner.run_all();
    assert!(vm.view().notice.is_some(), "a failure is told");
}

#[test]
fn an_artist_page_carries_the_biography_as_plain_text_and_the_similar_artists() {
    let source = jelly()
        .with_artist_about(
            "ar1",
            "<p>Anna sings &amp; plays.</p><p>Second<br>line.</p> <a href=\"https://last.fm/x\">Read more on Last.fm</a>",
        )
        .with_similar_artists(
            "ar1",
            vec![
                Artist {
                    image: Some(ImageRef::new("ar2")),
                    ..Artist::new("ar2", "Ben")
                },
                Artist::new("ar3", "Cleo"),
            ],
        );
    let (rig, _s) = rig_with(source);
    let (vm, _sink) = artist_vm(&rig);
    assert_eq!(vm.view().similar_title, "Ähnliche Künstler");
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded { head, similar, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(
        head.about.as_deref(),
        Some("Anna sings & plays.\nSecond\nline.")
    );
    assert_eq!(vm.view().about_title, "Über Anna");
    assert_eq!(
        similar.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["Ben", "Cleo"]
    );
    assert_eq!(similar[0].id, "ar2");
    assert!(similar[0].images.is_some() && similar[0].tint_key.is_some());
    assert!(similar[1].images.is_none());
}

#[test]
fn without_biography_and_with_failing_similar_artists_the_page_still_loads() {
    let (rig, source) = rig_with(jelly().with_artist_about("ar1", "  <br> "));
    source.fail_call("similar_artists", Some(MusicError::Http { status: 500 }));
    let (vm, _sink) = artist_vm(&rig);
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded {
        head,
        similar,
        albums,
        ..
    } = &vm.view().screen
    else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.about, None, "an empty biography is none");
    assert!(similar.is_empty());
    assert_eq!(albums.len(), 1);
}

#[test]
fn an_artist_on_a_sampler_gets_its_songs_and_the_album_it_appears_on() {
    // "ar1" has one album of its own (a1, no plays) and one song on the sampler "s1" of "ar2".
    let mut sampler_song = track("t9", "ar1", "s1", 0, "Pop");
    sampler_song.title = "Guest song".to_owned();
    let tracks = vec![
        track("t1", "ar1", "a1", 0, "Pop"),
        track("t3", "ar2", "s1", 0, "Pop"),
        sampler_song,
    ];
    let source = jelly()
        .with_albums(vec![
            album("a1", "ar1", 2023, "Pop"),
            album("s1", "ar2", 2019, "Pop"),
        ])
        .with_tracks(tracks);
    let (rig, _s) = rig_with(source);
    let (vm, _sink) = artist_vm(&rig);
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded { appears_on, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(
        appears_on.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["s1"]
    );
    assert_eq!(vm.view().appears_title, "Erscheint auf");
}

#[test]
fn a_top_song_row_plays_next_or_joins_the_queue_alone() {
    let (rig, _s) = rig_with(jelly());
    let (vm, sink) = artist_vm(&rig);
    vm.send(ArtistIntent::SongPlayNext { index: 0 });
    assert!(
        sink.enqueued().is_empty(),
        "nothing before the page is loaded"
    );
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded { top_songs, .. } = &vm.view().screen else {
        panic!("loaded")
    };
    let ids: Vec<String> = top_songs.iter().map(|r| r.id.clone()).collect();
    vm.send(ArtistIntent::SongPlayNext { index: 1 });
    vm.send(ArtistIntent::SongAddToQueue { index: 0 });
    vm.send(ArtistIntent::SongAddToQueue { index: 9 });
    assert_eq!(
        sink.enqueued(),
        vec![(vec![ids[1].clone()], true), (vec![ids[0].clone()], false)]
    );
    assert!(sink.requests().is_empty());
}

#[test]
fn an_unknown_artist_is_an_error_that_retries() {
    let (rig, _s) = rig_with(jelly());
    let sink = Arc::new(RecordingSink::default());
    let vm = ArtistVm::new(rig.core.clone(), Locale::parse("de"), "nope", sink, now());
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, ArtistScreen::Error { .. }));
}

// ---------------------------------------------------------------- genre

#[test]
fn a_genre_page_scans_the_library_for_its_albums_and_plays_the_mix() {
    let (rig, _s) = rig_with(jelly());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "pop", sink.clone());
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded {
        head, albums, end, ..
    } = &vm.view().screen
    else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.name, "Pop", "the server's spelling");
    assert_eq!(head.facts, "2 Alben \u{b7} 2 Songs");
    assert_eq!(head.mix_label, "Genre-Mix");
    assert_eq!(albums.len(), 2);
    assert_eq!(*end, ListEnd::Complete);
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    let request = &sink.requests()[0];
    assert_eq!(request.collection.title, "Pop");
    assert_eq!(request.tracks.len(), 2);
}

#[test]
fn a_merged_genre_page_returns_the_albums_and_mix_of_all_spellings() {
    let source = MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        album("a1", "ar1", 2023, "Hip-Hop"),
        album("a2", "ar1", 2022, "Hip hop"),
        album("a3", "ar2", 2021, "hip  hop"),
        album("a4", "ar2", 2020, "Rock"),
    ])
    .with_tracks(vec![
        track("t1", "ar1", "a1", 1, "Hip-Hop"),
        track("t2", "ar1", "a2", 1, "Hip hop"),
        track("t3", "ar2", "a3", 1, "hip  hop"),
        track("t4", "ar2", "a4", 1, "Rock"),
    ])
    .with_genres(vec![
        Genre {
            name: "Hip-Hop".into(),
            album_count: Some(1),
            ..Genre::default()
        },
        Genre {
            name: "Hip hop".into(),
            album_count: Some(1),
            ..Genre::default()
        },
        Genre {
            name: "hip  hop".into(),
            album_count: Some(1),
            ..Genre::default()
        },
        Genre {
            name: "Rock".into(),
            album_count: Some(1),
            ..Genre::default()
        },
    ]);
    let (rig, _s) = rig_with(source);
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Hip hop",
        sink.clone(),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded { head, albums, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.name, "Hip-Hop");
    assert_eq!(albums.len(), 3, "the union of all spellings");
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    assert_eq!(sink.requests()[0].tracks.len(), 3);
}

/// A server whose "J-Pop" songs stand partly under "Holiday, J-Pop, J-Rock".
fn mixed_genres() -> MockSource {
    let named = |name: &str, albums: u32| Genre {
        name: name.into(),
        album_count: Some(albums),
        ..Genre::default()
    };
    let split = |id: &str, year: i32, genres: &[&str]| Album {
        genres: genres.iter().map(|g| (*g).to_owned()).collect(),
        ..album(id, "ar1", year, "")
    };
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        split("a1", 2023, &["Holiday", "J-Pop", "J-Rock"]),
        split("a2", 2022, &["J-Pop"]),
        // Carries both server names, so the server counts it under each.
        split("a3", 2021, &["J-Pop", "Holiday", "J-Rock"]),
        split("a4", 2020, &["Pop"]),
    ])
    .with_tracks(vec![
        track("t1", "ar1", "a1", 1, "Holiday, J-Pop, J-Rock"),
        track("t2", "ar1", "a2", 1, "J-Pop"),
        track("t3", "ar1", "a3", 1, "J-Pop"),
        track("t4", "ar1", "a4", 1, "Pop"),
    ])
    .with_genres(vec![
        named("Holiday, J-Pop, J-Rock", 2),
        named("J-Pop", 2),
        named("Pop", 1),
    ])
}

#[test]
fn a_genre_page_finds_what_stands_under_a_name_with_several_genres() {
    let (rig, _s) = rig_with(mixed_genres());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "J-Pop", sink.clone());
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded { head, albums, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.name, "J-Pop");
    assert_eq!(albums.len(), 3);
    assert_eq!(
        head.facts, "3 Alben",
        "an album under two names counts once"
    );
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    let mut ids: Vec<String> = sink.requests()[0]
        .tracks
        .iter()
        .map(|t| t.id.clone())
        .collect();
    ids.sort();
    assert_eq!(ids, ["t1", "t2", "t3"]);
}

#[test]
fn the_mix_is_whole_when_the_genre_list_failed_while_the_page_loaded() {
    let (rig, source) = rig_with(mixed_genres());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "J-Pop", sink.clone());
    source.fail_call("genres", Some(MusicError::Http { status: 503 }));
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    source.fail_call("genres", None);
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    assert_eq!(sink.requests()[0].tracks.len(), 3);
}

#[test]
fn a_genre_page_opened_with_an_unsplit_text_still_finds_its_albums() {
    let (rig, _s) = rig_with(mixed_genres());
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Holiday, J-Pop, J-Rock",
        Arc::new(RecordingSink::default()),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded { albums, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(albums.len(), 2);
}

#[test]
fn the_mix_page_of_a_genre_holds_the_songs_of_every_server_name() {
    let (rig, _s) = rig_with(mixed_genres());
    let target = TrackListTarget::Mix {
        target: MixSuggestionTarget::Genre("J-Pop".into()),
    };
    let (vm, _sink) = list_vm(&rig, target, "de");
    assert_eq!(rows(&vm).len(), 3);
}

#[test]
fn a_genre_mix_that_fails_for_every_spelling_says_why() {
    let source = MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        album("a1", "ar1", 2023, "Hip-Hop"),
        album("a2", "ar1", 2022, "Hip hop"),
    ])
    .with_genres(vec![
        Genre {
            name: "Hip-Hop".into(),
            ..Genre::default()
        },
        Genre {
            name: "Hip hop".into(),
            ..Genre::default()
        },
    ]);
    let (rig, source) = rig_with(source);
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Hip hop",
        sink.clone(),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    source.fail_call(
        "instant_mix",
        Some(MusicError::Net(swiftly_net::ErrorKind::Network {
            code: -1009,
        })),
    );
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    assert!(
        vm.view().notice.is_some(),
        "an offline mix button must say why nothing plays"
    );
}

#[test]
fn a_genre_mix_without_songs_says_so() {
    let (rig, source) = rig_with(jelly());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "pop", sink.clone());
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    source.replace_tracks(Vec::new());
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    assert_eq!(
        vm.view().notice.as_deref(),
        Some("Für dieses Genre gibt es keinen Mix.")
    );
    vm.send(GenreIntent::DismissNotice);
    assert!(vm.view().notice.is_none());
}

#[test]
fn a_genre_without_albums_is_empty() {
    let (rig, _s) = rig_with(jelly());
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Jazz",
        Arc::new(RecordingSink::default()),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, GenreScreen::Empty { .. }));
}

// ---------------------------------------------------------------- rail lists

fn rail(rig: &common::Rig, kind: RailKind) -> RailListVm<MockTransport> {
    let vm = RailListVm::new(rig.core.clone(), Locale::parse("de"), kind, now());
    vm.send(RailListIntent::Load);
    rig.spawner.run_all();
    vm
}

#[test]
fn the_added_list_pages_and_marks_new_albums() {
    let many: Vec<Album> = (0..130)
        .map(|i| album(&format!("n{i}"), "ar1", 2024, "Pop"))
        .collect();
    let (rig, _s) = rig_with(jelly().with_albums(many));
    let vm = rail(&rig, RailKind::Added);
    assert_eq!(vm.view().title, "Zuletzt hinzugefügt");
    let RailListScreen::Loaded { tiles, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!((tiles.len(), end), (100, &ListEnd::More));
    assert!(
        tiles[0].badge.is_some(),
        "added an hour ago and never heard"
    );
    vm.send(RailListIntent::LoadMore);
    vm.send(RailListIntent::LoadMore);
    rig.spawner.run_all();
    let RailListScreen::Loaded { tiles, end, .. } = &vm.view().screen else {
        panic!("expected Loaded");
    };
    assert_eq!((tiles.len(), end), (130, &ListEnd::Complete));
    let mut ids: Vec<_> = tiles.iter().map(|t| t.id.clone()).collect();
    ids.dedup();
    assert_eq!(ids.len(), 130);
}

#[test]
fn the_playlist_genre_and_mix_lists_carry_the_start_tiles() {
    let (rig, _s) = rig_with(jelly());
    let playlists = rail(&rig, RailKind::Playlists);
    let RailListScreen::Loaded { tiles, end, .. } = &playlists.view().screen else {
        panic!("expected Loaded");
    };
    assert_eq!(tiles[0].target, TileTarget::Favourites);
    assert_eq!(tiles[0].line.as_deref(), Some("1 Song"));
    assert_eq!(tiles.len(), 2);
    assert_eq!(*end, ListEnd::Complete);

    let genres = rail(&rig, RailKind::Genres);
    let RailListScreen::Loaded { tiles, .. } = &genres.view().screen else {
        panic!("expected Loaded");
    };
    assert_eq!(tiles.len(), 2);

    let mixes = rail(&rig, RailKind::Mixes);
    let RailListScreen::Loaded { tiles, .. } = &mixes.view().screen else {
        panic!("expected Loaded, got {:?}", mixes.view().screen);
    };
    assert!(
        tiles
            .iter()
            .all(|t| matches!(t.line.as_deref(), Some("Künstler-Mix" | "Genre-Mix")))
    );
}

#[test]
fn an_empty_or_failing_list_says_so() {
    let (rig, source) = rig_with(MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    ));
    let vm = rail(&rig, RailKind::Frequent);
    assert!(matches!(vm.view().screen, RailListScreen::Empty { .. }));
    source.fail_call("albums", Some(MusicError::Http { status: 500 }));
    let vm = rail(&rig, RailKind::Recent);
    assert!(matches!(vm.view().screen, RailListScreen::Failed { .. }));
    source.fail_call("albums", None);
    vm.send(RailListIntent::Retry);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, RailListScreen::Empty { .. }));
}

// ---------------------------------------------------------------- artist "Alle" lists

#[test]
fn the_artists_top_songs_list_has_its_own_head_and_plays_as_the_artist() {
    let (rig, _s) = rig_with(jelly());
    let (vm, sink) = list_vm(
        &rig,
        TrackListTarget::ArtistTop {
            id: "ar1".into(),
            name: "Anna".into(),
        },
        "de",
    );
    let TrackListScreen::Loaded { head, rows } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.kind, TrackListKind::ArtistTop);
    assert_eq!(head.title, "Anna");
    assert_eq!(head.caption.as_deref(), Some("Top-Songs"));
    assert_eq!(
        rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["t1", "t2"],
        "most played first"
    );
    vm.send(TrackListIntent::PlayFrom { index: 1 });
    let played = sink.requests();
    assert_eq!(played.len(), 1);
    assert_eq!(played[0].start, 1);
    assert_eq!(played[0].collection.id, "ar1");
}

#[test]
fn the_artists_albums_list_has_no_singles_and_the_newest_year_first() {
    let (rig, _s) = rig_with(jelly().with_albums(vec![
        album("a1", "ar1", 2019, "Pop"),
        Album {
            kind: Some(AlbumKind::Single),
            ..album("a2", "ar1", 2024, "Pop")
        },
        album("a4", "ar1", 2023, "Pop"),
        album("a3", "ar2", 2020, "Rock"),
    ]));
    let vm = RailListVm::artist_albums(rig.core.clone(), Locale::parse("de"), "ar1", now());
    vm.send(RailListIntent::Load);
    rig.spawner.run_all();
    assert_eq!(vm.view().title, "Alben");
    let RailListScreen::Loaded { tiles, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(*end, ListEnd::Complete);
    assert_eq!(
        tiles.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["album:a4", "album:a1"]
    );
    assert_eq!(tiles[0].line.as_deref(), Some("2023"));
}

// ---------------------------------------------------------------- a failed page at the list end

fn failed_end() -> ListEnd {
    ListEnd::Failed {
        message: "Der Rest ließ sich nicht laden.".to_owned(),
        retry_label: "Erneut versuchen".to_owned(),
    }
}

#[test]
fn a_rail_list_keeps_its_tiles_when_a_page_fails_and_retries_the_same_page() {
    let many: Vec<Album> = (0..130)
        .map(|i| album(&format!("n{i}"), "ar1", 2024, "Pop"))
        .collect();
    let (rig, source) = rig_with(jelly().with_albums(many));
    let vm = rail(&rig, RailKind::Added);
    source.fail_call(
        "albums",
        Some(MusicError::Net(swiftly_net::ErrorKind::Network {
            code: -1009,
        })),
    );
    vm.send(RailListIntent::LoadMore);
    rig.spawner.run_all();
    let RailListScreen::Loaded { tiles, end } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!((tiles.len(), end), (100, &failed_end()));
    // The end appearing again asks nobody.
    let before = source.calls().len();
    vm.send(RailListIntent::LoadMore);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
    source.fail_call("albums", None);
    vm.send(RailListIntent::RetryMore);
    assert!(matches!(
        &vm.view().screen,
        RailListScreen::Loaded {
            end: ListEnd::Loading,
            ..
        }
    ));
    rig.spawner.run_all();
    let RailListScreen::Loaded { tiles, end } = &vm.view().screen else {
        panic!("expected Loaded");
    };
    // From offset 0 the duplicates would be dropped and 100 would stay: 130 is the same page.
    assert_eq!((tiles.len(), end), (130, &ListEnd::Complete));
}

#[test]
fn a_genre_page_keeps_its_albums_when_a_step_fails_and_retries_it() {
    let many: Vec<Album> = (0..300)
        .map(|i| album(&format!("g{i:03}"), "ar1", 2024, "Pop"))
        .collect();
    let (rig, source) = rig_with(jelly().with_albums(many));
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Pop",
        Arc::new(RecordingSink::default()),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded { albums, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!((albums.len(), end), (200, &ListEnd::More));
    source.fail_call("albums", Some(MusicError::Http { status: 503 }));
    vm.send(GenreIntent::LoadMore);
    rig.spawner.run_all();
    let GenreScreen::Loaded { albums, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!((albums.len(), end), (200, &failed_end()));
    source.fail_call("albums", None);
    vm.send(GenreIntent::RetryMore);
    rig.spawner.run_all();
    let GenreScreen::Loaded { albums, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!((albums.len(), end), (300, &ListEnd::Complete));
}

#[test]
fn another_music_library_starts_the_open_lists_over() {
    let many: Vec<Album> = (0..130)
        .map(|i| album(&format!("n{i}"), "ar1", 2024, "Pop"))
        .collect();
    let (rig, source) = rig_with(jelly().with_albums(many));
    let list = rail(&rig, RailKind::Added);
    let genre = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Pop",
        Arc::new(RecordingSink::default()),
    );
    genre.send(GenreIntent::Load);
    rig.spawner.run_all();
    let other: Vec<Album> = (0..3)
        .map(|i| album(&format!("k{i}"), "ar1", 2024, "Pop"))
        .collect();
    source.replace_albums(other);
    // A page of the old library is still on its way.
    list.send(RailListIntent::LoadMore);
    rig.core.select_library(Some("m2".into()));
    rig.spawner.run_all();
    let RailListScreen::Loaded { tiles, end } = &list.view().screen else {
        panic!("expected Loaded, got {:?}", list.view().screen);
    };
    assert_eq!((tiles.len(), end), (3, &ListEnd::Complete));
    let GenreScreen::Loaded { albums, .. } = &genre.view().screen else {
        panic!("expected Loaded, got {:?}", genre.view().screen);
    };
    assert_eq!(albums.len(), 3);
}

// ---------------------------------------------------------------- whole lists, counts, downloads

#[test]
fn a_genre_the_server_lists_without_counts_still_says_how_much_it_holds() {
    let (rig, _s) = rig_with(jelly());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "Rock", sink);
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    let GenreScreen::Loaded { head, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    assert_eq!(head.facts, "1 Album \u{b7} 1 Song");
}

#[test]
fn the_menu_of_a_playlist_puts_the_whole_list_into_the_queue() {
    let (rig, _s) = rig_with(jelly());
    let (vm, sink) = list_vm(&rig, playlist(), "de");
    let ids: Vec<String> = rows(&vm).iter().map(|r| r.id.clone()).collect();
    assert!(ids.len() > 1);
    vm.send(TrackListIntent::PlayAllNext);
    vm.send(TrackListIntent::AddAllToQueue);
    assert_eq!(sink.enqueued(), vec![(ids.clone(), true), (ids, false)]);
    assert!(sink.requests().is_empty(), "no new queue is started");
}

/// Navidrome gives every song with a picture in its file an id of its own, for the same cover.
#[test]
fn the_mosaic_shows_an_album_once_even_if_each_song_names_its_own_picture() {
    let own = |id: &str, album: &str| Track {
        image: Some(ImageRef::new(format!("mf-{id}"))),
        ..track(id, "ar1", album, 1, "Pop")
    };
    let songs = vec![own("s1", "a1"), own("s2", "a1"), own("s3", "a3")];
    let (rig, _s) = rig_with(jelly().with_tracks(songs.clone()).with_playlists(vec![
        PlaylistDetail::with_positions(Playlist::new("p1", "Road trip"), songs),
    ]));
    let (vm, _sink) = list_vm(&rig, playlist(), "de");
    let TrackListScreen::Loaded { head, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    let shown: std::collections::BTreeSet<_> =
        head.mosaic.iter().filter_map(|m| m.px300.clone()).collect();
    assert_eq!(head.mosaic.len(), 4);
    assert_eq!(shown.len(), 2, "one cover per album: {shown:?}");
}

/// Rows and tiles show the artist's photo, not the wide picture of the head.
#[test]
fn the_colour_of_an_artist_page_is_that_of_the_photo() {
    let (rig, _s) = rig_with(jelly());
    let page = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    page.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let ArtistScreen::Loaded { head, .. } = &page.view().screen else {
        panic!("expected Loaded, got {:?}", page.view().screen);
    };
    let photo = head.photo.as_ref().and_then(|p| p.px300.clone());
    assert!(photo.is_some());
    assert_eq!(head.tint_key, photo);
    assert_ne!(head.hero.as_ref().and_then(|p| p.px300.clone()), photo);
}
