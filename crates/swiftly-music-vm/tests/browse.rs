#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use common::{RecordingSink, Rig, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::library::SearchKind;
use swiftly_music::library_order::LibrarySort;
use swiftly_music::model::{Album, Artist, Genre, ImageRef, Playlist, SourceKind, Track};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    EntityKind, LibraryCapsule, LibraryIntent, LibraryScreen, LibraryVm, ListEnd, PinnedKind,
    SearchIntent, SearchScreen, SearchVm, Sleeper,
};
use swiftly_net::MockTransport;

struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
}

fn source() -> MockSource {
    let song = |id: &str, title: &str, favourite: bool| Track {
        artist: Some("Sabrina".into()),
        favourite,
        image: Some(ImageRef::new(id)),
        ..Track::new(id, title)
    };
    MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        Album {
            artist: Some("Sabrina".into()),
            image: Some(ImageRef::new("a1")),
            ..Album::new("a1", "Sabrina's Sweet")
        },
        Album::new("a2", "Zebra"),
    ])
    .with_artists(vec![
        Artist {
            album_count: Some(2),
            image: Some(ImageRef::new("k1")),
            ..Artist::new("k1", "Sabrina Carpenter")
        },
        Artist::new("k2", "Ben"),
    ])
    .with_playlists(vec![PlaylistDetail::with_positions(
        Playlist::new("p1", "Mittag"),
        Vec::new(),
    )])
    .with_tracks(vec![
        song("t1", "Espresso", true),
        song("t2", "Please Please Please", false),
        song("t3", "Sabrina Song", false),
    ])
    .with_genres(vec![
        Genre {
            name: "Pop".into(),
            album_count: Some(3),
            image: Some(ImageRef::new("g1")),
            ..Genre::default()
        },
        Genre {
            name: "K-Pop".into(),
            album_count: Some(5),
            ..Genre::default()
        },
    ])
}

fn library(rig: &Rig) -> (LibraryVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = LibraryVm::new(rig.core.clone(), Locale::parse("de"), sink.clone());
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    (vm, sink)
}

fn row_titles(vm: &LibraryVm<MockTransport>) -> Vec<String> {
    match &vm.view().screen {
        LibraryScreen::Loaded { rows, .. } => rows.iter().map(|r| r.title.clone()).collect(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn the_library_mixes_playlists_albums_and_artists_and_pins_lieblingssongs() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = library(&rig);
    let view = vm.view();
    assert_eq!(view.capsules.len(), 4);
    assert_eq!(view.capsules[1].label, "Alben");
    assert!(view.selected.is_none());
    assert_eq!(view.sort_label, "Zuletzt gehört");
    assert_eq!(
        view.sort_choices.len(),
        4,
        "Zuletzt, gehört, hinzugefügt, Name"
    );
    assert_eq!(view.sort_choices[0].label, "Zuletzt");
    assert_eq!(view.pinned.len(), 1);
    assert_eq!(view.pinned[0].kind, PinnedKind::Favourites);
    assert_eq!(view.pinned[0].title, "Lieblingssongs");
    assert_eq!(view.pinned[0].line.as_deref(), Some("1 Song"));
    assert_eq!(row_titles(&vm).len(), 5, "1 playlist, 2 albums, 2 artists");
    let LibraryScreen::Loaded { rows, end, .. } = &view.screen else {
        panic!("expected Loaded");
    };
    assert_eq!(*end, ListEnd::Complete);
    let artist = rows.iter().find(|r| r.id == "k1").expect("artist");
    assert_eq!(artist.line.as_deref(), Some("2 Alben"));
    let album = rows.iter().find(|r| r.id == "a1").expect("album");
    assert_eq!(album.line.as_deref(), Some("Sabrina"));
}

#[test]
fn a_capsule_narrows_the_list_a_second_tap_clears_it_and_pinned_rows_follow() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = library(&rig);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Albums,
    });
    assert_eq!(vm.view().selected, Some(LibraryCapsule::Albums));
    assert_eq!(row_titles(&vm).len(), 2);
    assert!(
        vm.view().pinned.is_empty(),
        "the core pins nothing under Albums"
    );
    assert!(vm.view().capsules[1].selected);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Albums,
    });
    assert_eq!(vm.view().selected, None);
    assert_eq!(row_titles(&vm).len(), 5);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Playlists,
    });
    assert_eq!(row_titles(&vm), ["Mittag"]);
    assert_eq!(vm.view().pinned.len(), 1);
}

#[test]
fn songs_load_when_first_asked_for_and_play_from_the_tapped_row() {
    let (rig, source) = rig_with(source());
    let (vm, sink) = library(&rig);
    assert!(
        !source.calls().iter().any(|c| c == "tracks"),
        "songs wait until asked for"
    );
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    assert!(matches!(vm.view().screen, LibraryScreen::Loading));
    assert!(
        vm.view().sort_choices.is_empty(),
        "songs come in the server's order"
    );
    rig.spawner.run_all();
    assert_eq!(
        row_titles(&vm),
        ["Espresso", "Please Please Please", "Sabrina Song"]
    );
    vm.send(LibraryIntent::PlaySong { id: "t2".into() });
    let request = &sink.requests()[0];
    assert_eq!((request.start, request.tracks.len()), (1, 3));
}

#[test]
fn songs_asked_for_while_the_library_still_loads_come_after_it() {
    let (rig, _source) = rig_with(source());
    let vm = LibraryVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    );
    vm.send(LibraryIntent::Load);
    // The first refresh is still running when Songs is tapped.
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    assert_eq!(
        row_titles(&vm),
        ["Espresso", "Please Please Please", "Sabrina Song"]
    );
}

#[test]
fn the_sort_changes_the_order_and_asks_again() {
    let (rig, source) = rig_with(source());
    let (vm, _sink) = library(&rig);
    let before = source.calls().iter().filter(|c| *c == "albums").count();
    vm.send(LibraryIntent::SetSort {
        sort: LibrarySort::Name,
    });
    rig.spawner.run_all();
    assert_eq!(vm.view().sort, LibrarySort::Name);
    assert_eq!(vm.view().sort_label, "Name");
    assert!(
        vm.view()
            .sort_choices
            .iter()
            .any(|c| c.selected && c.label == "Name")
    );
    assert!(source.calls().iter().filter(|c| *c == "albums").count() > before);
    let names = row_titles(&vm);
    let a = names.iter().position(|n| n == "Ben").expect("Ben");
    let z = names.iter().position(|n| n == "Zebra").expect("Zebra");
    assert!(a < z, "by name: {names:?}");
}

#[test]
fn an_empty_library_says_so_and_a_failing_one_retries() {
    let (rig, source) = rig_with(MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    ));
    let (vm, _sink) = library(&rig);
    assert!(
        matches!(vm.view().screen, LibraryScreen::Empty { .. }),
        "{:?}",
        vm.view().screen
    );

    let (rig, source2) = rig_with(self::source());
    source2.fail_with(Some(MusicError::Http { status: 500 }));
    let (vm, _sink) = library(&rig);
    assert!(
        matches!(vm.view().screen, LibraryScreen::Failed { .. }),
        "{:?}",
        vm.view().screen
    );
    source2.fail_with(None);
    vm.send(LibraryIntent::Retry);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, LibraryScreen::Loaded { .. }));
    drop(source);
}

#[test]
fn offline_the_library_shows_only_what_lies_on_the_device() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = library(&rig);
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    assert!(vm.view().device_only);
    assert!(vm.view().pinned.is_empty(), "no Lieblingssongs offline");
    assert!(matches!(
        vm.view().screen,
        LibraryScreen::Empty { .. } | LibraryScreen::Loaded { .. } | LibraryScreen::Offline { .. }
    ));
    vm.send(LibraryIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert!(!vm.view().device_only);
    assert_eq!(row_titles(&vm).len(), 5);
}

// ---------------------------------------------------------------- search

fn search(rig: &Rig) -> (SearchVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        sink.clone(),
        Arc::new(NoSleep),
    );
    vm.send(SearchIntent::Load);
    rig.spawner.run_all();
    (vm, sink)
}

/// Until the genres answer the page says so (it holds their place), so no "nothing here" hint flashes first.
#[test]
fn the_idle_page_says_while_the_genres_are_on_their_way() {
    let (rig, _s) = rig_with(source());
    let vm = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
        Arc::new(NoSleep),
    );
    vm.send(SearchIntent::Load);
    let loading = |vm: &SearchVm<MockTransport>| match &vm.view().screen {
        SearchScreen::Idle { genres_loading, .. } => *genres_loading,
        other => panic!("expected Idle, got {other:?}"),
    };
    assert!(loading(&vm), "asked, not answered yet");
    rig.spawner.run_all();
    assert!(!loading(&vm), "answered");
}

fn type_text(rig: &Rig, vm: &SearchVm<MockTransport>, text: &str) {
    vm.send(SearchIntent::SetText { text: text.into() });
    rig.spawner.run_all();
}

#[test]
fn the_idle_page_shows_recent_searches_and_genres_with_pictures() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = search(&rig);
    let SearchScreen::Idle {
        recents_title,
        clear_label,
        recents,
        genres_title,
        genres,
        genres_loading,
    } = &vm.view().screen
    else {
        panic!("expected Idle, got {:?}", vm.view().screen);
    };
    assert!(!genres_loading, "the genres answered");
    assert_eq!(
        (
            recents_title.as_str(),
            clear_label.as_str(),
            genres_title.as_str()
        ),
        ("Zuletzt gesucht", "Löschen", "Genres")
    );
    assert!(recents.is_empty());
    assert_eq!(
        genres.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["K-Pop", "Pop"],
        "most albums first"
    );
    assert!(genres[1].tint_key.is_some() && genres[0].tint_key.is_none());
}

#[test]
fn typing_waits_for_the_debounce_and_only_the_last_term_is_searched() {
    let (rig, source) = rig_with(source());
    let (vm, _sink) = search(&rig);
    vm.send(SearchIntent::SetText { text: "sab".into() });
    assert!(
        matches!(vm.view().screen, SearchScreen::Searching { .. }),
        "the page waits at once"
    );
    vm.send(SearchIntent::SetText {
        text: "sabr".into(),
    });
    vm.send(SearchIntent::SetText {
        text: "sabrina".into(),
    });
    rig.spawner.run_all();
    let searches: Vec<_> = source
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("search"))
        .collect();
    assert_eq!(searches, ["search sabrina"]);
    assert!(matches!(vm.view().screen, SearchScreen::Results { .. }));
    assert_eq!(vm.view().text, "sabrina");
}

#[test]
fn the_top_result_is_the_artist_who_starts_with_the_term_else_the_first_song() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = search(&rig);
    type_text(&rig, &vm, "sabrina");
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results, got {:?}", vm.view().screen);
    };
    let top = results.top.as_ref().expect("top");
    assert_eq!(
        (top.row.kind, top.row.id.as_str()),
        (EntityKind::Artist, "k1")
    );
    assert_eq!(top.title, "Top-Treffer");
    assert!(
        results.artists.is_empty(),
        "the only artist is the top result: the section is left out"
    );
    assert_eq!(results.songs.len(), 1);
    assert_eq!(results.albums.len(), 1);

    type_text(&rig, &vm, "espresso");
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results");
    };
    let top = results.top.as_ref().expect("top");
    assert_eq!(
        (top.row.kind, top.row.id.as_str()),
        (EntityKind::Song, "t1")
    );
}

#[test]
fn a_capsule_narrows_the_hits_and_drops_the_top_result() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = search(&rig);
    type_text(&rig, &vm, "sabrina");
    vm.send(SearchIntent::ToggleKind {
        kind: SearchKind::Artists,
    });
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results");
    };
    assert!(results.top.is_none() && results.songs.is_empty());
    assert_eq!(
        results.artists.len(),
        1,
        "under its own capsule the artist shows"
    );
    assert!(
        vm.view()
            .chips
            .iter()
            .any(|c| c.kind == Some(SearchKind::Artists) && c.selected)
    );
    vm.send(SearchIntent::ToggleKind {
        kind: SearchKind::Artists,
    });
    assert_eq!(vm.view().selected, None);
}

#[test]
fn the_first_capsule_is_alle_and_clears_the_kind() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = search(&rig);
    type_text(&rig, &vm, "sabrina");
    let chips = vm.view().chips.clone();
    assert_eq!((chips[0].kind, chips[0].label.as_str()), (None, "Alle"));
    assert!(chips[0].selected, "no kind chosen: Alle is selected");
    vm.send(SearchIntent::ToggleKind {
        kind: SearchKind::Albums,
    });
    let chips = vm.view().chips.clone();
    assert!(
        !chips[0].selected
            && chips
                .iter()
                .any(|c| c.kind == Some(SearchKind::Albums) && c.selected)
    );
    vm.send(SearchIntent::ClearKind);
    assert_eq!(vm.view().selected, None);
    assert!(vm.view().chips[0].selected);
}

#[test]
fn nothing_found_failed_and_offline_are_their_own_states() {
    let (rig, source) = rig_with(source());
    let (vm, _sink) = search(&rig);
    type_text(&rig, &vm, "qqq");
    assert!(matches!(vm.view().screen, SearchScreen::NoResults { .. }));
    source.fail_call("search", Some(MusicError::Http { status: 500 }));
    type_text(&rig, &vm, "boom");
    assert!(matches!(vm.view().screen, SearchScreen::Failed { .. }));
    source.fail_call("search", None);
    vm.send(SearchIntent::Retry);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, SearchScreen::NoResults { .. }));
    vm.send(SearchIntent::SetOnline { online: false });
    type_text(&rig, &vm, "sabrina");
    assert!(matches!(vm.view().screen, SearchScreen::Offline { .. }));
    vm.send(SearchIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert!(
        matches!(vm.view().screen, SearchScreen::Results { .. }),
        "back online retries"
    );
    type_text(&rig, &vm, "  ");
    assert!(
        matches!(vm.view().screen, SearchScreen::Idle { .. }),
        "an empty field is idle again"
    );
}

#[test]
fn recent_searches_are_remembered_per_account_newest_first_and_survive_a_restart() {
    let (rig, _s) = rig_with(source());
    let (vm, _sink) = search(&rig);
    for term in ["sabrina", "espresso", "Sabrina"] {
        type_text(&rig, &vm, term);
        vm.send(SearchIntent::Submit);
    }
    type_text(&rig, &vm, "typed but never submitted");
    type_text(&rig, &vm, "");
    let recents = |vm: &SearchVm<MockTransport>| match &vm.view().screen {
        SearchScreen::Idle { recents, .. } => recents.clone(),
        other => panic!("expected Idle, got {other:?}"),
    };
    assert_eq!(
        recents(&vm),
        ["Sabrina", "espresso"],
        "no duplicates by case, newest first"
    );
    // The same stores after a restart: a new core over them.
    let again = rig.restarted();
    let _ = common::sign_in_mock(&again, source());
    let (vm2, _sink) = search(&again);
    assert_eq!(recents(&vm2), ["Sabrina", "espresso"]);
    vm2.send(SearchIntent::TapRecent {
        term: "espresso".into(),
    });
    again.spawner.run_all();
    assert!(matches!(vm2.view().screen, SearchScreen::Results { .. }));
    vm2.send(SearchIntent::SetText {
        text: String::new(),
    });
    assert_eq!(
        recents(&vm2),
        ["espresso", "Sabrina"],
        "a tapped term moves to the top"
    );
    vm2.send(SearchIntent::RemoveRecent {
        term: "sabrina".into(),
    });
    assert_eq!(
        recents(&vm2),
        ["espresso"],
        "a swipe forgets one term, any case"
    );
    vm2.send(SearchIntent::ClearRecents);
    assert!(recents(&vm2).is_empty());
    let (vm3, _sink) = search(&again);
    assert!(recents(&vm3).is_empty(), "clearing is stored");
}

#[test]
fn a_song_hit_plays_the_songs_of_the_results_from_there() {
    let (rig, _s) = rig_with(source());
    let (vm, sink) = search(&rig);
    type_text(&rig, &vm, "s");
    vm.send(SearchIntent::PlaySong { id: "t3".into() });
    let request = &sink.requests()[0];
    assert_eq!(request.tracks[request.start].id, "t3");
    assert_eq!(request.collection.title, "s");
}

#[test]
fn a_song_hit_plays_next_or_joins_the_queue_alone() {
    let (rig, _s) = rig_with(source());
    let (vm, sink) = search(&rig);
    type_text(&rig, &vm, "s");
    vm.send(SearchIntent::SongPlayNext { id: "t3".into() });
    vm.send(SearchIntent::SongAddToQueue { id: "t3".into() });
    vm.send(SearchIntent::SongPlayNext { id: "nope".into() });
    assert_eq!(
        sink.enqueued(),
        vec![
            (vec!["t3".to_owned()], true),
            (vec!["t3".to_owned()], false)
        ]
    );
    assert!(sink.requests().is_empty());
}

#[test]
fn a_song_hit_starts_a_mix_of_songs_like_it() {
    let (rig, _s) = rig_with(source());
    let (vm, sink) = search(&rig);
    type_text(&rig, &vm, "s");
    vm.send(SearchIntent::SongMix { id: "t3".into() });
    vm.send(SearchIntent::SongMix { id: "nope".into() });
    rig.spawner.run_all();
    let requests = sink.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tracks[0].id, "t3");
}

#[test]
fn the_search_says_when_a_mix_or_a_heart_did_not_come_through() {
    let (rig, source) = rig_with(source().without_song_mix());
    let (vm, sink) = search(&rig);
    type_text(&rig, &vm, "s");
    vm.send(SearchIntent::SongMix { id: "t3".into() });
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    assert_eq!(
        vm.view().notice.as_deref(),
        Some("Zu diesem Song gibt es keinen Mix.")
    );
    vm.send(SearchIntent::DismissNotice);
    assert_eq!(vm.view().notice, None);

    source.fail_call(
        "set_favourite",
        Some(swiftly_music::MusicError::Http { status: 500 }),
    );
    vm.send(SearchIntent::ToggleFavourite { id: "t3".into() });
    rig.spawner.run_all();
    assert!(vm.view().notice.is_some(), "a refused heart is told");
    type_text(&rig, &vm, "sa");
    assert_eq!(vm.view().notice, None, "gone with the next term");
}

#[test]
fn a_library_song_plays_next_or_joins_the_queue_alone() {
    let (rig, _source) = rig_with(source());
    let (vm, sink) = library(&rig);
    vm.send(LibraryIntent::SongPlayNext { id: "t2".into() });
    assert!(
        sink.enqueued().is_empty(),
        "the songs list is not loaded yet"
    );
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    vm.send(LibraryIntent::SongPlayNext { id: "t2".into() });
    vm.send(LibraryIntent::SongAddToQueue { id: "t1".into() });
    vm.send(LibraryIntent::SongAddToQueue { id: "nope".into() });
    assert_eq!(
        sink.enqueued(),
        vec![
            (vec!["t2".to_owned()], true),
            (vec!["t1".to_owned()], false)
        ]
    );
    assert!(sink.requests().is_empty());
}

#[test]
fn the_downloaded_page_lists_what_lies_on_the_device_and_says_how_far_a_load_is() {
    use swiftly_music::MockSource;
    use swiftly_music::model::{CollectionKind, CollectionRef, Track};
    use swiftly_music::offline::{Directory, StoredFile};
    use swiftly_music::source::PlayKind;
    use swiftly_music_vm::{DownloadedIntent, DownloadedScreen, DownloadedVm};
    let (rig, _s) = rig_with(MockSource::new(
        swiftly_music::model::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "anna"),
        "anna",
    ));
    let vm = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    assert_eq!(vm.view().screen, DownloadedScreen::Loading);
    vm.send(DownloadedIntent::Load);
    assert!(matches!(vm.view().screen, DownloadedScreen::Empty { .. }));

    let store = rig.core.active_store().expect("store");
    let tracks: Vec<Track> = (1..=3)
        .map(|i| Track::new(format!("t{i}"), format!("Song {i}")))
        .collect();
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks.clone(),
        5,
    );
    dir.record(StoredFile {
        track: tracks[0].clone(),
        path: "t1.mp3".into(),
        size: 2_000,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 6,
    });
    store.save_offline(&dir).expect("save");
    vm.send(DownloadedIntent::Load);
    let view = vm.view();
    assert_eq!(view.used_bytes, 2_000);
    let DownloadedScreen::Loaded { rows } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Alpha");
    assert_eq!(rows[0].line.as_deref(), Some("1 von 3 Songs"));
}

#[test]
fn the_downloaded_page_marks_what_lies_there_whole_and_only_that() {
    use swiftly_music::model::{CollectionKind, CollectionRef, Track};
    use swiftly_music::offline::{Directory, StoredFile};
    use swiftly_music::source::PlayKind;
    use swiftly_music_vm::{DownloadedIntent, DownloadedScreen, DownloadedVm};
    let (rig, _s) = rig_with(source());
    let tracks: Vec<Track> = (1..=3)
        .map(|i| Track::new(format!("t{i}"), format!("Song {i}")))
        .collect();
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "whole", "Ganz"),
        tracks[..1].to_vec(),
        5,
    );
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "half", "Halb"),
        tracks[..2].to_vec(),
        6,
    );
    dir.add_collection(
        CollectionRef::new(CollectionKind::Playlist, "none", "Nichts"),
        tracks[2..].to_vec(),
        7,
    );
    dir.record(StoredFile {
        track: tracks[0].clone(),
        path: "t1.mp3".into(),
        size: 2_000,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 8,
    });
    rig.core
        .active_store()
        .expect("store")
        .save_offline(&dir)
        .expect("save");
    let vm = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    vm.send(DownloadedIntent::Load);
    let view = vm.view();
    let DownloadedScreen::Loaded { rows } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    let mark = |id: &str| rows.iter().find(|r| r.id == id).expect(id).downloaded;
    assert!(mark("whole"), "{rows:?}");
    assert!(!mark("half"), "{rows:?}");
    assert!(!mark("none"), "{rows:?}");
}

#[test]
fn the_downloaded_page_says_how_long_a_collection_runs() {
    use swiftly_music::model::{CollectionKind, CollectionRef, Track};
    use swiftly_music::offline::Directory;
    use swiftly_music_vm::{DownloadedIntent, DownloadedScreen, DownloadedVm};
    let (rig, _s) = rig_with(source());
    let track = |id: &str, secs: Option<f64>| Track {
        duration_secs: secs,
        ..Track::new(id, format!("Song {id}"))
    };
    let both = vec![track("t1", Some(200.0)), track("t2", Some(100.0))];
    let gap = vec![track("t1", Some(200.0)), track("t3", None)];
    let mut dir = Directory::new();
    for (kind, id, tracks) in [
        (CollectionKind::Album, "a", both.clone()),
        (CollectionKind::Playlist, "p", both),
        (CollectionKind::Album, "gap", gap),
    ] {
        dir.add_collection(CollectionRef::new(kind, id, id), tracks, 5);
    }
    rig.core
        .active_store()
        .expect("store")
        .save_offline(&dir)
        .expect("save");
    let vm = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    vm.send(DownloadedIntent::Load);
    let view = vm.view();
    let DownloadedScreen::Loaded { rows } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    let secs = |id: &str| rows.iter().find(|r| r.id == id).expect(id).duration_secs;
    assert_eq!(secs("a"), Some(300.0));
    assert_eq!(secs("p"), Some(300.0));
    assert_eq!(secs("gap"), None, "a song without a length: no half sum");
}

fn hearts(view: &impl std::fmt::Debug) -> usize {
    format!("{view:?}").matches("favourite: true").count()
}

#[test]
fn a_heart_on_a_song_hit_goes_to_the_server_and_flips_the_row() {
    let (rig, source) = rig_with(source());
    let (vm, _sink) = search(&rig);
    type_text(&rig, &vm, "s");
    let before = hearts(&*vm.view());
    vm.send(SearchIntent::ToggleFavourite { id: "t3".into() });
    vm.send(SearchIntent::ToggleFavourite { id: "nope".into() });
    rig.spawner.run_all();
    let calls = source.calls();
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("set_favourite track:t3")),
        "{calls:?}"
    );
    assert_ne!(hearts(&*vm.view()), before, "the row flipped");
}

#[test]
fn a_heart_on_a_library_song_row_goes_to_the_server_and_flips_the_row() {
    let (rig, source) = rig_with(source());
    let (vm, _sink) = library(&rig);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    let before = hearts(&*vm.view());
    vm.send(LibraryIntent::ToggleFavourite { id: "t3".into() });
    rig.spawner.run_all();
    let calls = source.calls();
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("set_favourite track:t3")),
        "{calls:?}"
    );
    assert_ne!(hearts(&*vm.view()), before, "the row flipped");
}

#[test]
fn the_number_of_the_lieblingssongs_follows_every_heart() {
    let (rig, source) = rig_with(source());
    let (library, _sink) = library(&rig);
    let (search, _sink) = search(&rig);
    type_text(&rig, &search, "s");
    let line = || library.view().pinned[0].line.clone().expect("line");
    assert_eq!(line(), "1 Song");
    // On another screen, and before the server answers.
    search.send(SearchIntent::ToggleFavourite { id: "t3".into() });
    assert_eq!(line(), "2 Songs");
    rig.spawner.run_all();
    assert_eq!(line(), "2 Songs");
    library.send(LibraryIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(line(), "2 Songs", "the server counts the same");
    search.send(SearchIntent::ToggleFavourite { id: "t3".into() });
    rig.spawner.run_all();
    assert_eq!(line(), "1 Song");
    // Refused: the number goes back with the heart.
    source.fail_call(
        "set_favourite",
        Some(swiftly_music::MusicError::Http { status: 500 }),
    );
    search.send(SearchIntent::ToggleFavourite { id: "t3".into() });
    assert_eq!(line(), "2 Songs");
    rig.spawner.run_all();
    assert_eq!(line(), "1 Song");
}

/// Three songs in the server's order of adding, on a server that can sort them.
fn sorting_source() -> MockSource {
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_tracks(vec![
        Track::new("t3", "Neu"),
        Track::new("t1", "Alt"),
        Track::new("t2", "Mitte"),
    ])
}

#[test]
fn songs_can_be_sorted_where_the_server_can() {
    let (rig, source) = rig_with(sorting_source());
    let (vm, _sink) = library(&rig);
    let albums_before = vm.view().sort;
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    let menu = |vm: &LibraryVm<MockTransport>| -> Vec<(String, bool)> {
        let view = vm.view();
        let entry = |c: &swiftly_music_vm::SortChoice| (c.label.clone(), c.selected);
        view.sort_choices.iter().map(entry).collect()
    };
    let expected = |on: &str| {
        ["Zuletzt gehört", "Zuletzt hinzugefügt", "Name"].map(|l| (l.to_owned(), l == on))
    };
    assert_eq!(menu(&vm), expected("Name"));
    assert_eq!(row_titles(&vm), ["Alt", "Mitte", "Neu"]);

    vm.send(LibraryIntent::SetSort {
        sort: LibrarySort::RecentlyAdded,
    });
    assert!(matches!(vm.view().screen, LibraryScreen::Loading));
    rig.spawner.run_all();
    assert_eq!(menu(&vm), expected("Zuletzt hinzugefügt"));
    assert_eq!(vm.view().sort_label, "Zuletzt hinzugefügt");
    assert_eq!(row_titles(&vm), ["Neu", "Alt", "Mitte"]);

    // The same again asks nobody; the albums keep their own order.
    let asked = source.calls().len();
    vm.send(LibraryIntent::SetSort {
        sort: LibrarySort::RecentlyAdded,
    });
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), asked);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Albums,
    });
    assert_eq!(vm.view().sort, albums_before);

    // By name again: what was remembered shows at once, in that order.
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    vm.send(LibraryIntent::SetSort {
        sort: LibrarySort::Name,
    });
    rig.spawner.run_all();
    assert_eq!(row_titles(&vm), ["Alt", "Mitte", "Neu"]);
}

/// "Künstler" and "Jahr" are orders of the albums; the other lists stay by name and say so.
#[test]
fn albums_sort_by_artist_and_year_and_the_other_lists_say_name() {
    let album = |id: &str, title: &str, artist: &str, year: i32| Album {
        artist: Some(artist.to_owned()),
        year: Some(year),
        ..Album::new(id, title)
    };
    let source = sorting_source().with_albums(vec![
        album("a1", "Zebra", "Alba", 2020),
        album("a2", "Mitte", "Cora", 2023),
        album("a3", "Abend", "Bo", 2011),
    ]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = library(&rig);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Albums,
    });
    rig.spawner.run_all();
    let labels = |vm: &LibraryVm<MockTransport>| -> Vec<String> {
        let view = vm.view();
        view.sort_choices.iter().map(|c| c.label.clone()).collect()
    };
    let chosen = |vm: &LibraryVm<MockTransport>| -> Vec<String> {
        let view = vm.view();
        let on = view.sort_choices.iter().filter(|c| c.selected);
        on.map(|c| c.label.clone()).collect()
    };
    assert_eq!(
        labels(&vm),
        [
            "Zuletzt",
            "Zuletzt gehört",
            "Zuletzt hinzugefügt",
            "Name",
            "Künstler",
            "Jahr"
        ]
    );
    for (sort, label, titles) in [
        (LibrarySort::Artist, "Künstler", ["Zebra", "Abend", "Mitte"]),
        (LibrarySort::Year, "Jahr", ["Mitte", "Zebra", "Abend"]),
    ] {
        vm.send(LibraryIntent::SetSort { sort });
        rig.spawner.run_all();
        assert_eq!(vm.view().sort_label, label);
        assert_eq!(chosen(&vm), [label]);
        assert_eq!(row_titles(&vm), titles);
    }
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Artists,
    });
    rig.spawner.run_all();
    assert_eq!(
        labels(&vm),
        ["Zuletzt", "Zuletzt gehört", "Zuletzt hinzugefügt", "Name"]
    );
    assert_eq!(vm.view().sort_label, "Name");
    assert_eq!(chosen(&vm), ["Name"]);
}

#[test]
fn songs_from_the_device_offer_no_order_of_the_server() {
    let (rig, _source) = rig_with(sorting_source());
    let (vm, _sink) = library(&rig);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    vm.send(LibraryIntent::SetSort {
        sort: LibrarySort::RecentlyAdded,
    });
    rig.spawner.run_all();
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    let view = vm.view();
    assert!(view.sort_choices.is_empty());
    assert_eq!(view.sort, LibrarySort::Name);
}
