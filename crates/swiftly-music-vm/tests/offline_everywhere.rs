#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]
//! Offline shows only what is loaded, everywhere: the library (artists and songs from the files, the
//! quiet line, the small mark), the setting "Nur Heruntergeladenes", the offline search and the
//! offline start page's button.

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use common::{RecordingSink, Rig, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Album, Artist, CollectionKind, CollectionRef, Playlist, SourceKind, Track,
};
use swiftly_music::offline::{Directory, StoredFile};
use swiftly_music::source::{PlayKind, PlaylistDetail};
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    AlbumIntent, AlbumScreen, AlbumVm, ArtistIntent, ArtistScreen, ArtistVm, EditState, EntityRow,
    GenreIntent, GenreScreen, GenreVm, ListEnd, PlaySink, TrackListIntent, TrackListScreen,
    TrackListTarget, TrackListVm,
};
use swiftly_music_vm::{
    LibraryCapsule, LibraryIntent, LibraryScreen, LibraryVm, MusicSettingsIntent, SearchIntent,
    SearchScreen, SearchVm, Sleeper, StartIntent, StartStatus, StartVm,
};
use swiftly_net::MockTransport;

fn song(id: &str, title: &str, artist: (&str, &str), album: (&str, &str)) -> Track {
    Track {
        artist: Some(artist.1.into()),
        artists: vec![artist.1.into()],
        artist_id: Some(artist.0.into()),
        album: Some(album.1.into()),
        album_id: Some(album.0.into()),
        ..Track::new(id, title)
    }
}

fn server() -> MockSource {
    MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        Album::new("a1", "Alpha"),
        Album::new("a2", "Zebra"),
        Album::new("a3", "Mond"),
    ])
    .with_tracks(vec![
        song("t1", "Eins", ("k1", "Kira"), ("a1", "Alpha")),
        song("t2", "Zwei", ("k1", "Kira"), ("a1", "Alpha")),
        song("t3", "Drei", ("k2", "Zorro"), ("a2", "Zebra")),
    ])
}

/// Album "Alpha" (t1, t2 by Kira) is whole on the device; "Mond" (t4) is only half there.
fn download(rig: &Rig) {
    let store = rig.core.active_store().expect("store");
    let t1 = song("t1", "Eins", ("k1", "Kira"), ("a1", "Alpha"));
    let t2 = song("t2", "Zwei", ("k1", "Kira"), ("a1", "Alpha"));
    let t4 = song("t4", "Vier", ("k3", "Luna"), ("a3", "Mond"));
    let t5 = song("t5", "Fünf", ("k3", "Luna"), ("a3", "Mond"));
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        vec![t1.clone(), t2.clone()],
        5,
    );
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a3", "Mond"),
        vec![t4.clone(), t5],
        6,
    );
    for (n, track) in [t1, t2, t4].into_iter().enumerate() {
        dir.record(StoredFile {
            path: format!("{n}.mp3"),
            track,
            size: 1_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 7,
        });
    }
    store.save_offline(&dir).expect("save");
}

fn library(rig: &Rig) -> LibraryVm<MockTransport> {
    let vm = LibraryVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    );
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    vm
}

fn open(rig: &Rig, vm: &LibraryVm<MockTransport>, capsule: LibraryCapsule) {
    vm.send(LibraryIntent::ToggleCapsule { capsule });
    rig.spawner.run_all();
}

fn titles(vm: &LibraryVm<MockTransport>) -> Vec<String> {
    match &vm.view().screen {
        LibraryScreen::Loaded { rows, .. } => rows.iter().map(|r| r.title.clone()).collect(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn without_network_artists_and_songs_come_from_the_files_with_the_quiet_line() {
    let (rig, _s) = rig_with(server());
    download(&rig);
    let vm = library(&rig);
    assert!(!vm.view().device_only);
    assert_eq!(vm.view().note, None);

    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    assert!(vm.view().device_only);
    assert_eq!(
        vm.view().note.as_deref(),
        Some("Kein Netz – du siehst nur Geladenes")
    );
    open(&rig, &vm, LibraryCapsule::Artists);
    assert_eq!(
        titles(&vm),
        ["Kira", "Luna"],
        "only artists of loaded songs"
    );
    open(&rig, &vm, LibraryCapsule::Artists);
    open(&rig, &vm, LibraryCapsule::Songs);
    assert_eq!(
        titles(&vm),
        ["Eins", "Vier", "Zwei"],
        "only loaded songs, by name"
    );

    // Back online: everything the server has, the line gone.
    vm.send(LibraryIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert!(!vm.view().device_only);
    assert_eq!(vm.view().note, None);
    assert_eq!(titles(&vm).len(), 3);
}

#[test]
fn the_remembered_library_says_why_the_server_did_not_answer_until_it_does() {
    let (rig, source) = rig_with(server());
    let first = library(&rig);
    assert_eq!(first.view().outage, None, "the server answered");
    let shown = titles(&first);

    source.fail_with(Some(MusicError::Net(swiftly_net::ErrorKind::Network {
        code: -1004,
    })));
    let vm = LibraryVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    );
    vm.send(LibraryIntent::Load);
    assert_eq!(vm.view().outage, None, "the first try is on its way");
    rig.spawner.run_all();
    assert_eq!(titles(&vm), shown, "remembered, in the same order");
    let text = vm.view().outage.clone().expect("said after one failure");
    assert!(!text.is_empty());

    // Without a network the page has its own line.
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    assert!(vm.view().device_only);
    assert_eq!(vm.view().outage, None);

    source.fail_with(None);
    vm.send(LibraryIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(vm.view().outage, None);

    source.fail_with(Some(MusicError::Http { status: 401 }));
    vm.send(LibraryIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(vm.view().outage, None, "a refused sign-in is no outage");
}

#[test]
fn the_small_mark_is_on_whole_albums_only() {
    let (rig, _s) = rig_with(server());
    download(&rig);
    let vm = library(&rig);
    open(&rig, &vm, LibraryCapsule::Albums);
    let LibraryScreen::Loaded { rows, .. } = &vm.view().screen else {
        panic!("expected Loaded");
    };
    let mark = |title: &str| {
        rows.iter()
            .find(|r| r.title == title)
            .expect("row")
            .downloaded
    };
    assert!(mark("Alpha"), "all songs are there");
    assert!(!mark("Mond"), "half there is not downloaded");
    assert!(!mark("Zebra"), "not there at all");
}

#[test]
fn the_setting_nur_heruntergeladenes_shows_the_device_even_with_network_and_back() {
    let (rig, _s) = rig_with(server());
    download(&rig);
    let vm = library(&rig);
    open(&rig, &vm, LibraryCapsule::Albums);
    assert_eq!(titles(&vm).len(), 3);
    assert!(
        !rig.core.settings().part().downloaded_only,
        "off by default"
    );

    rig.core
        .settings()
        .send(MusicSettingsIntent::SetDownloadedOnly(true));
    vm.send(LibraryIntent::DownloadedOnlyChanged);
    rig.spawner.run_all();
    assert!(vm.view().device_only);
    assert_eq!(vm.view().note.as_deref(), Some("Du siehst nur Geladenes"));
    assert_eq!(
        titles(&vm),
        ["Alpha", "Mond"],
        "the albums on the device, network on"
    );
    open(&rig, &vm, LibraryCapsule::Albums);
    open(&rig, &vm, LibraryCapsule::Songs);
    assert_eq!(titles(&vm), ["Eins", "Vier", "Zwei"]);

    rig.core
        .settings()
        .send(MusicSettingsIntent::SetDownloadedOnly(false));
    vm.send(LibraryIntent::DownloadedOnlyChanged);
    rig.spawner.run_all();
    assert!(!vm.view().device_only);
    assert_eq!(vm.view().note, None);
    assert_eq!(titles(&vm).len(), 3, "the server's songs are back");
}

#[test]
fn with_the_setting_on_and_nothing_downloaded_a_list_is_empty_not_no_network() {
    let (rig, _s) = rig_with(server());
    let vm = library(&rig);
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetDownloadedOnly(true));
    vm.send(LibraryIntent::DownloadedOnlyChanged);
    rig.spawner.run_all();
    open(&rig, &vm, LibraryCapsule::Artists);
    assert!(
        matches!(vm.view().screen, LibraryScreen::Empty { .. }),
        "{:?}",
        vm.view().screen
    );
}

struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
}

fn search(rig: &Rig) -> SearchVm<MockTransport> {
    let vm = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
        Arc::new(NoSleep),
    );
    vm.send(SearchIntent::Load);
    rig.spawner.run_all();
    vm
}

fn type_text(rig: &Rig, vm: &SearchVm<MockTransport>, text: &str) {
    vm.send(SearchIntent::SetText { text: text.into() });
    rig.spawner.run_all();
}

#[test]
fn without_network_the_search_looks_only_at_what_is_loaded() {
    let (rig, source) = rig_with(server());
    download(&rig);
    let vm = search(&rig);
    vm.send(SearchIntent::SetOnline { online: false });
    type_text(&rig, &vm, "zwei");
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results, got {:?}", vm.view().screen);
    };
    assert_eq!(
        results
            .songs
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["t2"]
    );
    assert_eq!(vm.view().note.as_deref(), Some("Kein Netz – nur Geladenes"));
    assert!(
        source.calls().iter().all(|c| !c.starts_with("search ")),
        "the server was not asked"
    );
    // "drei" is on the server only: nothing found, not "no network".
    type_text(&rig, &vm, "drei");
    assert!(
        matches!(vm.view().screen, SearchScreen::NoResults { .. }),
        "{:?}",
        vm.view().screen
    );
    // Back online: the same term asks the server.
    vm.send(SearchIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(vm.view().note, None);
    assert!(
        matches!(vm.view().screen, SearchScreen::Results { .. }),
        "{:?}",
        vm.view().screen
    );
}

#[test]
fn the_search_on_the_device_needs_no_accents_and_takes_words_of_title_and_artist() {
    let (rig, _s) = rig_with(server());
    let store = rig.core.active_store().expect("store");
    let songs = [
        song("b1", "Jóga", ("k1", "Björk"), ("a1", "Homogenic")),
        song("b2", "Help!", ("k2", "The Beatles"), ("a2", "Help!")),
    ];
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a2", "Help!"),
        vec![songs[1].clone()],
        5,
    );
    for track in songs {
        dir.record(StoredFile {
            path: format!("{}.mp3", track.id),
            track,
            size: 1_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 7,
        });
    }
    store.save_offline(&dir).expect("save");
    let vm = search(&rig);
    vm.send(SearchIntent::SetOnline { online: false });
    let found = |text: &str| {
        type_text(&rig, &vm, text);
        match &vm.view().screen {
            SearchScreen::Results { results, .. } => {
                let titles = |rows: &[EntityRow]| -> Vec<String> {
                    rows.iter().map(|r| r.title.clone()).collect()
                };
                (titles(&results.songs), titles(&results.albums))
            }
            other => panic!("expected Results for {text}, got {other:?}"),
        }
    };
    assert_eq!(found("bjork").0, ["Jóga"]);
    assert_eq!(found("JOGA björk").0, ["Jóga"]);
    let (songs, albums) = found("beatles help");
    assert_eq!(songs, ["Help!"]);
    assert_eq!(albums, ["Help!"]);
    // Every word has to stand somewhere.
    type_text(&rig, &vm, "beatles joga");
    assert!(matches!(vm.view().screen, SearchScreen::NoResults { .. }));
}

#[test]
fn a_search_on_its_way_when_the_network_goes_looks_at_the_device() {
    let (rig, source) = rig_with(server());
    download(&rig);
    let vm = search(&rig);
    vm.send(SearchIntent::SetText {
        text: "zwei".into(),
    });
    vm.send(SearchIntent::SetOnline { online: false });
    rig.spawner.run_all();
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results, got {:?}", vm.view().screen);
    };
    assert_eq!(results.songs.len(), 1);
    assert_eq!(results.songs[0].id, "t2");
    assert_eq!(vm.view().note.as_deref(), Some("Kein Netz – nur Geladenes"));
    assert!(source.calls().iter().all(|c| !c.starts_with("search ")));
}

#[test]
fn without_network_and_nothing_loaded_the_search_still_says_no_network() {
    let (rig, _s) = rig_with(server());
    let vm = search(&rig);
    vm.send(SearchIntent::SetOnline { online: false });
    type_text(&rig, &vm, "eins");
    assert!(matches!(vm.view().screen, SearchScreen::Offline { .. }));
    assert_eq!(vm.view().note, None);
}

fn offline_start(rig: &Rig) -> StartStatus {
    let vm = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    vm.send(StartIntent::SetOnline(false));
    vm.send(StartIntent::Load);
    rig.spawner.run_all();
    (*vm.status()).clone()
}

#[test]
fn the_offline_start_offers_the_downloaded_music_only_when_there_is_some() {
    let (rig, _s) = rig_with(server());
    assert!(matches!(
        offline_start(&rig),
        StartStatus::Offline {
            downloaded_label: None,
            ..
        }
    ));
    download(&rig);
    let StartStatus::Offline {
        downloaded_label, ..
    } = offline_start(&rig)
    else {
        panic!("expected Offline");
    };
    assert_eq!(downloaded_label.as_deref(), Some("Geladene Musik"));
}

#[test]
fn a_start_tile_carries_the_small_mark_for_a_whole_album_only() {
    let (rig, _s) = rig_with(server());
    download(&rig);
    let vm = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    vm.send(StartIntent::Load);
    rig.spawner.run_all();
    let rails = vm.rails();
    let tiles: Vec<_> = rails.rails.iter().flat_map(|r| r.tiles.iter()).collect();
    let mark = |id: &str| {
        let found: Vec<_> = tiles.iter().filter(|t| t.id == id).collect();
        assert!(!found.is_empty(), "tile {id} on the start page");
        found.iter().all(|t| t.downloaded)
    };
    assert!(mark("album:a1"), "all songs are there");
    assert!(!mark("album:a3"), "half there is not downloaded");
    assert!(!mark("album:a2"), "not there at all");
}

// ---- pages of what lies on the device

/// What a request says without a connection.
fn no_network() -> MusicError {
    MusicError::Net(swiftly_net::ErrorKind::Network { code: -1009 })
}

fn album_page(rig: &Rig, id: &str) -> (AlbumVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        id,
        sink.clone(),
        now(),
    );
    (vm, sink)
}

fn album_rows(vm: &AlbumVm<MockTransport>) -> (String, Option<String>, Vec<String>) {
    match &vm.view().screen {
        AlbumScreen::Loaded { head, rows } => (
            head.title.clone(),
            head.artist_line.clone(),
            rows.iter().map(|r| r.id.clone()).collect(),
        ),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn a_downloaded_album_opens_and_plays_without_a_network() {
    let (rig, source) = rig_with(server());
    download(&rig);
    source.fail_with(Some(no_network()));
    let (vm, sink) = album_page(&rig, "a1");
    vm.send(AlbumIntent::Load);
    // There at once, before the server had its say.
    let expected = (
        "Alpha".to_owned(),
        Some("Kira".to_owned()),
        vec!["t1".to_owned(), "t2".to_owned()],
    );
    assert_eq!(album_rows(&vm), expected);
    rig.spawner.run_all();
    assert_eq!(album_rows(&vm), expected, "the failure takes nothing away");
    vm.send(AlbumIntent::PlayFrom(1));
    let requests = sink.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!((requests[0].start, requests[0].tracks.len()), (1, 2));

    // An album that is not on the device still says why it does not open.
    let (vm, _sink) = album_page(&rig, "a2");
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, AlbumScreen::Error { .. }));
}

#[test]
fn the_heart_of_an_album_on_the_device_waits_for_the_server() {
    let (rig, source) = rig_with(server());
    download(&rig);
    source.fail_with(Some(no_network()));
    let (vm, _sink) = album_page(&rig, "a1");
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    let known = |vm: &AlbumVm<MockTransport>| match &vm.view().screen {
        AlbumScreen::Loaded { head, .. } => head.favourite_known,
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert!(!known(&vm));
    let asked = source.calls().len();
    vm.send(AlbumIntent::ToggleFavourite(swiftly_music_vm::Heart::Album));
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), asked, "nothing is sent");
    source.fail_with(None);
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    assert!(known(&vm));
}

#[test]
fn the_server_replaces_the_album_of_the_device_once_it_answers() {
    let (rig, source) = rig_with(server());
    download(&rig);
    source.fail_with(Some(no_network()));
    let (vm, _sink) = album_page(&rig, "a1");
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    source.fail_with(None);
    source.replace_tracks(vec![song("t9", "Neun", ("k1", "Kira"), ("a1", "Alpha"))]);
    // The page appears again.
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    assert_eq!(album_rows(&vm).2, ["t9"]);
    let asked = source.calls().len();
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), asked, "loaded from the server: once");
}

fn playlist_page(rig: &Rig, id: &str) -> (TrackListVm<MockTransport>, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Playlist { id: id.into() },
        sink.clone(),
        now(),
    );
    (vm, sink)
}

fn list(vm: &TrackListVm<MockTransport>) -> (String, Vec<String>) {
    match &vm.view().screen {
        TrackListScreen::Loaded { head, rows } => (
            head.title.clone(),
            rows.iter().map(|r| r.id.clone()).collect(),
        ),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn a_downloaded_playlist_opens_without_a_network_and_follows_the_server_when_it_is_back() {
    let songs = |ids: &[&str]| -> Vec<Track> {
        ids.iter()
            .map(|id| song(id, id, ("k1", "Kira"), ("a1", "Alpha")))
            .collect()
    };
    let (rig, source) = rig_with(server().with_playlists(vec![PlaylistDetail::with_positions(
        Playlist::new("p1", "Unterwegs"),
        songs(&["t1", "t2", "t3"]),
    )]));
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Playlist, "p1", "Unterwegs"),
        songs(&["t1", "t2"]),
        5,
    );
    rig.core
        .active_store()
        .expect("store")
        .save_offline(&dir)
        .expect("save");
    source.fail_with(Some(no_network()));
    let (vm, sink) = playlist_page(&rig, "p1");
    vm.send(TrackListIntent::SetOnline { online: false });
    vm.send(TrackListIntent::Load);
    rig.spawner.run_all();
    assert_eq!(
        list(&vm),
        (
            "Unterwegs".to_owned(),
            vec!["t1".to_owned(), "t2".to_owned()]
        )
    );
    vm.send(TrackListIntent::PlayAll);
    assert_eq!(sink.requests().len(), 1);
    // The copy cannot be edited: it does not know the places on the server.
    assert!(vm.view().controls.is_none());
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    assert_eq!(vm.view().edit, EditState::Offline);
    assert_eq!(list(&vm).1.len(), 2);

    source.fail_with(None);
    vm.send(TrackListIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(list(&vm).1, ["t1", "t2", "t3"]);
    assert!(
        vm.view().controls.is_some(),
        "the server's list can be edited"
    );
}

#[test]
fn an_album_and_a_playlist_of_the_device_say_why_until_the_server_answers() {
    let first = song("t1", "Eins", ("k1", "Kira"), ("a1", "Alpha"));
    let (rig, source) = rig_with(server().with_playlists(vec![PlaylistDetail::with_positions(
        Playlist::new("p1", "Unterwegs"),
        vec![first.clone()],
    )]));
    let mut dir = Directory::new();
    for (kind, id) in [
        (CollectionKind::Album, "a1"),
        (CollectionKind::Playlist, "p1"),
    ] {
        dir.add_collection(CollectionRef::new(kind, id, id), vec![first.clone()], 5);
    }
    rig.core
        .active_store()
        .expect("store")
        .save_offline(&dir)
        .expect("save");
    let (album, _sink) = album_page(&rig, "a1");
    let (list, _sink) = playlist_page(&rig, "p1");
    let outages = || (album.view().outage.clone(), list.view().outage.clone());
    let load = || {
        album.send(AlbumIntent::Load);
        list.send(TrackListIntent::Load);
    };

    source.fail_with(unreachable());
    load();
    assert_eq!(outages(), (None, None), "the first try is on its way");
    rig.spawner.run_all();
    let (of_album, of_list) = outages();
    assert!(of_album.is_some_and(|text| !text.is_empty()));
    assert!(of_list.is_some_and(|text| !text.is_empty()));

    source.fail_with(Some(MusicError::Http { status: 401 }));
    load();
    rig.spawner.run_all();
    assert_eq!(outages(), (None, None), "a refused sign-in is no outage");

    source.fail_with(unreachable());
    load();
    rig.spawner.run_all();
    assert!(outages().0.is_some() && outages().1.is_some());
    source.fail_with(None);
    load();
    rig.spawner.run_all();
    assert_eq!(outages(), (None, None), "the server answered");
}

#[test]
fn an_open_copy_from_the_device_becomes_the_servers_album_when_the_network_is_back() {
    let (rig, source) = rig_with(server());
    download(&rig);
    let net = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    net.send(StartIntent::SetOnline(false));
    source.fail_with(Some(no_network()));
    let (vm, _sink) = album_page(&rig, "a1");
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    let known = || match &vm.view().screen {
        AlbumScreen::Loaded { head, rows } => (head.favourite_known, rows.len()),
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert_eq!(known(), (false, 2), "the copy on the device");
    let _watching = vm.changed(vm.version());
    source.fail_with(None);
    net.send(StartIntent::SetOnline(true));
    assert_eq!(known(), (false, 2), "it stays while the server is asked");
    rig.spawner.run_all();
    assert_eq!(known(), (true, 2), "the server's album");
}

/// With a network but no server, and nothing remembered of the lists, the library shows what lies on
/// the device and says why; the server's lists take over when it is back, whichever tab is open.
#[test]
fn a_server_that_is_gone_leaves_the_loaded_music_in_the_library() {
    for songs_open_when_back in [true, false] {
        let (rig, source) = rig_with(server());
        download(&rig);
        source.fail_with(unreachable());
        let vm = library(&rig);
        let mut mixed = titles(&vm);
        mixed.sort();
        assert_eq!(mixed, ["Alpha", "Kira", "Luna", "Mond"]);
        assert!(vm.view().outage.is_some(), "it says why");
        open(&rig, &vm, LibraryCapsule::Songs);
        assert_eq!(titles(&vm), ["Eins", "Vier", "Zwei"]);
        assert!(vm.view().outage.is_some(), "it says why");
        // Still gone: nothing flickers away.
        vm.send(LibraryIntent::Refresh);
        rig.spawner.run_all();
        assert_eq!(titles(&vm), ["Eins", "Vier", "Zwei"]);

        if !songs_open_when_back {
            open(&rig, &vm, LibraryCapsule::Songs);
        }
        source.fail_with(None);
        vm.send(LibraryIntent::Refresh);
        rig.spawner.run_all();
        if !songs_open_when_back {
            open(&rig, &vm, LibraryCapsule::Songs);
        }
        assert_eq!(titles(&vm), ["Drei", "Eins", "Zwei"], "the server's songs");
        assert_eq!(vm.view().outage, None);
    }
}

#[test]
fn a_server_that_is_gone_shows_no_empty_library_without_loaded_music() {
    let (rig, source) = rig_with(server());
    source.fail_with(unreachable());
    let vm = library(&rig);
    let says_no_network = |what: &str| match &vm.view().screen {
        LibraryScreen::Offline { title, .. } => assert_eq!(title, "Kein Netz", "{what}"),
        other => panic!("{what}: expected Offline, got {other:?}"),
    };
    says_no_network("everything");
    for capsule in [
        LibraryCapsule::Playlists,
        LibraryCapsule::Albums,
        LibraryCapsule::Artists,
        LibraryCapsule::Songs,
    ] {
        open(&rig, &vm, capsule);
        says_no_network(&format!("{capsule:?}"));
    }
}

fn unreachable() -> Option<MusicError> {
    Some(MusicError::Net(swiftly_net::ErrorKind::Network {
        code: -1004,
    }))
}

/// [`download`], and one song of Kira's from an album that is not on the device.
fn download_with_a_loose_song(rig: &Rig) {
    download(rig);
    let store = rig.core.active_store().expect("store");
    let mut dir = store.offline_cached().as_ref().clone();
    let track = Track {
        genre: Some("Jazz".into()),
        ..song("t9", "Neun", ("k1", "Kira"), ("a9", "Fremd"))
    };
    dir.add_song(track.clone(), 8);
    dir.record(StoredFile {
        path: "9.mp3".into(),
        track,
        size: 1_000,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 8,
    });
    store.save_offline(&dir).expect("save");
}

#[test]
fn an_artist_opens_with_what_is_on_the_device_until_the_server_answers() {
    let (rig, source) = rig_with(server().with_artists(vec![Artist::new("k1", "Kira")]));
    download_with_a_loose_song(&rig);
    source.fail_with(unreachable());
    let sink = Arc::new(RecordingSink::default());
    let open = |id: &str| {
        let sink = Arc::clone(&sink) as Arc<dyn PlaySink>;
        let vm = ArtistVm::new(rig.core.clone(), Locale::parse("de"), id, sink, now());
        vm.send(ArtistIntent::Load);
        rig.spawner.run_all();
        vm
    };
    let vm = open("k1");
    let view = vm.view();
    let ArtistScreen::Loaded {
        head,
        top_songs,
        albums,
        singles,
        ..
    } = &view.screen
    else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    assert_eq!(head.name, "Kira");
    assert_eq!(head.favourite, None, "the device does not know the heart");
    let shown: Vec<&str> = albums.iter().chain(singles).map(|a| &*a.title).collect();
    assert_eq!(shown, ["Alpha"]);
    assert_eq!(view.top_songs_title, "Songs");
    assert!(
        view.outage.as_deref().is_some_and(|t| !t.is_empty()),
        "the page says why it is that short"
    );
    let loose: Vec<&str> = top_songs.iter().map(|s| &*s.title).collect();
    assert_eq!(loose, ["Neun"], "the songs on no album of the page");

    vm.send(ArtistIntent::PlayTop);
    vm.send(ArtistIntent::Shuffle);
    rig.spawner.run_all();
    let played: Vec<(Vec<String>, bool)> = sink
        .requests()
        .iter()
        .map(|r| (r.tracks.iter().map(|t| t.id.clone()).collect(), r.shuffle))
        .collect();
    let all = ["t1", "t2", "t9"].map(str::to_owned).to_vec();
    assert_eq!(played, [(all.clone(), false), (all, true)]);

    // Nothing of them on the device, or a server that does answer: the page says so.
    assert!(matches!(
        open("nobody").view().screen,
        ArtistScreen::Error { .. }
    ));
    source.fail_with(Some(MusicError::Http { status: 500 }));
    assert!(matches!(
        open("k1").view().screen,
        ArtistScreen::Error { .. }
    ));

    // The server's page takes over, nothing of the device's stays in it.
    source.fail_with(None);
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let view = vm.view();
    assert_eq!(view.top_songs_title, "Top-Songs");
    assert_eq!(view.outage, None);
    let ArtistScreen::Loaded { top_songs, .. } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    assert!(top_songs.iter().all(|s| s.title != "Neun"), "{top_songs:?}");
}

#[test]
fn a_genre_opens_with_the_albums_on_the_device() {
    let (rig, source) = rig_with(server());
    let store = rig.core.active_store().expect("store");
    let mut dir = Directory::new();
    for (id, title, genre) in [("a1", "Alpha", "Rock; Pop"), ("a2", "Zebra", "Jazz")] {
        let track = Track {
            genre: Some(genre.into()),
            ..song(&format!("{id}-1"), "Lied", ("k1", "Kira"), (id, title))
        };
        dir.add_collection(
            CollectionRef::new(CollectionKind::Album, id, title),
            vec![track.clone()],
            5,
        );
        dir.record(StoredFile {
            path: format!("{id}.mp3"),
            track,
            size: 1_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 7,
        });
    }
    store.save_offline(&dir).expect("save");
    source.fail_with(unreachable());
    let sink = Arc::new(RecordingSink::default());
    let open = |genre: &str| {
        let sink = Arc::clone(&sink) as Arc<dyn PlaySink>;
        let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), genre, sink);
        vm.send(GenreIntent::Load);
        rig.spawner.run_all();
        vm
    };
    let vm = open("pop");
    let GenreScreen::Loaded { albums, end, .. } = &vm.view().screen else {
        panic!("expected Loaded, got {:?}", vm.view().screen);
    };
    let shown: Vec<&str> = albums.iter().map(|a| &*a.title).collect();
    assert_eq!((shown, end), (vec!["Alpha"], &ListEnd::Complete));
    assert!(vm.view().outage.is_some(), "the page says why");
    vm.send(GenreIntent::PlayMix);
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(played.len(), 1);
    assert_eq!(
        (&*played[0].tracks[0].id, played[0].tracks.len()),
        ("a1-1", 1)
    );
    assert_eq!(vm.view().notice, None);
    assert!(matches!(
        open("Metal").view().screen,
        GenreScreen::Error { .. }
    ));
}

#[test]
fn a_genre_page_no_longer_speaks_of_an_outage_once_the_server_answers() {
    let (rig, source) = rig_with(server());
    let store = rig.core.active_store().expect("store");
    let track = Track {
        genre: Some("Pop".into()),
        ..song("a1-1", "Lied", ("k1", "Kira"), ("a1", "Alpha"))
    };
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        vec![track.clone()],
        5,
    );
    dir.record(StoredFile {
        path: "1.mp3".into(),
        track,
        size: 1_000,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 7,
    });
    store.save_offline(&dir).expect("save");
    source.fail_with(unreachable());
    let sink = Arc::new(RecordingSink::default());
    let vm = GenreVm::new(rig.core.clone(), Locale::parse("de"), "Pop", sink);
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    assert!(vm.view().outage.is_some(), "the page says why");
    source.fail_with(None);
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    assert!(
        !matches!(
            vm.view().screen,
            GenreScreen::Loading | GenreScreen::Error { .. }
        ),
        "{:?}",
        vm.view().screen
    );
    assert_eq!(vm.view().outage, None);
}
