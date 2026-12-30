//! The network comes back while a page is open: the page somebody looks at asks the server again,
//! keeps what it shows meanwhile and when that fails, and changes only when the answer differs.
#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::fmt::Debug;
use std::sync::Arc;

use common::{NOW, RecordingSink, Rig, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, Artist, Genre, Playlist, SourceKind, Track};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    AlbumIntent, AlbumScreen, AlbumVm, ArtistIntent, ArtistScreen, ArtistVm, GenreIntent,
    GenreScreen, GenreVm, Heart, ListEnd, RailKind, RailListIntent, RailListScreen, RailListVm,
    StartIntent, StartVm, TrackListIntent, TrackListScreen, TrackListTarget, TrackListVm,
};
use swiftly_net::{ErrorKind, MockTransport};

// ---- the server

fn album(id: &str) -> Album {
    Album {
        artist: Some("Anna".into()),
        artist_id: Some("ar1".into()),
        year: Some(2023),
        genres: vec!["Pop".into()],
        added: Some(NOW - 1_000),
        ..Album::new(id, format!("Album {id}"))
    }
}

fn albums(count: usize) -> Vec<Album> {
    (0..count).map(|n| album(&format!("a{n}"))).collect()
}

fn song(id: &str) -> Track {
    Track {
        artist: Some("Anna".into()),
        artist_id: Some("ar1".into()),
        album_id: Some("a1".into()),
        genre: Some("Pop".into()),
        ..Track::new(id, format!("Song {id}"))
    }
}

fn favourite(id: &str) -> Track {
    Track {
        favourite: true,
        ..song(id)
    }
}

fn list(songs: Vec<Track>) -> PlaylistDetail {
    let playlist = Playlist {
        track_count: Some(songs.len() as u32),
        ..Playlist::new("p1", "Road trip")
    };
    PlaylistDetail::with_positions(playlist, songs)
}

fn server() -> MockSource {
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(albums(3))
    .with_artists(vec![Artist::new("ar1", "Anna")])
    .with_tracks(vec![favourite("t1"), song("t2"), song("t3")])
    .with_genres(vec![Genre {
        name: "Pop".into(),
        album_count: Some(3),
        ..Genre::default()
    }])
    .with_playlists(vec![list(vec![song("t1"), song("t2"), song("t3")])])
}

/// The server has a new album, new songs and a longer playlist.
fn something_new(source: &MockSource) {
    let mut all = vec![album("new")];
    all.extend(albums(3));
    source.replace_albums(all);
    source.replace_tracks(vec![
        favourite("t1"),
        song("t2"),
        song("t3"),
        favourite("t4"),
    ]);
    source.replace_playlists(vec![list(vec![
        song("t1"),
        song("t2"),
        song("t3"),
        song("t4"),
    ])]);
}

fn no_network() -> MusicError {
    MusicError::Net(ErrorKind::Network { code: -1009 })
}

// ---- the device

/// The host's report of the network, sent as the app sends it: to the start page.
struct Net(StartVm<MockTransport>);

impl Net {
    fn of(rig: &Rig) -> Self {
        Self(StartVm::new(rig.core.clone(), Locale::parse("de"), now()))
    }

    fn is(&self, online: bool) {
        self.0.send(StartIntent::SetOnline(online));
    }

    fn goes_and_comes(&self) {
        self.is(false);
        self.is(true);
    }
}

/// How often the server was asked for `call`.
fn asked(source: &MockSource, call: &str) -> usize {
    source
        .calls()
        .iter()
        .filter(|line| line.starts_with(call))
        .count()
}

/// What every watched page does; `call` is the request that brings its content.
fn follows<V: PartialEq + Debug>(
    rig: &Rig,
    source: &MockSource,
    call: &str,
    view: &dyn Fn() -> V,
    version: &dyn Fn() -> u64,
) {
    let net = Net::of(rig);
    let (shown, rung, before) = (view(), version(), asked(source, call));

    net.is(true);
    rig.spawner.run_all();
    assert_eq!(asked(source, call), before, "{call}: it never went away");

    source.fail_with(Some(no_network()));
    net.goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(asked(source, call), before + 1, "{call}: asked again");
    assert_eq!(view(), shown, "{call}: a failure leaves everything");
    source.fail_with(None);

    net.goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(asked(source, call), before + 2, "{call}");
    assert_eq!(version(), rung, "{call}: the same answer rings nothing");

    something_new(source);
    net.goes_and_comes();
    assert_eq!(view(), shown, "{call}: the content stays while it loads");
    assert_eq!(version(), rung, "{call}: no loading state in between");
    rig.spawner.run_all();
    assert_ne!(view(), shown, "{call}: the new content is there");
}

// ---- the pages

fn album_page(rig: &Rig, id: &str) -> AlbumVm<MockTransport> {
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        id,
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    vm
}

fn artist_page(rig: &Rig) -> ArtistVm<MockTransport> {
    let vm = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(ArtistIntent::Load);
    rig.spawner.run_all();
    vm
}

fn genre_page(rig: &Rig) -> GenreVm<MockTransport> {
    let vm = GenreVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "Pop",
        Arc::new(RecordingSink::default()),
    );
    vm.send(GenreIntent::Load);
    rig.spawner.run_all();
    vm
}

fn rail_page(rig: &Rig, kind: RailKind) -> RailListVm<MockTransport> {
    let vm = RailListVm::new(rig.core.clone(), Locale::parse("de"), kind, now());
    vm.send(RailListIntent::Load);
    rig.spawner.run_all();
    vm
}

fn song_page(rig: &Rig, target: TrackListTarget) -> TrackListVm<MockTransport> {
    let vm = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        target,
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(TrackListIntent::Load);
    rig.spawner.run_all();
    vm
}

fn playlist() -> TrackListTarget {
    TrackListTarget::Playlist { id: "p1".into() }
}

fn songs(vm: &TrackListVm<MockTransport>) -> Vec<String> {
    match &vm.view().screen {
        TrackListScreen::Loaded { rows, .. } => rows.iter().map(|r| r.id.clone()).collect(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn an_open_album_follows_the_network() {
    let (rig, source) = rig_with(server());
    let vm = album_page(&rig, "a1");
    let _watching = vm.changed(vm.version());
    follows(&rig, &source, "album a1", &|| vm.view(), &|| vm.version());
}

#[test]
fn an_open_artist_follows_the_network() {
    let (rig, source) = rig_with(server());
    let vm = artist_page(&rig);
    let _watching = vm.changed(vm.version());
    follows(&rig, &source, "artist ar1", &|| vm.view(), &|| vm.version());
}

#[test]
fn an_open_genre_follows_the_network() {
    let (rig, source) = rig_with(server());
    let vm = genre_page(&rig);
    let _watching = vm.changed(vm.version());
    follows(&rig, &source, "albums", &|| vm.view(), &|| vm.version());
}

#[test]
fn an_open_rail_list_follows_the_network() {
    let (rig, source) = rig_with(server());
    let vm = rail_page(&rig, RailKind::Added);
    let _watching = vm.changed(vm.version());
    follows(&rig, &source, "albums", &|| vm.view(), &|| vm.version());
}

#[test]
fn open_song_lists_follow_the_network() {
    let top = TrackListTarget::ArtistTop {
        id: "ar1".into(),
        name: "Anna".into(),
    };
    for (target, call) in [
        (playlist(), "playlist p1"),
        (TrackListTarget::Favourites, "favourite_tracks"),
        (top, "top_tracks ar1"),
    ] {
        let (rig, source) = rig_with(server());
        let vm = song_page(&rig, target);
        let _watching = vm.changed(vm.version());
        follows(&rig, &source, call, &|| vm.view(), &|| vm.version());
    }
}

// ---- who asks, and how often

#[test]
fn a_covered_page_asks_once_it_is_shown_again() {
    let (rig, source) = rig_with(server());
    let pages: Vec<_> = (0..3).map(|n| album_page(&rig, &format!("a{n}"))).collect();
    let net = Net::of(&rig);
    let before = asked(&source, "album ");
    net.goes_and_comes();
    net.goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album "), before, "nobody looks at them");

    let _watching = pages[1].changed(pages[1].version());
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album "), before + 1);
    let _still = pages[1].changed(pages[1].version());
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album "), before + 1, "once is enough");
}

#[test]
fn a_page_shown_again_without_a_network_waits_for_it() {
    let (rig, source) = rig_with(server());
    let vm = album_page(&rig, "a1");
    let net = Net::of(&rig);
    let before = asked(&source, "album a1");
    net.goes_and_comes();
    net.is(false);
    let _watching = vm.changed(vm.version());
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album a1"), before);
    net.is(true);
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album a1"), before + 1);
}

#[test]
fn a_closed_page_asks_nothing() {
    let (rig, source) = rig_with(server());
    let vm = album_page(&rig, "a1");
    // The app's observer may end a moment after the page.
    let _watching = vm.changed(vm.version());
    drop(vm);
    let before = source.calls().len();
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
}

#[test]
fn a_network_that_flaps_leads_to_one_reload() {
    let (rig, source) = rig_with(server());
    let vm = album_page(&rig, "a1");
    let _watching = vm.changed(vm.version());
    let net = Net::of(&rig);
    let before = asked(&source, "album a1");
    for _ in 0..4 {
        net.goes_and_comes();
    }
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album a1"), before + 1);
}

#[test]
fn a_reload_that_died_in_a_flapping_network_is_repeated() {
    let (rig, source) = rig_with(server());
    let vm = song_page(&rig, playlist());
    let _watching = vm.changed(vm.version());
    let net = Net::of(&rig);
    something_new(&source);
    net.goes_and_comes();
    net.goes_and_comes();
    source.fail_with(Some(no_network()));
    rig.spawner.poll_once();
    source.fail_with(None);
    rig.spawner.run_all();
    assert_eq!(songs(&vm), ["t1", "t2", "t3", "t4"]);
}

// ---- pages that show no content

#[test]
fn a_page_that_failed_without_a_network_loads_when_it_is_back() {
    let (rig, source) = rig_with(server());
    let net = Net::of(&rig);
    net.is(false);
    source.fail_with(Some(no_network()));
    let album = album_page(&rig, "a1");
    let artist = artist_page(&rig);
    let genre = genre_page(&rig);
    let rail = rail_page(&rig, RailKind::Added);
    let list = song_page(&rig, playlist());
    let _watching = (
        album.changed(album.version()),
        artist.changed(artist.version()),
        genre.changed(genre.version()),
        rail.changed(rail.version()),
        list.changed(list.version()),
    );
    assert!(matches!(album.view().screen, AlbumScreen::Error { .. }));
    assert!(matches!(rail.view().screen, RailListScreen::Offline { .. }));
    source.fail_with(None);
    net.is(true);
    rig.spawner.run_all();
    assert!(matches!(album.view().screen, AlbumScreen::Loaded { .. }));
    assert!(matches!(artist.view().screen, ArtistScreen::Loaded { .. }));
    assert!(matches!(genre.view().screen, GenreScreen::Loaded { .. }));
    assert!(matches!(rail.view().screen, RailListScreen::Loaded { .. }));
    assert!(matches!(list.view().screen, TrackListScreen::Loaded { .. }));
}

#[test]
fn a_page_the_server_refused_is_left_alone() {
    let (rig, source) = rig_with(server());
    let vm = album_page(&rig, "nope");
    let _watching = vm.changed(vm.version());
    let before = asked(&source, "album nope");
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(asked(&source, "album nope"), before);
    assert!(matches!(vm.view().screen, AlbumScreen::Error { .. }));
}

// ---- what must not jump

#[test]
fn a_rail_list_scrolled_past_its_first_page_keeps_its_length() {
    let (rig, source) = rig_with(server().with_albums(albums(150)));
    let vm = rail_page(&rig, RailKind::Added);
    vm.send(RailListIntent::LoadMore);
    rig.spawner.run_all();
    let _watching = vm.changed(vm.version());
    let mut all = vec![album("new")];
    all.extend(albums(150));
    source.replace_albums(all);
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    let view = vm.view();
    let RailListScreen::Loaded { tiles, end } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    assert_eq!(tiles.len(), 151);
    assert_eq!(tiles[0].title, "Album new");
    assert_eq!(*end, ListEnd::Complete);
}

#[test]
fn a_genre_scanned_further_keeps_its_length() {
    let (rig, _source) = rig_with(server().with_albums(albums(250)));
    let vm = genre_page(&rig);
    let shown = || match &vm.view().screen {
        GenreScreen::Loaded { albums, .. } => albums.len(),
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert_eq!(shown(), 200);
    vm.send(GenreIntent::LoadMore);
    rig.spawner.run_all();
    assert_eq!(shown(), 250);
    let _watching = vm.changed(vm.version());
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(shown(), 250);
}

#[test]
fn lists_the_server_throws_anew_each_time_stay_as_they_are() {
    let (rig, source) = rig_with(server());
    let random = rail_page(&rig, RailKind::Random);
    let mix = song_page(
        &rig,
        TrackListTarget::Mix {
            target: MixSuggestionTarget::Artist {
                id: "ar1".into(),
                name: "Anna".into(),
            },
        },
    );
    let _watching = (random.changed(random.version()), mix.changed(mix.version()));
    let before = source.calls().len();
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
}

#[test]
fn a_part_of_the_artist_page_that_fails_on_a_reload_stays() {
    let (rig, source) = rig_with(server());
    let vm = artist_page(&rig);
    let _watching = vm.changed(vm.version());
    let shown = vm.view();
    assert!(matches!(
        &shown.screen,
        ArtistScreen::Loaded { top_songs, .. } if top_songs.len() == 3
    ));
    for call in ["top_tracks", "similar_artists", "appearances"] {
        source.fail_call(call, Some(no_network()));
    }
    Net::of(&rig).goes_and_comes();
    rig.spawner.run_all();
    assert_eq!(vm.view(), shown);
}

// ---- what the user does meanwhile wins

#[test]
fn a_heart_tapped_during_a_reload_stays() {
    let (rig, _source) = rig_with(server());
    let vm = album_page(&rig, "a1");
    let _watching = vm.changed(vm.version());
    Net::of(&rig).goes_and_comes();
    // The reload is on its way and answers first, still without the two hearts.
    vm.send(AlbumIntent::ToggleFavourite(Heart::Album));
    vm.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    rig.spawner.run_all();
    let view = vm.view();
    let AlbumScreen::Loaded { head, rows } = &view.screen else {
        panic!("expected Loaded, got {:?}", view.screen);
    };
    assert!(head.favourite && rows[1].favourite);
}

#[test]
fn an_edit_during_a_reload_wins_and_the_list_is_read_after_it() {
    let (rig, source) = rig_with(server());
    let vm = song_page(&rig, playlist());
    let _watching = vm.changed(vm.version());
    let before = asked(&source, "playlist p1");
    Net::of(&rig).goes_and_comes();
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    assert_eq!(songs(&vm), ["t2", "t3"]);
    // The answer still has the song.
    rig.spawner.poll_once();
    assert_eq!(songs(&vm), ["t2", "t3"]);
    rig.spawner.run_all();
    assert_eq!(songs(&vm), ["t2", "t3"]);
    assert_eq!(asked(&source, "playlist p1"), before + 2);
}
