#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{NOW, RecordingSink, Rig, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Album, Artist, Audiobook, CollectionKind, CollectionRef, ImageRef, Playlist, SourceKind, Track,
};
use swiftly_music::offline::{Directory, StoredFile};
use swiftly_music::source::{AudiobookDetail, PlayKind, PlaylistDetail};
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    AutoBrowseVm, AutoIntent, AutoLimits, AutoListState, AutoListView, AutoNode, AutoNodeKind,
    AutoTabIcon,
};
use swiftly_net::{ErrorKind, MockTransport};

fn track(id: &str, album: &str, number: u32, favourite: bool) -> Track {
    Track {
        artist: Some("Anna".into()),
        artist_id: Some("ar1".into()),
        album_id: Some(album.into()),
        track_number: Some(number),
        image: Some(ImageRef::new(album)),
        favourite,
        ..Track::new(id, format!("Song {id}"))
    }
}

fn album(n: usize) -> Album {
    Album {
        artist: Some("Anna".into()),
        artist_id: Some("ar1".into()),
        image: Some(ImageRef::new(format!("a{n:03}"))),
        last_played: Some(NOW - n as i64 * 1000),
        ..Album::new(format!("a{n:03}"), format!("Album {n:03}"))
    }
}

/// `albums` albums (`a000` ...), the first with three tracks (`t1` a favourite), one playlist of
/// two of them, one artist.
fn source(albums: usize) -> MockSource {
    MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums((0..albums).map(album).collect())
    .with_artists(vec![Artist {
        album_count: Some(albums as u32),
        image: Some(ImageRef::new("k1")),
        ..Artist::new("ar1", "Anna")
    }])
    .with_tracks(vec![
        track("t1", "a000", 1, true),
        track("t2", "a000", 2, false),
        track("t3", "a000", 3, false),
    ])
    .with_playlists(vec![PlaylistDetail::with_positions(
        Playlist {
            track_count: Some(2),
            ..Playlist::new("p1", "Road trip")
        },
        vec![track("t3", "a000", 3, false), track("t1", "a000", 1, true)],
    )])
}

fn vm(rig: &Rig) -> (AutoBrowseVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = AutoBrowseVm::new(rig.core.clone(), Locale::parse("de"), sink.clone());
    (vm, sink)
}

/// The tree with the audiobooks switched on.
fn vm_with_books(rig: &Rig) -> (AutoBrowseVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = AutoBrowseVm::with_audiobooks(rig.core.clone(), Locale::parse("de"), sink.clone());
    (vm, sink)
}

fn open(rig: &Rig, vm: &AutoBrowseVm<MockTransport>, node: &str) -> AutoListView {
    vm.send(AutoIntent::Open { node: node.into() });
    rig.spawner.run_all();
    vm.list(node)
}

fn nodes(view: &AutoListView) -> Vec<AutoNode> {
    match &view.state {
        AutoListState::Ready { nodes, .. } => nodes.clone(),
        other => panic!("expected Ready, got {other:?}"),
    }
}

fn titles(view: &AutoListView) -> Vec<String> {
    nodes(view).into_iter().map(|n| n.title).collect()
}

fn limits(max_tabs: u32, max_items: u32) -> AutoLimits {
    AutoLimits {
        max_tabs,
        max_items,
        artwork_px: 200,
    }
}

fn offline_net() -> MusicError {
    MusicError::Net(ErrorKind::Network { code: -1009 })
}

// ---- the shape of the tree

#[test]
fn the_root_has_three_tabs_and_the_library_lists_its_folders() {
    let (rig, _s) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    let root = vm.root();
    assert!(root.online && root.notice.is_none());
    let tabs: Vec<_> = root
        .tabs
        .iter()
        .map(|t| (t.id.as_str(), t.title.as_str(), t.icon))
        .collect();
    assert_eq!(
        tabs,
        [
            ("tab:start", "Start", AutoTabIcon::Start),
            ("tab:library", "Bibliothek", AutoTabIcon::Library),
            ("tab:downloaded", "Geladen", AutoTabIcon::Downloaded),
        ]
    );
    assert!(matches!(
        vm.list("tab:library").state,
        AutoListState::Loading
    ));
    let library = open(&rig, &vm, "tab:library");
    assert_eq!(library.title, "Bibliothek");
    assert_eq!(
        titles(&library),
        ["Playlists", "Alben", "Künstler", "Lieblingssongs"]
    );
    let folders = nodes(&library);
    assert!(folders.iter().all(|n| n.kind == AutoNodeKind::Folder));
    assert_eq!(
        folders.iter().map(|n| n.playable).collect::<Vec<_>>(),
        [false, false, false, true],
        "only Lieblingssongs plays from the library list"
    );
}

#[test]
fn audiobooks_join_the_library_when_the_account_has_them() {
    let book = AudiobookDetail {
        audiobook: Audiobook {
            id: "b1".into(),
            title: "Dune".into(),
            author: Some("Frank Herbert".into()),
            ..Audiobook::default()
        },
        parts: vec![Track::new("p1", "Teil 1")],
    };
    let (rig, _s) = rig_with(source(1).with_audiobooks(vec![book]));
    let (hidden, _) = vm(&rig);
    assert!(
        !titles(&open(&rig, &hidden, "tab:library")).contains(&"Hörbücher".to_owned()),
        "hidden in the app for now"
    );
    let (vm, sink) = vm_with_books(&rig);
    assert_eq!(
        titles(&open(&rig, &vm, "tab:library"))
            .last()
            .map(String::as_str),
        Some("Hörbücher")
    );
    let books = open(&rig, &vm, "lib:audiobooks");
    let row = &nodes(&books)[0];
    assert_eq!(
        (row.title.as_str(), row.subtitle.as_deref()),
        ("Dune", Some("Frank Herbert"))
    );
    vm.send(AutoIntent::Play {
        node: row.id.clone(),
    });
    rig.spawner.run_all();
    assert_eq!(sink.requests()[0].tracks[0].id, "p1");
}

#[test]
fn start_shows_what_was_heard_then_the_mixes() {
    let (rig, _s) = rig_with(source(3));
    let store = rig.core.active_store().expect("store");
    store.remember_recent(
        CollectionRef::new(CollectionKind::Playlist, "p1", "Road trip"),
        NOW + 1,
    );
    let (vm, _sink) = vm(&rig);
    let start = open(&rig, &vm, "tab:start");
    let rows = nodes(&start);
    let heard: Vec<_> = rows
        .iter()
        .take(4)
        .map(|n| (n.title.as_str(), n.subtitle.as_deref()))
        .collect();
    assert_eq!(
        heard,
        [
            ("Road trip", Some("Playlist")),
            ("Album 000", Some("Album")),
            ("Album 001", Some("Album")),
            ("Album 002", Some("Album")),
        ]
    );
    assert_eq!(rows[0].id, "playlist:p1");
    let mix = rows.last().expect("a mix row");
    assert_eq!(
        (mix.title.as_str(), mix.subtitle.as_deref()),
        ("Anna", Some("Künstler-Mix"))
    );
    assert!(mix.playable && mix.kind == AutoNodeKind::Folder);
    assert!(rows.iter().all(|n| !n.explicit));
}

#[test]
fn an_album_lists_zufaellig_and_its_songs() {
    let (rig, _s) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    let view = open(&rig, &vm, "album:a000");
    assert_eq!(view.title, "Album 000");
    let rows = nodes(&view);
    assert_eq!(
        rows.iter()
            .map(|n| (n.kind, n.title.as_str()))
            .collect::<Vec<_>>(),
        [
            (AutoNodeKind::Shuffle, "Zufällig"),
            (AutoNodeKind::Song, "Song t1"),
            (AutoNodeKind::Song, "Song t2"),
            (AutoNodeKind::Song, "Song t3"),
        ]
    );
    assert_eq!(rows[0].id, "album:a000/shuffle");
    assert_eq!(rows[1].id, "album:a000/t:0");
    assert_eq!(rows[1].subtitle.as_deref(), Some("Anna"));
    // Playlist and Lieblingssongs shuffle too; a mix does not.
    assert_eq!(
        nodes(&open(&rig, &vm, "playlist:p1"))[0].kind,
        AutoNodeKind::Shuffle
    );
    assert_eq!(
        nodes(&open(&rig, &vm, "favourites"))[0].kind,
        AutoNodeKind::Shuffle
    );
    assert_eq!(
        nodes(&open(&rig, &vm, "mix:k:ar1"))[0].kind,
        AutoNodeKind::Song
    );
}

#[test]
fn an_artist_lists_zufaellig_and_its_albums() {
    let (rig, _s) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    let rows = nodes(&open(&rig, &vm, "artist:ar1"));
    assert_eq!(rows[0].kind, AutoNodeKind::Shuffle);
    assert_eq!(rows.len(), 4);
    assert!(rows[1..].iter().all(|n| n.kind == AutoNodeKind::Folder));
}

// ---- limits and paging

#[test]
fn the_limits_of_the_car_are_honoured_and_long_lists_page() {
    let (rig, source) = rig_with(source(11));
    let (vm, _sink) = vm(&rig);
    vm.send(AutoIntent::SetLimits {
        limits: limits(2, 6),
    });
    assert_eq!(vm.root().tabs.len(), 2, "tabs follow the limit");

    let first = open(&rig, &vm, "lib:albums");
    let rows = nodes(&first);
    assert_eq!(rows.len(), 5, "four albums and Mehr");
    assert_eq!(rows[4].kind, AutoNodeKind::PageNext);
    assert_eq!(rows[4].id, "lib:albums@1");
    assert_eq!(rows[0].title, "Album 000");

    let second = open(&rig, &vm, "lib:albums@1");
    let rows = nodes(&second);
    assert_eq!(rows.len(), 6, "Zurück, four albums, Mehr");
    assert_eq!(rows[0].kind, AutoNodeKind::PageBack);
    assert_eq!(rows[0].id, "lib:albums");
    assert_eq!(rows[1].title, "Album 004");
    assert_eq!(rows[5].id, "lib:albums@2");

    let third = open(&rig, &vm, "lib:albums@2");
    let rows = nodes(&third);
    assert_eq!(rows.len(), 4, "Zurück and the last three albums, no Mehr");
    assert_eq!(rows[3].title, "Album 010");
    assert!(rows.iter().all(|n| n.kind != AutoNodeKind::PageNext));
    assert_eq!(
        source.calls().iter().filter(|c| *c == "albums").count(),
        1,
        "one request served all three pages"
    );
}

#[test]
fn a_song_list_pages_with_zufaellig_on_the_first_page_only() {
    let (rig, _s) = rig_with(source(3));
    let (vm, sink) = vm(&rig);
    vm.send(AutoIntent::SetLimits {
        limits: limits(4, 4),
    });
    // Two songs per page: Zufällig, t1, t2 and Mehr fill the first page.
    let first = nodes(&open(&rig, &vm, "album:a000"));
    assert_eq!(
        first.iter().map(|n| n.kind).collect::<Vec<_>>(),
        [
            AutoNodeKind::Shuffle,
            AutoNodeKind::Song,
            AutoNodeKind::Song,
            AutoNodeKind::PageNext
        ]
    );
    let second = nodes(&open(&rig, &vm, "album:a000@1"));
    assert_eq!(
        second.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(),
        ["Zurück", "Song t3"]
    );
    // The song on page two still starts the whole album from that song.
    vm.send(AutoIntent::Play {
        node: second[1].id.clone(),
    });
    let request = &sink.requests()[0];
    assert_eq!((request.tracks.len(), request.start), (3, 2));
}

#[test]
fn a_page_far_down_loads_the_server_pages_up_to_it() {
    let (rig, source) = rig_with(source(230));
    let (vm, _sink) = vm(&rig);
    vm.send(AutoIntent::SetLimits {
        limits: limits(4, 102),
    });
    let third = open(&rig, &vm, "lib:albums@2");
    let rows = nodes(&third);
    assert_eq!(rows.len(), 31, "Zurück and the last thirty albums");
    assert_eq!(rows[1].title, "Album 200");
    assert_eq!(source.calls().iter().filter(|c| *c == "albums").count(), 3);
}

#[test]
fn a_tiny_limit_still_gives_a_list_without_paging_rows() {
    let (rig, _s) = rig_with(source(5));
    let (vm, _sink) = vm(&rig);
    vm.send(AutoIntent::SetLimits {
        limits: limits(0, 2),
    });
    assert_eq!(vm.root().tabs.len(), 1);
    let rows = nodes(&open(&rig, &vm, "lib:albums"));
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|n| n.kind == AutoNodeKind::Folder));
}

#[test]
fn the_cover_comes_at_the_size_the_car_asks_for() {
    let (rig, _s) = rig_with(source(2));
    let (vm, _sink) = vm(&rig);
    let url = |vm: &AutoBrowseVm<MockTransport>| {
        nodes(&vm.list("lib:albums"))[0]
            .artwork_url
            .clone()
            .expect("cover")
    };
    open(&rig, &vm, "lib:albums");
    assert!(url(&vm).ends_with("edge=300"), "200 px takes the 300 tier");
    vm.send(AutoIntent::SetLimits {
        limits: AutoLimits {
            artwork_px: 100,
            ..AutoLimits::default()
        },
    });
    assert!(url(&vm).ends_with("edge=120"));
    vm.send(AutoIntent::SetLimits {
        limits: AutoLimits {
            artwork_px: 5000,
            ..AutoLimits::default()
        },
    });
    assert!(url(&vm).ends_with("edge=1200"), "the largest there is");
}

// ---- offline

fn download(rig: &Rig) {
    let store = rig.core.active_store().expect("store");
    let tracks = vec![
        track("t1", "a000", 1, true),
        track("t2", "a000", 2, false),
        track("t3", "a000", 3, false),
    ];
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a000", "Album 000"),
        tracks.clone(),
        5,
    );
    for t in &tracks[..2] {
        dir.record(StoredFile {
            track: t.clone(),
            path: format!("{}.mp3", t.id),
            size: 1_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 6,
        });
    }
    store.save_offline(&dir).expect("save");
}

#[test]
fn without_a_network_only_what_is_downloaded_shows_and_nothing_is_asked() {
    let (rig, source) = rig_with(source(3));
    download(&rig);
    let store = rig.core.active_store().expect("store");
    store.remember_recent(
        CollectionRef::new(CollectionKind::Album, "a000", "Album 000"),
        NOW,
    );
    store.remember_recent(
        CollectionRef::new(CollectionKind::Album, "a001", "Album 001"),
        NOW + 1,
    );
    let (vm, sink) = vm(&rig);
    vm.send(AutoIntent::SetOnline { online: false });
    let root = vm.root();
    assert!(!root.online);
    assert_eq!(
        root.tabs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["tab:downloaded", "tab:start", "tab:library"],
        "Geladen comes first"
    );

    let downloaded = open(&rig, &vm, "tab:downloaded");
    let rows = nodes(&downloaded);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].id.as_str(), rows[0].title.as_str()),
        ("dl/album:a000", "Album 000")
    );
    assert!(matches!(
        downloaded.state,
        AutoListState::Ready {
            device_only: true,
            ..
        }
    ));

    // Start: only the heard album that is on the device, no mixes.
    let start = nodes(&open(&rig, &vm, "tab:start"));
    assert_eq!(
        start.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(),
        ["Album 000"]
    );
    // The library: Playlists and Alben only, and the albums are the downloaded ones.
    assert_eq!(
        titles(&open(&rig, &vm, "tab:library")),
        ["Playlists", "Alben"]
    );
    assert_eq!(titles(&open(&rig, &vm, "lib:albums")), ["Album 000"]);
    assert!(matches!(
        open(&rig, &vm, "lib:playlists").state,
        AutoListState::Offline { .. }
    ));
    // The album: only the two songs that are on the device.
    let album = nodes(&open(&rig, &vm, "dl/album:a000"));
    assert_eq!(
        album.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(),
        ["Zufällig", "Song t1", "Song t2"]
    );
    vm.send(AutoIntent::Play {
        node: album[2].id.clone(),
    });
    let request = &sink.requests()[0];
    assert_eq!(
        request
            .tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["t1", "t2"]
    );
    assert_eq!((request.start, request.shuffle), (1, false));
    assert_eq!(request.collection.key(), "album:a000");

    let asked = source.calls();
    assert!(
        !asked.iter().any(|c| c.starts_with("albums")
            || c.starts_with("album ")
            || c.starts_with("recently")
            || c.starts_with("playlists")),
        "no network use: {asked:?}"
    );
}

#[test]
fn offline_with_nothing_downloaded_says_so_and_coming_back_online_forgets_the_lists() {
    let (rig, _s) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    vm.send(AutoIntent::SetOnline { online: false });
    match open(&rig, &vm, "tab:start").state {
        AutoListState::Offline {
            title,
            text,
            retry_label,
        } => {
            assert_eq!(title, "Kein Netz");
            assert_eq!(text, "Ohne Netz gibt es hier nur geladene Musik.");
            assert_eq!(retry_label, "Erneut versuchen");
        }
        other => panic!("expected Offline, got {other:?}"),
    }
    match open(&rig, &vm, "tab:downloaded").state {
        AutoListState::Empty { title, .. } => assert_eq!(title, "Noch nichts geladen"),
        other => panic!("expected Empty, got {other:?}"),
    }
    let before = vm.version();
    vm.send(AutoIntent::SetOnline { online: true });
    assert!(vm.version() > before);
    assert!(matches!(vm.list("tab:start").state, AutoListState::Loading));
    assert!(matches!(
        open(&rig, &vm, "tab:start").state,
        AutoListState::Ready { .. }
    ));
}

#[test]
fn a_dead_network_is_offline_and_a_server_refusal_an_error_and_retry_loads_again() {
    let (rig, source) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    source.fail_with(Some(offline_net()));
    assert!(matches!(
        open(&rig, &vm, "lib:playlists").state,
        AutoListState::Offline { .. }
    ));
    source.fail_with(Some(MusicError::NotFound));
    vm.send(AutoIntent::Retry {
        node: "lib:playlists".into(),
    });
    rig.spawner.run_all();
    match vm.list("lib:playlists").state {
        AutoListState::Error {
            message,
            retry_label,
        } => {
            assert_eq!(message, "Das gibt es auf dem Server nicht.");
            assert_eq!(retry_label, "Erneut versuchen");
        }
        other => panic!("expected Error, got {other:?}"),
    }
    source.fail_with(None);
    vm.send(AutoIntent::Retry {
        node: "lib:playlists".into(),
    });
    rig.spawner.run_all();
    assert_eq!(titles(&vm.list("lib:playlists")), ["Road trip"]);
}

#[test]
fn an_empty_library_says_so() {
    let (rig, _s) = rig_with(source(0));
    let (vm, _sink) = vm(&rig);
    match open(&rig, &vm, "lib:albums").state {
        AutoListState::Empty { title, .. } => assert_eq!(title, "Hier ist noch nichts"),
        other => panic!("expected Empty, got {other:?}"),
    }
}

#[test]
fn signed_out_there_are_no_tabs_but_a_word() {
    let rig = Rig::new(MockTransport::new());
    let (vm, _sink) = vm(&rig);
    let root = vm.root();
    assert!(root.tabs.is_empty());
    assert_eq!(root.notice.as_deref(), Some("Melde dich in der App an."));
}

// ---- playing

fn ids(tracks: &[Track]) -> Vec<&str> {
    tracks.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn a_song_starts_its_album_from_that_song_and_zufaellig_shuffles_it() {
    let (rig, _s) = rig_with(source(3));
    let (vm, sink) = vm(&rig);
    let rows = nodes(&open(&rig, &vm, "album:a000"));
    vm.send(AutoIntent::Play {
        node: rows[3].id.clone(),
    });
    vm.send(AutoIntent::Play {
        node: rows[0].id.clone(),
    });
    vm.send(AutoIntent::Play {
        node: "album:a000".into(),
    });
    let requests = sink.requests();
    assert_eq!(requests.len(), 3);
    for r in &requests {
        assert_eq!(ids(&r.tracks), ["t1", "t2", "t3"]);
        assert_eq!(r.collection.key(), "album:a000");
    }
    assert_eq!((requests[0].start, requests[0].shuffle), (2, false));
    assert_eq!((requests[1].start, requests[1].shuffle), (0, true));
    assert_eq!((requests[2].start, requests[2].shuffle), (0, false));
}

#[test]
fn a_folder_nobody_opened_loads_its_tracks_and_plays_them() {
    let (rig, _s) = rig_with(source(3));
    let (vm, sink) = vm(&rig);
    for (played, node) in ["playlist:p1", "favourites", "artist:ar1", "mix:k:ar1"]
        .into_iter()
        .enumerate()
    {
        vm.send(AutoIntent::Play { node: node.into() });
        assert_eq!(
            sink.requests().len(),
            played,
            "the tracks are asked for first"
        );
        rig.spawner.run_all();
    }
    let requests = sink.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(ids(&requests[0].tracks), ["t3", "t1"]);
    assert_eq!(requests[0].collection.key(), "playlist:p1");
    assert_eq!(ids(&requests[1].tracks), ["t1"]);
    assert_eq!(requests[1].collection.key(), "playlist:favourites");
    assert_eq!(requests[2].collection.key(), "artist:ar1");
    assert!(!requests[2].shuffle);
    assert_eq!(requests[3].collection.key(), "artist:ar1");
    assert_eq!(requests[3].tracks.len(), 3);
}

#[test]
fn zufaellig_on_an_artist_shuffles_all_its_songs() {
    let (rig, source) = rig_with(source(3));
    let (vm, sink) = vm(&rig);
    vm.send(AutoIntent::Play {
        node: "artist:ar1/shuffle".into(),
    });
    rig.spawner.run_all();
    let request = &sink.requests()[0];
    assert!(request.shuffle);
    assert_eq!(ids(&request.tracks), ["t1", "t2", "t3"]);
    assert!(source.calls().iter().any(|c| c.starts_with("all_tracks")));
}

#[test]
fn a_mix_of_the_start_tab_plays_and_a_false_node_does_nothing() {
    let (rig, _s) = rig_with(source(3));
    let (vm, sink) = vm(&rig);
    let rows = nodes(&open(&rig, &vm, "tab:start"));
    let mix = rows
        .iter()
        .find(|n| n.id.starts_with("mix:"))
        .expect("a mix");
    vm.send(AutoIntent::Play {
        node: mix.id.clone(),
    });
    for node in ["", "nonsense", "album:a000/t:x", "tab:start"] {
        vm.send(AutoIntent::Play { node: node.into() });
    }
    rig.spawner.run_all();
    // A row that is not there any more is a new wish, but nothing plays from it.
    vm.send(AutoIntent::Play {
        node: "album:a000/t:99".into(),
    });
    rig.spawner.run_all();
    let requests = sink.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0].collection.title, "Anna");
    assert_eq!(requests[0].tracks.len(), 3);
}

#[test]
fn the_playing_marker_follows_the_player() {
    let (rig, _s) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    open(&rig, &vm, "album:a000");
    open(&rig, &vm, "lib:albums");
    let playing =
        |node: &str| -> Vec<bool> { nodes(&vm.list(node)).iter().map(|n| n.playing).collect() };
    assert_eq!(playing("album:a000"), [false; 4]);
    let seen = vm.version();
    vm.send(AutoIntent::SetPlaying {
        track_id: Some("t2".into()),
        collection: Some("album:a000".into()),
    });
    assert!(vm.version() > seen);
    assert_eq!(playing("album:a000"), [false, false, true, false]);
    assert_eq!(playing("lib:albums"), [true, false, false]);
    let seen = vm.version();
    vm.send(AutoIntent::SetPlaying {
        track_id: Some("t2".into()),
        collection: Some("album:a000".into()),
    });
    assert_eq!(vm.version(), seen, "the same marker rings nothing");
}

#[test]
fn a_reset_forgets_every_list_and_late_answers() {
    let (rig, source) = rig_with(source(3));
    let (vm, _sink) = vm(&rig);
    open(&rig, &vm, "lib:albums");
    vm.send(AutoIntent::Reset);
    assert!(matches!(
        vm.list("lib:albums").state,
        AutoListState::Loading
    ));
    // An answer that was on its way when the account changed is dropped.
    vm.send(AutoIntent::Open {
        node: "lib:playlists".into(),
    });
    vm.send(AutoIntent::Reset);
    rig.spawner.run_all();
    assert!(matches!(
        vm.list("lib:playlists").state,
        AutoListState::Loading
    ));
    let before = source.calls().len();
    open(&rig, &vm, "lib:albums");
    assert!(source.calls().len() > before);
}

#[test]
fn an_audiobook_row_carries_length_parts_and_progress_and_weiterhoeren_resumes() {
    let mut part2 = Track::new("p2", "Teil 2");
    part2.is_audiobook_part = true;
    part2.resume_secs = Some(95.0);
    let mut part1 = Track::new("p1", "Teil 1");
    part1.is_audiobook_part = true;
    let book = AudiobookDetail {
        audiobook: Audiobook {
            id: "b1".into(),
            title: "Dune".into(),
            author: Some("Frank Herbert".into()),
            duration_secs: Some(7_200.0),
            year: Some(1965),
            part_count: Some(2),
            progress_secs: Some(3_695.4),
            resume_part: Some(1),
            ..Audiobook::default()
        },
        parts: vec![part1, part2],
    };
    let (rig, _s) = rig_with(source(1).with_audiobooks(vec![book]));
    let (vm, sink) = vm(&rig);
    let rows = nodes(&open(&rig, &vm, "lib:audiobooks"));
    let book = rows[0].book.clone().expect("book facts");
    assert_eq!(
        (
            book.duration_secs,
            book.year,
            book.parts,
            book.progress_secs
        ),
        (7_200, Some(1965), 2, 3_695)
    );
    assert_eq!((book.finished, book.resume_part), (false, Some(1)));
    vm.send(AutoIntent::Play {
        node: rows[0].id.clone(),
    });
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(played.len(), 1);
    assert_eq!(
        played[0].start, 1,
        "Weiterhören starts in the part with the saved place"
    );
}
