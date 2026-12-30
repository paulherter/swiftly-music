#![allow(clippy::expect_used)]

//! The heart of an album, an artist or a playlist straight from its tile: on every page at once,
//! back again when the server refuses, kept while it is out of reach.

mod common;

use std::sync::Arc;

use common::{NOW, RecordingSink, Rig, music, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Album, Artist, CollectionKind, CollectionRef, ImageRef, Playlist, SourceKind,
};
use swiftly_music::source::{FavouriteTarget, PlaylistDetail};
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    AlbumCard, AlbumIntent, AlbumScreen, AlbumVm, ArtistIntent, ArtistScreen, ArtistVm,
    CollectionAction as A, CollectionIntent, CollectionVm, GenreIntent, GenreScreen, GenreVm,
    RailKind, RailListIntent, RailListScreen, RailListVm, StartGridItem, StartIntent, StartVm,
    Tile,
};
use swiftly_net::{ErrorKind, MockTransport};

/// A server that knows hearts for artists and playlists too.
fn server() -> MockSource {
    let album = |id: &str, artist: &str| Album {
        artist_id: Some(artist.into()),
        artist: Some("Anna".into()),
        image: Some(ImageRef::new(id)),
        genres: vec!["Pop".into()],
        last_played: Some(NOW - 1_000),
        ..Album::new(id, format!("Album {id}"))
    };
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![
        album("a1", "ar1"),
        album("a2", "ar1"),
        album("a3", "ar2"),
    ])
    .with_artists(vec![Artist::new("ar1", "Anna")])
    .with_playlists(vec![
        PlaylistDetail::with_positions(Playlist::new("p1", "Road trip"), vec![]),
        PlaylistDetail::with_positions(Playlist::new("p2", "Running"), vec![]),
    ])
}

fn tiles(rig: &Rig) -> CollectionVm<MockTransport> {
    CollectionVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    )
}

fn run(vm: &CollectionVm<MockTransport>, kind: CollectionKind, id: &str, action: A) {
    vm.send(CollectionIntent::Run {
        reference: CollectionRef::new(kind, id, "x"),
        action,
    });
}

fn start(rig: &Rig) -> StartVm<MockTransport> {
    let vm = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    vm.send(StartIntent::Load);
    rig.spawner.run_all();
    vm
}

fn grid(vm: &StartVm<MockTransport>, id: &str) -> StartGridItem {
    let rails = vm.rails();
    rails
        .grid
        .iter()
        .find(|item| item.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} is not in {:?}", rails.grid))
}

/// Every tile of the page with this id.
fn on_rails(vm: &StartVm<MockTransport>, id: &str) -> Vec<Tile> {
    let rails = vm.rails();
    let all = rails.rails.iter().flat_map(|rail| &rail.tiles);
    let found: Vec<Tile> = all.filter(|tile| tile.id == id).cloned().collect();
    assert!(!found.is_empty(), "{id} is on no rail");
    found
}

fn artist(rig: &Rig) -> ArtistVm<MockTransport> {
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

/// The artist's own heart, and the cards of the page.
fn artist_page(vm: &ArtistVm<MockTransport>) -> (Option<bool>, Vec<AlbumCard>) {
    match &vm.view().screen {
        ArtistScreen::Loaded {
            head,
            albums,
            singles,
            ..
        } => (
            head.favourite,
            albums.iter().chain(singles).cloned().collect(),
        ),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn genre(rig: &Rig) -> GenreVm<MockTransport> {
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

fn genre_cards(vm: &GenreVm<MockTransport>) -> Vec<AlbumCard> {
    match &vm.view().screen {
        GenreScreen::Loaded { albums, .. } => albums.clone(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn list(rig: &Rig, kind: RailKind) -> RailListVm<MockTransport> {
    let vm = RailListVm::new(rig.core.clone(), Locale::parse("de"), kind, now());
    vm.send(RailListIntent::Load);
    rig.spawner.run_all();
    vm
}

fn listed(vm: &RailListVm<MockTransport>, id: &str) -> Tile {
    match &vm.view().screen {
        RailListScreen::Loaded { tiles, .. } => {
            tiles.iter().find(|t| t.id == id).cloned().expect("a tile")
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn album(rig: &Rig, id: &str) -> AlbumVm<MockTransport> {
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

fn album_heart(vm: &AlbumVm<MockTransport>) -> bool {
    match &vm.view().screen {
        AlbumScreen::Loaded { head, .. } | AlbumScreen::Empty { head, .. } => head.favourite,
        other => panic!("expected the album, got {other:?}"),
    }
}

fn of(cards: &[AlbumCard], id: &str) -> Option<bool> {
    cards.iter().find(|c| c.id == id).expect("a card").favourite
}

fn sent(source: &MockSource) -> Vec<String> {
    source
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("set_favourite"))
        .collect()
}

fn away() -> MusicError {
    MusicError::Net(ErrorKind::Network { code: -1009 })
}

#[test]
fn the_heart_of_an_album_is_on_every_page_at_once() {
    let (rig, source) = rig_with(server());
    let (home, of_artist, of_genre) = (start(&rig), artist(&rig), genre(&rig));
    let (all, page) = (list(&rig, RailKind::Added), album(&rig, "a1"));
    let shown = || {
        let mut hearts = vec![
            grid(&home, "album:a1").favourite,
            of(&artist_page(&of_artist).1, "a1"),
            of(&genre_cards(&of_genre), "a1"),
            listed(&all, "album:a1").favourite,
            Some(album_heart(&page)),
        ];
        hearts.extend(on_rails(&home, "album:a1").iter().map(|t| t.favourite));
        hearts
    };
    assert!(shown().iter().all(|h| *h == Some(false)), "{:?}", shown());

    let vm = tiles(&rig);
    run(&vm, CollectionKind::Album, "a1", A::Favourite);
    let view = vm.view();
    assert_eq!(view.done, Some(A::Favourite), "nobody waits for the server");
    assert!(view.busy.is_empty());
    assert!(album_heart(&page), "there before the server answered");
    rig.spawner.run_all();
    assert!(shown().iter().all(|h| *h == Some(true)), "{:?}", shown());
    assert_eq!(sent(&source), ["set_favourite album:a1 true"]);
    assert_eq!(of(&genre_cards(&of_genre), "a2"), Some(false), "only that");

    // The page of the album uses the same way.
    page.send(AlbumIntent::ToggleFavourite(swiftly_music_vm::Heart::Album));
    rig.spawner.run_all();
    assert!(shown().iter().all(|h| *h == Some(false)), "{:?}", shown());
}

#[test]
fn a_refused_heart_goes_back_everywhere_and_the_notice_says_why() {
    let (rig, source) = rig_with(server());
    let (home, of_genre) = (start(&rig), genre(&rig));
    source.fail_call("set_favourite", Some(MusicError::Http { status: 403 }));
    let vm = tiles(&rig);
    run(&vm, CollectionKind::Album, "a1", A::Favourite);
    assert_eq!(of(&genre_cards(&of_genre), "a1"), Some(true));
    rig.spawner.run_all();
    assert_eq!(of(&genre_cards(&of_genre), "a1"), Some(false));
    assert_eq!(grid(&home, "album:a1").favourite, Some(false));
    let view = vm.view();
    assert_eq!(view.done, None);
    assert!(view.notice.as_ref().is_some_and(|text| !text.is_empty()));
    let failed = view.failed.as_ref().map(CollectionRef::key);
    assert_eq!(failed.as_deref(), Some("album:a1"));
}

#[test]
fn a_heart_without_a_network_stays_also_on_pages_that_open_later() {
    let (rig, source) = rig_with(server());
    source.fail_call("set_favourite", Some(away()));
    let vm = tiles(&rig);
    run(&vm, CollectionKind::Album, "a1", A::Favourite);
    rig.spawner.run_all();
    assert_eq!(vm.view().notice, None, "it waits, that is no error");
    // The server does not know it.
    let home = start(&rig);
    assert_eq!(grid(&home, "album:a1").favourite, Some(true));
    assert_eq!(on_rails(&home, "album:a1")[0].favourite, Some(true));
    assert_eq!(of(&genre_cards(&genre(&rig)), "a1"), Some(true));
    assert_eq!(of(&artist_page(&artist(&rig)).1, "a1"), Some(true));
    let all = list(&rig, RailKind::Added);
    assert_eq!(listed(&all, "album:a1").favourite, Some(true));
    let store = rig.core.active_store().expect("store");
    let kept = [(FavouriteTarget::Album("a1".into()), true)];
    assert_eq!(store.load_hearts(), kept);
}

#[test]
fn artists_and_playlists_have_hearts_where_the_server_knows_them() {
    let (rig, source) = rig_with(server());
    let store = rig.core.active_store().expect("store");
    for (kind, id) in [
        (CollectionKind::Artist, "ar1"),
        (CollectionKind::Playlist, "p1"),
    ] {
        store.remember_recent(CollectionRef::new(kind, id, "x"), NOW);
    }
    let (home, of_artist) = (start(&rig), artist(&rig));
    let lists = list(&rig, RailKind::Playlists);
    assert_eq!(grid(&home, "artist:ar1").favourite, Some(false));
    assert_eq!(grid(&home, "playlist:p1").favourite, Some(false));

    let vm = tiles(&rig);
    run(&vm, CollectionKind::Artist, "ar1", A::Favourite);
    run(&vm, CollectionKind::Playlist, "p1", A::Favourite);
    rig.spawner.run_all();
    assert_eq!(grid(&home, "artist:ar1").favourite, Some(true));
    assert_eq!(grid(&home, "playlist:p1").favourite, Some(true));
    assert_eq!(artist_page(&of_artist).0, Some(true));
    assert_eq!(listed(&lists, "playlist:p1").favourite, Some(true));
    assert_eq!(listed(&lists, "playlist:p2").favourite, Some(false));

    run(&vm, CollectionKind::Artist, "ar1", A::Unfavourite);
    rig.spawner.run_all();
    assert_eq!(artist_page(&of_artist).0, Some(false));
    assert_eq!(
        sent(&source),
        [
            "set_favourite artist:ar1 true",
            "set_favourite playlist:p1 true",
            "set_favourite artist:ar1 false"
        ]
    );
}

#[test]
fn where_the_server_knows_no_such_heart_nothing_is_shown_and_nothing_sent() {
    // This one has hearts for songs and albums only.
    let (rig, source) = rig_with(music());
    let lists = list(&rig, RailKind::Playlists);
    assert_eq!(listed(&lists, "playlist:p1").favourite, None);
    assert_eq!(listed(&lists, "favourites").favourite, None);
    let vm = tiles(&rig);
    for (kind, id) in [
        (CollectionKind::Artist, "ar1"),
        (CollectionKind::Playlist, "p1"),
        (CollectionKind::Audiobook, "b1"),
    ] {
        run(&vm, kind, id, A::Favourite);
    }
    rig.spawner.run_all();
    assert_eq!(vm.view().done, None);
    assert!(sent(&source).is_empty());

    // The favourites and the mixes are no playlists of the server.
    let (rig, source) = rig_with(server());
    let vm = tiles(&rig);
    for id in ["favourites", "mix:g:pop"] {
        run(&vm, CollectionKind::Playlist, id, A::Favourite);
    }
    rig.spawner.run_all();
    assert!(sent(&source).is_empty());
}

#[test]
fn tiles_and_cards_of_an_album_name_its_artist() {
    let (rig, _source) = rig_with(server());
    let home = start(&rig);
    // The grid keeps its two columns even, so of three albums it shows the first two.
    let item = grid(&home, "album:a1");
    assert_eq!(item.artist_id.as_deref(), Some("ar1"));
    let tile = &on_rails(&home, "album:a3")[0];
    assert_eq!(tile.artist_id.as_deref(), Some("ar2"));
    let cards = genre_cards(&genre(&rig));
    let card = cards.iter().find(|c| c.id == "a3").expect("a card");
    assert_eq!(card.artist_id.as_deref(), Some("ar2"));
    let lists = list(&rig, RailKind::Playlists);
    assert_eq!(listed(&lists, "playlist:p1").artist_id, None);
}
