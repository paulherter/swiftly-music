#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{NOW, music, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Album, Artist, CollectionKind, CollectionRef, Genre, ImageRef, Playlist,
};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::{MockSource, MusicError};
use swiftly_music_vm::{
    BoxFuture, GridKind, OutsideItem, OutsideKind, OutsideNewReleases, RailKind, RailsPart,
    StartIntent, StartStatus, StartVm, Tile, TileTarget, start_part,
};

fn outside_item() -> OutsideItem {
    OutsideItem {
        key: "album:rg-1".into(),
        kind: OutsideKind::Album,
        title: "Guts".into(),
        line: Some("Olivia Rodrigo".into()),
        year: Some(2023),
        image_url: Some("https://engine.example.org/cover/rg-1".into()),
        in_library: false,
    }
}

fn outside_items() -> Vec<OutsideItem> {
    let more = |n: u32, title: &str| OutsideItem {
        key: format!("album:rg-{n}"),
        title: title.into(),
        image_url: Some(format!("https://engine.example.org/cover/rg-{n}")),
        ..outside_item()
    };
    vec![outside_item(), more(2, "Sour"), more(3, "Brat")]
}

/// `music()` with enough data that every start rail has the three tiles a rail needs: two more
/// albums (2023 and 2022, both by Cleo), a second playlist and a third genre.
fn rich() -> MockSource {
    let extra = |id: &str, title: &str, year: i32| Album {
        artist: Some("Cleo".into()),
        artist_id: Some("ar3".into()),
        image: Some(ImageRef::new(id)),
        genres: vec!["Pop".into()],
        year: Some(year),
        ..Album::new(id, title)
    };
    let mut albums: Vec<Album> = ["a1", "a2", "a3"].into_iter().map(music_album).collect();
    albums.push(extra("a4", "Delta", 2023));
    albums.push(extra("a5", "Epsilon", 2022));
    let playlist = |id: &str, title: &str, count: u32| {
        PlaylistDetail::with_positions(
            Playlist {
                track_count: Some(count),
                ..Playlist::new(id, title)
            },
            vec![],
        )
    };
    let genre = |name: &str| Genre {
        name: name.into(),
        ..Genre::default()
    };
    music()
        .with_albums(albums)
        .with_playlists(vec![
            playlist("p1", "Road trip", 2),
            playlist("p2", "Running", 3),
        ])
        .with_genres(vec![
            Genre {
                album_count: Some(2),
                image: Some(ImageRef::new("a1")),
                ..genre("Pop")
            },
            genre("Rock"),
            genre("Jazz"),
        ])
}

/// `rich()` plus seven older albums by Dora (1999, Rock): twelve albums, so the page is not a small
/// library and every album rail has its place.
fn rich12() -> MockSource {
    let mut albums: Vec<Album> = ["a1", "a2", "a3", "a4", "a5"]
        .into_iter()
        .map(rich_album)
        .collect();
    for n in 6..=12 {
        albums.push(Album {
            artist: Some("Dora".into()),
            artist_id: Some("ar4".into()),
            image: Some(ImageRef::new(format!("a{n}"))),
            genres: vec!["Rock".into()],
            year: Some(1999),
            added: Some(NOW - 400 * common::DAY),
            ..Album::new(format!("a{n}"), format!("Old {n}"))
        });
    }
    rich().with_albums(albums)
}

/// One album of `rich()` by id.
fn rich_album(id: &str) -> Album {
    let page = futures_executor::block_on(swiftly_music::MusicSource::albums(
        &rich(),
        swiftly_music::source::ListQuery::new(swiftly_music::source::AlbumSort::Name),
    ))
    .expect("albums");
    page.items.into_iter().find(|a| a.id == id).expect("album")
}

struct Releases(Vec<OutsideItem>);

impl OutsideNewReleases for Releases {
    fn new_releases(
        &self,
        artists: Vec<(String, String)>,
        since: i32,
    ) -> BoxFuture<Vec<OutsideItem>> {
        assert!(!artists.is_empty(), "the library's artists are asked for");
        assert_eq!(since, 2022, "this year and the last");
        let items = self.0.clone();
        Box::pin(async move { items })
    }
}

#[test]
fn new_releases_come_from_the_engine_when_there_is_one_else_from_the_library() {
    let (rig, _source) = rig_with(rich12());
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rail = vm
        .rails()
        .rails
        .iter()
        .find(|r| r.kind == RailKind::NewReleases)
        .cloned()
        .expect("library fallback");
    assert_eq!(rail.title, "Neu erschienen");
    assert_eq!(
        rail.tiles.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["album:a1", "album:a4", "album:a5"],
        "only the albums of 2023 and 2022, newest year first"
    );

    vm.set_outside_new_releases(Arc::new(Releases(outside_items())));
    vm.send(StartIntent::OutsideChanged);
    rig.spawner.run_all();
    let rails = vm.rails();
    assert_eq!(rails.rails[0].kind, RailKind::NewReleases);
    assert_eq!(
        rails.rails[0].tiles[0].target,
        TileTarget::Outside("album:rg-1".into())
    );
    assert_eq!(
        rails
            .rails
            .iter()
            .filter(|r| r.kind == RailKind::NewReleases)
            .count(),
        1
    );
}

#[test]
fn for_fans_of_names_the_artist_and_is_left_out_without_similar_artists() {
    let (rig, _source) = rig_with(music());
    let first = vm(&rig, "de");
    loaded(&rig, &first);
    assert!(
        !kinds(&first.rails()).contains(&RailKind::Similar),
        "no data, no rail"
    );

    let source = rich12()
        .with_artists(vec![Artist::new("ar2", "Ben"), Artist::new("ar3", "Cleo")])
        .with_similar_artists("ar2", vec![Artist::new("ar3", "Cleo")]);
    let (rig, _source) = rig_with(source);
    let page = vm(&rig, "de");
    loaded(&rig, &page);
    let rails = page.rails();
    assert_eq!(
        kinds(&rails)[..3],
        [RailKind::NewReleases, RailKind::Similar, RailKind::Added],
        "after Neu erschienen, before Zuletzt hinzugefügt"
    );
    let rail = &rails.rails[1];
    assert_eq!(rail.title, "Für Fans von Ben", "a2 is the most played");
    assert_eq!(
        rail.tiles.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["album:a3", "album:a4", "album:a5"]
    );
    let en = StartVm::new(rig.core.clone(), Locale::parse("en"), now());
    loaded(&rig, &en);
    assert_eq!(en.rails().rails[1].title, "For fans of Ben");
}

#[test]
fn the_grid_shows_the_last_eight_starts_newest_first_and_the_server_fills_up() {
    let (rig, _source) = rig_with(music());
    let store = rig.core.active_store().expect("store");
    let entries = [
        (CollectionKind::Album, "a2", "Beta"),
        (CollectionKind::Playlist, "p1", "Road trip"),
        (CollectionKind::Playlist, "favourites", "Lieblingssongs"),
        (CollectionKind::Artist, "ar1", "Anna"),
        (CollectionKind::Playlist, "mix:g:rock", "Rock"),
        (CollectionKind::Album, "a2", "Beta"), // again: moves to the front, no double
    ];
    for (i, (kind, id, title)) in entries.into_iter().enumerate() {
        store.remember_recent(
            CollectionRef::new(kind, id, title),
            NOW - 10_000 + i as i64 * 1000,
        );
    }
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let grid = vm.rails().grid.clone();
    let ids: Vec<&str> = grid.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "album:a2",
            "playlist:mix:g:rock",
            "artist:ar1",
            "playlist:favourites",
            "playlist:p1",
            "album:a1"
        ],
        "newest first; the server's played album a1 fills up behind; a3 would make seven, so the last one is dropped to keep the columns even"
    );
    let kinds_of: Vec<GridKind> = grid.iter().map(|g| g.kind).collect();
    assert_eq!(
        kinds_of,
        [
            GridKind::Album,
            GridKind::Mix,
            GridKind::Artist,
            GridKind::Favourites,
            GridKind::Playlist,
            GridKind::Album
        ]
    );
    assert_eq!(grid[3].target, TileTarget::Favourites);
    assert_eq!(grid[3].title, "Lieblingssongs");
    assert!(grid[3].image.is_none());
    assert_eq!(grid[5].title, "Alpha");
    assert!(
        grid[5].image.is_some() && grid[5].tint_key.is_some(),
        "a filled-up album brings its cover"
    );
    assert!(grid.len() <= 8);
    // No "Zuletzt gehört" rail any more (the grid is it); Deine Mixe is a rail again.
    assert!(!kinds(&vm.rails()).contains(&RailKind::Recent));
    assert!(kinds(&vm.rails()).contains(&RailKind::Mixes));
}

fn vm(rig: &common::Rig, tag: &str) -> StartVm<swiftly_net::MockTransport> {
    StartVm::new(rig.core.clone(), Locale::parse(tag), now())
}

fn kinds(rails: &RailsPart) -> Vec<RailKind> {
    rails.rails.iter().map(|r| r.kind.clone()).collect()
}

fn loaded(rig: &common::Rig, vm: &StartVm<swiftly_net::MockTransport>) {
    vm.send(StartIntent::Load);
    rig.spawner.run_all();
}

#[test]
fn the_rails_come_in_page_order_with_their_texts() {
    let (rig, _source) = rig_with(rich());
    let store = rig.core.active_store().expect("store");
    store.remember_recent(
        CollectionRef::from_album(&music_album("a2"), None),
        NOW - 1000,
    );
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);

    let rails = vm.rails();
    assert_eq!(
        kinds(&rails),
        [
            RailKind::AllAlbums,
            RailKind::Mixes,
            RailKind::Playlists,
            RailKind::Genres
        ],
        "five albums are a small library: one album rail with all of them, then the rails that are not albums"
    );
    assert_eq!(
        rails.grid.len(),
        4,
        "the server's three played albums and the two fill-up albums make five; five would leave a column short, so the last one is dropped"
    );
    assert_eq!(rails.grid[0].id, "album:a2");
    let titles: Vec<&str> = rails.rails.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Deine Alben", "Deine Mixe", "Playlists", "Genres"]);
    assert_eq!(
        *vm.status(),
        StartStatus::Content {
            refreshing: false,
            outdated: false
        }
    );
}

fn music_album(id: &str) -> swiftly_music::model::Album {
    let source = music();
    let page = futures_executor::block_on(swiftly_music::MusicSource::albums(
        &source,
        swiftly_music::source::ListQuery::new(swiftly_music::source::AlbumSort::Name),
    ))
    .expect("albums");
    page.items.into_iter().find(|a| a.id == id).expect("album")
}

#[test]
fn lieblingssongs_come_first_in_playlists_and_the_new_badge_marks_added_albums() {
    let (rig, _source) = rig_with(rich());
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();

    let playlists = rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::Playlists)
        .expect("rail");
    assert_eq!(playlists.tiles[0].target, TileTarget::Favourites);
    assert_eq!(playlists.tiles[0].title, "Lieblingssongs");
    assert_eq!(playlists.tiles[0].line.as_deref(), Some("1 Song"));
    assert_eq!(playlists.tiles[1].title, "Road trip");
    assert_eq!(playlists.tiles[1].line.as_deref(), Some("2 Songs"));

    let added = rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::AllAlbums)
        .expect("rail");
    let badge = |id: &str| {
        added
            .tiles
            .iter()
            .find(|t| t.id == format!("album:{id}"))
            .expect("tile")
            .badge
            .clone()
    };
    assert_eq!(badge("a1").expect("badge").text, "NEU");
    assert!(badge("a2").is_none(), "added 90 days ago");

    // English, same data.
    let en = StartVm::new(rig.core.clone(), Locale::parse("en"), now());
    en.send(StartIntent::Load);
    rig.spawner.run_all();
    let en_rails = en.rails();
    assert_eq!(en_rails.rails[0].title, "Your albums");
    let added = en_rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::AllAlbums)
        .expect("rail");
    assert_eq!(
        added
            .tiles
            .iter()
            .find_map(|t| t.badge.as_ref())
            .expect("badge")
            .text,
        "NEW"
    );
}

#[test]
fn tiles_carry_title_line_images_per_tier_and_a_tint_key() {
    let (rig, _source) = rig_with(music());
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();

    let added = rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::AllAlbums)
        .expect("rail");
    let tile = added
        .tiles
        .iter()
        .find(|t| t.id == "album:a1")
        .expect("tile");
    assert_eq!(tile.title, "Alpha");
    assert_eq!(tile.line.as_deref(), Some("Anna"));
    let images = tile.images.as_ref().expect("images");
    assert_eq!(
        images.px120.as_deref(),
        Some("mock://https://music.example.org/image/a1?edge=120")
    );
    assert_eq!(
        images.px1200.as_deref(),
        Some("mock://https://music.example.org/image/a1?edge=1200")
    );
    assert_eq!(tile.tint_key, images.px300, "the tint key is the 300 tier");
}

#[test]
fn a_rail_with_nothing_is_left_out() {
    let source = music()
        .with_playlists(vec![])
        .with_genres(vec![])
        .with_tracks(vec![]);
    let (rig, _source) = rig_with(source);
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let kinds = kinds(&vm.rails());
    assert!(
        !kinds.contains(&RailKind::Playlists),
        "no playlists, no favourites"
    );
    assert!(!kinds.contains(&RailKind::Genres));
    assert!(kinds.contains(&RailKind::AllAlbums));
}

#[test]
fn under_twelve_albums_one_rail_shows_them_all_from_twelve_the_three_tile_rule_applies() {
    let rails_of = |count: usize| {
        let (rig, _source) = rig_with(bare(plain_albums(count, &[], &[])));
        let vm = vm(&rig, "de");
        loaded(&rig, &vm);
        vm.rails()
    };
    assert_eq!(swiftly_music_vm::RAIL_MIN_TILES, 3);
    assert_eq!(swiftly_music_vm::SMALL_LIBRARY_ALBUMS, 12);
    for count in [1, 2, 3, 11] {
        let rails = rails_of(count);
        let all = rails
            .rails
            .iter()
            .find(|r| r.kind == RailKind::AllAlbums)
            .unwrap_or_else(|| {
                panic!(
                    "{count} albums: one rail with all of them, got {:?}",
                    kinds(&rails)
                )
            });
        assert_eq!(all.tiles.len(), count, "{count} albums");
        assert_eq!(all.title, "Deine Alben");
        assert!(
            !kinds(&rails).iter().any(|k| matches!(
                k,
                RailKind::Added | RailKind::Frequent | RailKind::Random | RailKind::NewReleases
            )),
            "{count} albums: no second album rail, got {:?}",
            kinds(&rails)
        );
    }
    let twelve = rails_of(12);
    assert!(
        !kinds(&twelve).contains(&RailKind::AllAlbums),
        "{:?}",
        kinds(&twelve)
    );
    assert!(kinds(&twelve).contains(&RailKind::Added));
    assert!(
        twelve
            .rails
            .iter()
            .all(|r| r.tiles.len() >= swiftly_music_vm::RAIL_MIN_TILES),
        "{:?}",
        kinds(&twelve)
    );
}

#[test]
fn the_first_frame_comes_from_the_device_before_any_request() {
    let (rig, source) = rig_with(rich());
    loaded(&rig, &vm(&rig, "de")); // fills the cache
    let calls = source.calls().len();

    let second = vm(&rig, "de");
    second.send(StartIntent::Load);
    // Nothing ran yet: only the cache answered.
    assert_eq!(
        source.calls().len(),
        calls,
        "no request before the effect runs"
    );
    assert_eq!(rig.spawner.pending(), 1, "the refresh is queued");
    let rails = second.rails();
    assert!(
        kinds(&rails).contains(&RailKind::AllAlbums),
        "cached rails are on screen"
    );
    assert!(kinds(&rails).contains(&RailKind::Genres));
    assert_eq!(
        *second.status(),
        StartStatus::Content {
            refreshing: true,
            outdated: false
        }
    );
    rig.spawner.run_all();
    assert!(source.calls().len() > calls, "then the server is asked");
    assert_eq!(
        *second.status(),
        StartStatus::Content {
            refreshing: false,
            outdated: false
        }
    );
}

#[test]
fn a_failed_rail_keeps_its_cached_content() {
    let (rig, source) = rig_with(rich());
    loaded(&rig, &vm(&rig, "de"));

    source.fail_call("genres", Some(MusicError::Http { status: 500 }));
    source.fail_call("playlists", Some(MusicError::Http { status: 500 }));
    let second = vm(&rig, "de");
    loaded(&rig, &second);
    let kinds = kinds(&second.rails());
    assert!(
        kinds.contains(&RailKind::Genres),
        "genres stay from the cache"
    );
    assert!(kinds.contains(&RailKind::Playlists));
    assert!(kinds.contains(&RailKind::AllAlbums));
    assert!(matches!(*second.status(), StartStatus::Content { .. }));
}

#[test]
fn a_failed_rail_without_cache_is_left_out_and_the_others_show() {
    let (rig, source) = rig_with(music());
    source.fail_call("genres", Some(MusicError::Http { status: 500 }));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let kinds = kinds(&vm.rails());
    assert!(!kinds.contains(&RailKind::Genres));
    assert!(kinds.contains(&RailKind::AllAlbums));
}

#[test]
fn nothing_cached_and_every_call_failing_is_a_failed_page_that_retries() {
    let (rig, source) = rig_with(music());
    source.fail_with(Some(MusicError::Http { status: 500 }));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let StartStatus::Failed {
        message,
        retry_label,
    } = &*vm.status()
    else {
        panic!("expected Failed, got {:?}", vm.status());
    };
    assert!(!message.is_empty());
    assert_eq!(retry_label, "Erneut versuchen");
    assert!(vm.rails().rails.is_empty());

    source.fail_with(None);
    vm.send(StartIntent::Retry);
    assert_eq!(*vm.status(), StartStatus::Loading, "back to placeholders");
    rig.spawner.run_all();
    assert!(matches!(*vm.status(), StartStatus::Content { .. }));
}

#[test]
fn without_an_answer_the_remembered_page_says_why_until_the_server_is_back() {
    let gone = || MusicError::Net(swiftly_net::ErrorKind::Network { code: -1004 });
    let (rig, source) = rig_with(rich());
    let first = vm(&rig, "de");
    loaded(&rig, &first);
    assert_eq!(first.rails().outage, None, "the server answered");

    // The app starts again while the server is off.
    source.fail_with(Some(gone()));
    let vm = vm(&rig, "de");
    vm.send(StartIntent::Load);
    assert!(!vm.rails().rails.is_empty(), "remembered");
    assert_eq!(vm.rails().outage, None, "the first try is on its way");
    rig.spawner.run_all();
    assert!(matches!(*vm.status(), StartStatus::Content { .. }));
    let text = vm.rails().outage.clone().expect("said after one failure");
    assert!(!text.is_empty());

    // It stays while asked again, and goes with the answer.
    source.fail_with(None);
    vm.send(StartIntent::Refresh);
    assert_eq!(vm.rails().outage.as_deref(), Some(text.as_str()));
    rig.spawner.run_all();
    assert_eq!(vm.rails().outage, None);

    // One rail that fails is no outage.
    source.fail_call("genres", Some(gone()));
    vm.send(StartIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(vm.rails().outage, None);
}

#[test]
fn the_outage_ends_when_the_network_returns_and_a_refused_sign_in_is_none() {
    let (rig, source) = rig_with(rich());
    loaded(&rig, &vm(&rig, "de"));
    let offline = vm_offline(&rig);
    assert!(offline.rails().outage.is_some());
    offline.send(StartIntent::SetOnline(true));
    assert_eq!(offline.rails().outage, None, "before the answer is there");
    rig.spawner.run_all();
    assert_eq!(offline.rails().outage, None);

    source.fail_with(Some(MusicError::Http { status: 401 }));
    let refused = vm(&rig, "de");
    loaded(&rig, &refused);
    assert_eq!(refused.rails().outage, None);
}

#[test]
fn an_empty_server_says_so_and_offline_says_so() {
    let (rig, _source) = rig_with(MockSource::new(
        swiftly_music::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "anna"),
        "anna",
    ));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    assert_eq!(
        *vm.status(),
        StartStatus::Empty {
            title: "Hier ist noch nichts".into(),
            hint: "Sobald der Server Titel hat, stehen sie hier.".into()
        }
    );

    let (rig, _source) = rig_with(music());
    let offline = vm_offline(&rig);
    assert!(
        matches!(&*offline.status(), StartStatus::Offline { title, .. } if title == "Kein Netz")
    );
}

fn vm_offline(rig: &common::Rig) -> StartVm<swiftly_net::MockTransport> {
    let vm = vm(rig, "de");
    vm.send(StartIntent::SetOnline(false));
    loaded(rig, &vm);
    vm
}

#[test]
fn signed_out_is_its_own_status() {
    let rig = common::Rig::new(swiftly_net::MockTransport::new());
    let vm = vm(&rig, "de");
    assert_eq!(*vm.status(), StartStatus::SignedOut);
    loaded(&rig, &vm);
    assert_eq!(*vm.status(), StartStatus::SignedOut);
    assert!(vm.rails().rails.is_empty());
}

/// The recent list keeps the picture of the last play. The server's picture of today wins: for a
/// playlist and an album of the page at once, for an artist and any other album after asking.
#[test]
fn the_grid_shows_the_servers_picture_of_today_not_the_one_of_the_last_play() {
    let image = |id: &str| Some(ImageRef::new(id));
    let playlist = PlaylistDetail::with_positions(
        Playlist {
            image: image("new"),
            ..Playlist::new("p1", "Road trip")
        },
        vec![],
    );
    let (rig, source) = rig_with(
        music()
            .with_artists(vec![Artist {
                image: image("new"),
                ..Artist::new("ar1", "Anna")
            }])
            .with_playlists(vec![playlist]),
    );
    let store = rig.core.active_store().expect("store");
    for (at, kind, id) in [
        (1, CollectionKind::Artist, "ar1"),
        (2, CollectionKind::Artist, "gone"),
        (3, CollectionKind::Playlist, "p1"),
    ] {
        let entry = CollectionRef {
            image: image("old"),
            ..CollectionRef::new(kind, id, "x")
        };
        store.remember_recent(entry, NOW - 10 + at);
    }
    let start = vm(&rig, "de");
    loaded(&rig, &start);
    let kept = |id: &str| {
        store
            .load_recent()
            .into_iter()
            .find(|r| r.id == id)
            .and_then(|r| r.image)
            .map(|i| i.id)
    };
    assert_eq!(kept("ar1").as_deref(), Some("new"));
    assert_eq!(kept("gone").as_deref(), Some("old"), "no answer, no change");
    assert_eq!(kept("p1").as_deref(), Some("new"), "the car reads the list");
    let shown = |id: &str| {
        let rails = start.rails();
        let item = rails.grid.iter().find(|g| g.id == id).expect("in the grid");
        item.tint_key.clone()
    };
    let expected = swiftly_music_vm::tint_key(&*source, &image("new").expect("image"));
    assert_eq!(shown("artist:ar1"), expected);
    assert_eq!(shown("playlist:p1"), expected);
    let order: Vec<String> = store.load_recent().into_iter().map(|r| r.id).collect();
    assert_eq!(order, ["p1", "gone", "ar1"], "the order stays");

    // The page of the artist brings a newer picture: the grid follows without a refresh.
    source.replace_artists(vec![Artist {
        image: image("newest"),
        ..Artist::new("ar1", "Anna")
    }]);
    let page = swiftly_music_vm::ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(common::RecordingSink::default()),
        now(),
    );
    page.send(swiftly_music_vm::ArtistIntent::Load);
    rig.spawner.run_all();
    assert_eq!(kept("ar1").as_deref(), Some("newest"));
    let expected = swiftly_music_vm::tint_key(&*source, &image("newest").expect("image"));
    assert_eq!(shown("artist:ar1"), expected);
}

#[test]
fn the_grid_says_whose_album_it_is_also_for_a_list_of_an_older_version() {
    let (rig, _source) = rig_with(music());
    let store = rig.core.active_store().expect("store");
    // As an older version wrote them: without the artists.
    for (at, kind, id) in [
        (1, CollectionKind::Album, "a1"),
        (2, CollectionKind::Artist, "ar1"),
        (3, CollectionKind::Playlist, "favourites"),
        (4, CollectionKind::Playlist, "gone"),
    ] {
        store.remember_recent(CollectionRef::new(kind, id, "x"), NOW - 10 + at);
    }
    let start = vm(&rig, "de");
    loaded(&rig, &start);
    let line = |id: &str| {
        let rails = start.rails();
        let item = rails.grid.iter().find(|g| g.id == id).expect("in the grid");
        item.line.clone()
    };
    let expected = swiftly_music::artist_names::line(&music_album("a1").artist_names(), "de");
    assert!(expected.is_some());
    assert_eq!(line("album:a1"), expected);
    assert_eq!(line("artist:ar1").as_deref(), Some("Künstler"));
    assert_eq!(line("playlist:gone").as_deref(), Some("Playlist"));
    assert!(line("playlist:favourites").is_some());

    // What a play remembers from now on brings the artists along: no answer of the server needed.
    let remembered = CollectionRef::from_album(&music_album("a1"), None);
    assert_eq!(remembered.artists, music_album("a1").artist_names());
}

#[test]
fn the_grid_follows_the_device_list_without_a_request() {
    let (rig, source) = rig_with(music());
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let calls = source.calls().len();
    let store = rig.core.active_store().expect("store");
    store.remember_recent(CollectionRef::from_album(&music_album("a3"), None), NOW);
    vm.send(StartIntent::RecentChanged);
    let rails = vm.rails();
    assert_eq!(rails.grid[0].id, "album:a3");
    assert_eq!(rails.grid[0].title, "Gamma");
    assert_eq!(source.calls().len(), calls);
}

#[test]
fn an_account_change_rebinds_and_the_version_rings_the_changed_parts() {
    let (rig, _source) = rig_with(music());
    let vm = vm(&rig, "de");
    let before = vm.version();
    loaded(&rig, &vm);
    assert!(vm.version() > before);
    let change = futures_executor::block_on(vm.changed(before));
    assert_ne!(change.parts & start_part::RAILS, 0);
    assert_ne!(change.parts & start_part::STATUS, 0);

    // A second account: the page rebinds and shows its own (empty) server.
    let other = MockSource::new(
        swiftly_music::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "ben"),
        "ben",
    );
    let dynamic: std::sync::Arc<dyn swiftly_music::MusicSource> = std::sync::Arc::new(other);
    let mut second = common::account();
    if let swiftly_music_vm::MusicAccount::Subsonic { user, .. } = &mut second {
        *user = "ben".into();
    }
    rig.core.adopt(second, dynamic);
    loaded(&rig, &vm);
    assert!(vm.rails().rails.is_empty(), "the other account has nothing");
}

#[test]
fn albums_in_tiles_and_the_grid_carry_their_track_count_and_other_items_none() {
    let with_count = |id: &str, count: Option<u32>| {
        let mut album = music_album(id);
        album.track_count = count;
        album
    };
    let source = music().with_albums(vec![
        with_count("a1", Some(1)),
        with_count("a2", Some(2)),
        with_count("a3", None),
    ]);
    let (rig, _source) = rig_with(source);
    let store = rig.core.active_store().expect("store");
    for (i, (kind, id, title)) in [
        (CollectionKind::Album, "a2", "Beta"),
        (CollectionKind::Album, "a3", "Gamma"),
        (CollectionKind::Playlist, "p1", "Road trip"),
        // A fourth entry keeps the grid even, so nothing is trimmed away.
        (CollectionKind::Playlist, "p2", "Running"),
    ]
    .into_iter()
    .enumerate()
    {
        store.remember_recent(
            CollectionRef::new(kind, id, title),
            NOW - 10_000 + i as i64 * 1000,
        );
    }
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();

    let count_of = |id: &str| {
        rails
            .grid
            .iter()
            .find(|g| g.id == id)
            .unwrap_or_else(|| {
                let ids: Vec<&str> = rails.grid.iter().map(|g| g.id.as_str()).collect();
                panic!("grid item {id} in {ids:?}")
            })
            .track_count
    };
    // A single drops out of the recently heard list by its own rule, so it never shows in the
    // grid; the count of the others does.
    assert_eq!(count_of("album:a2"), Some(2));
    assert_eq!(count_of("album:a3"), None, "the server did not say");
    assert_eq!(count_of("playlist:p1"), None, "not an album");

    // Every rail that shows an album shows its count; the albums sit in different rails.
    let tiles: Vec<&Tile> = rails.rails.iter().flat_map(|r| r.tiles.iter()).collect();
    for (id, want) in [
        ("album:a1", Some(1)),
        ("album:a2", Some(2)),
        ("album:a3", None),
    ] {
        let found: Vec<Option<u32>> = tiles
            .iter()
            .filter(|t| t.id == id)
            .map(|t| t.track_count)
            .collect();
        assert!(!found.is_empty(), "{id} shows in a rail");
        assert!(found.iter().all(|c| *c == want), "{id}: {found:?}");
    }
    assert!(
        tiles
            .iter()
            .filter(|t| !t.id.starts_with("album:"))
            .all(|t| t.track_count.is_none())
    );
}

// ------------------------------------------------------------------ never empty, never cluttered

/// `count` plain albums the server never counted a play for: title `Album <n>`, cover, `genres`
/// in turns, `years` in turns (none when empty), added one day apart (the first one newest).
fn plain_albums(count: usize, genres: &[&str], years: &[i32]) -> Vec<Album> {
    (1..=count)
        .map(|n| Album {
            artist: Some(format!("Artist {}", n % 7)),
            artist_id: Some(format!("ar{}", n % 7)),
            image: Some(ImageRef::new(format!("b{n}"))),
            genres: genres
                .get(n % genres.len().max(1))
                .map(|g| vec![(*g).to_owned()])
                .unwrap_or_default(),
            year: years.get(n % years.len().max(1)).copied(),
            play_count: Some(0),
            added: Some(NOW - n as i64 * common::DAY),
            ..Album::new(format!("b{n}"), format!("Album {n}"))
        })
        .collect()
}

fn bare(albums: Vec<Album>) -> MockSource {
    music()
        .with_albums(albums)
        .with_tracks(vec![])
        .with_playlists(vec![])
        .with_genres(vec![])
}

/// Every rail has at least three tiles and no album stands in more than two rails.
fn assert_shaped(rails: &RailsPart) {
    assert!(
        rails.rails.len() <= swiftly_music_vm::MAX_RAILS,
        "{:?}",
        kinds(rails)
    );
    for rail in &rails.rails {
        assert!(
            rail.tiles.len() >= swiftly_music_vm::RAIL_MIN_TILES,
            "{:?} has {} tiles",
            rail.kind,
            rail.tiles.len()
        );
    }
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for tile in rails.rails.iter().flat_map(|r| r.tiles.iter()) {
        if tile.id.starts_with("album:") {
            *seen.entry(tile.id.as_str()).or_default() += 1;
        }
    }
    for (id, n) in seen {
        assert!(
            n <= swiftly_music_vm::ALBUM_MAX_RAILS,
            "{id} stands in {n} rails: {:?}",
            kinds(rails)
        );
    }
}

#[test]
fn a_small_library_without_play_counts_still_gets_three_rails() {
    // Fifteen albums, three genres, years in the nineties, no history at all.
    let source = bare(plain_albums(
        15,
        &["Pop", "Rock", "Jazz"],
        &[1991, 1994, 1997],
    ))
    .with_genres(
        ["Pop", "Rock", "Jazz"]
            .into_iter()
            .map(|g| Genre {
                name: g.into(),
                ..Genre::default()
            })
            .collect(),
    );
    let (rig, _source) = rig_with(source);
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    assert_shaped(&rails);
    assert!(
        rails.rails.len() >= swiftly_music_vm::MIN_RAILS,
        "{:?}",
        kinds(&rails)
    );
    assert_eq!(kinds(&rails)[0], RailKind::Added);
    assert!(
        !kinds(&rails).contains(&RailKind::Frequent),
        "nothing was played"
    );
    assert!(
        !kinds(&rails).contains(&RailKind::Unheard),
        "a server without play counts calls nothing unheard"
    );
    let decade = rails
        .rails
        .iter()
        .find(|r| matches!(r.kind, RailKind::Decade { .. }))
        .expect("the nineties fill in");
    assert_eq!(decade.kind, RailKind::Decade { from: 1990 });
    assert_eq!(decade.title, "Aus den 90er Jahren");
    assert!(matches!(*vm.status(), StartStatus::Content { .. }));
}

#[test]
fn two_albums_show_in_the_grid_and_in_one_rail() {
    let (rig, _source) = rig_with(bare(plain_albums(2, &[], &[])));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    assert_eq!(rails.grid.len(), 2, "both albums fill the grid");
    // One album rail ("Deine Alben" with both albums); the mixes built from them are the only other rail.
    assert_eq!(
        kinds(&rails),
        [RailKind::AllAlbums, RailKind::Mixes],
        "one album rail of a small library, next to the mixes"
    );
    assert_eq!(rails.rails[0].tiles.len(), 2);
    assert!(
        matches!(*vm.status(), StartStatus::Content { .. }),
        "the grid is content: {:?}",
        vm.status()
    );
}

#[test]
fn no_albums_but_one_playlist_is_an_empty_page_not_a_blank_one() {
    let source = bare(vec![]).with_playlists(vec![PlaylistDetail::with_positions(
        Playlist::new("p1", "Road trip"),
        vec![],
    )]);
    let (rig, _source) = rig_with(source);
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    assert!(vm.rails().rails.is_empty() && vm.rails().grid.is_empty());
    assert!(
        matches!(*vm.status(), StartStatus::Empty { .. }),
        "{:?}",
        vm.status()
    );
}

#[test]
fn a_mid_sized_library_without_history_splits_the_random_albums_in_two() {
    // Thirty albums of one artist, no years, no genres, no playlists, no play counts: only Zuletzt
    // hinzugefügt and Zufällige Alben would stand (one artist makes one mix, too few), so the
    // random albums are split to reach three rails.
    let albums: Vec<Album> = plain_albums(30, &[], &[])
        .into_iter()
        .map(|a| Album {
            artist: Some("Solo".into()),
            artist_id: Some("ar1".into()),
            ..a
        })
        .collect();
    let (rig, _source) = rig_with(bare(albums));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    assert_shaped(&rails);
    assert_eq!(
        kinds(&rails),
        [RailKind::Added, RailKind::Random, RailKind::Discover]
    );
    let random: Vec<&str> = rails.rails[1].tiles.iter().map(|t| t.id.as_str()).collect();
    let more: Vec<&str> = rails.rails[2].tiles.iter().map(|t| t.id.as_str()).collect();
    assert!(
        random.iter().all(|id| !more.contains(id)),
        "the halves do not repeat"
    );
    assert_eq!(rails.rails[2].title, "Mehr zum Entdecken");
}

#[test]
fn a_genre_rail_names_its_genre() {
    let (rig, _source) = rig_with(bare(plain_albums(40, &["Pop", "Rock", "Jazz"], &[])));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    assert_shaped(&rails);
    let genre = rails
        .rails
        .iter()
        .find(|r| matches!(r.kind, RailKind::GenreAlbums { .. }))
        .expect("a genre rail");
    let RailKind::GenreAlbums { name } = &genre.kind else {
        unreachable!()
    };
    assert_eq!(genre.title, format!("{name}-Alben"));
    assert!(genre.tiles.iter().all(|t| t.id.starts_with("album:")));
    let en = StartVm::new(rig.core.clone(), Locale::parse("en"), now());
    loaded(&rig, &en);
    let en_genre = en
        .rails()
        .rails
        .iter()
        .find(|r| r.kind == genre.kind)
        .map(|r| r.title.clone())
        .expect("the same rail in English");
    assert_eq!(en_genre, format!("{name} albums"));
}

#[test]
fn a_rich_library_shows_at_most_eight_rails_and_the_derived_fillers_go_first() {
    // Forty albums with play counts (the more the older), old last plays for most, five favourites,
    // four decades, three genres and playlists: more than eight rails are possible.
    let albums: Vec<Album> = plain_albums(40, &["Pop", "Rock", "Jazz"], &[])
        .into_iter()
        .enumerate()
        .map(|(i, album)| {
            let n = i as i64 + 1;
            Album {
                play_count: Some(u32::try_from(n).expect("small")),
                last_played: Some(NOW - n * 5 * common::DAY),
                favourite: n <= 5,
                year: Some(1980 + i32::try_from(n).expect("small")),
                ..album
            }
        })
        .collect();
    let source = music()
        .with_albums(albums)
        .with_playlists(vec![
            PlaylistDetail::with_positions(Playlist::new("p1", "Road trip"), vec![]),
            PlaylistDetail::with_positions(Playlist::new("p2", "Running"), vec![]),
        ])
        .with_genres(
            ["Pop", "Rock", "Jazz"]
                .into_iter()
                .map(|g| Genre {
                    name: g.into(),
                    ..Genre::default()
                })
                .collect(),
        );
    let (rig, _source) = rig_with(source);
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    assert_shaped(&rails);
    let kinds = kinds(&rails);
    assert_eq!(kinds.len(), swiftly_music_vm::MAX_RAILS, "{kinds:?}");
    for core in [
        RailKind::Added,
        RailKind::Frequent,
        RailKind::Mixes,
        RailKind::Playlists,
        RailKind::Random,
        RailKind::Genres,
    ] {
        assert!(kinds.contains(&core), "{core:?} stays: {kinds:?}");
    }
    for filler in [RailKind::Rediscover, RailKind::FavouriteAlbums] {
        assert!(
            kinds.contains(&filler),
            "the first fillers stay, {filler:?}: {kinds:?}"
        );
    }
    assert!(
        !kinds
            .iter()
            .any(|k| matches!(k, RailKind::Decade { .. } | RailKind::GenreAlbums { .. })),
        "the lowest fillers go first: {kinds:?}"
    );
    let position = |kind: &RailKind| kinds.iter().position(|k| k == kind).expect("present");
    assert!(position(&RailKind::Frequent) < position(&RailKind::Mixes));
    assert!(position(&RailKind::Mixes) < position(&RailKind::Playlists));
    assert!(position(&RailKind::Playlists) < position(&RailKind::Rediscover));
    assert!(position(&RailKind::Rediscover) < position(&RailKind::FavouriteAlbums));
    assert!(position(&RailKind::Rediscover) < position(&RailKind::Random));
    assert!(position(&RailKind::Random) < position(&RailKind::Genres));
    let rediscover = rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::Rediscover)
        .expect("rediscover");
    assert_eq!(rediscover.title, "Wiederentdecken");
    assert!(rediscover.tiles.len() <= 12);
}

#[test]
fn deine_mixe_come_from_the_loaded_albums_when_nothing_was_heard() {
    let (rig, _source) = rig_with(bare(plain_albums(12, &["Pop", "Rock", "Jazz"], &[])));
    let vm = vm(&rig, "de");
    loaded(&rig, &vm);
    let rails = vm.rails();
    let mixes = rails
        .rails
        .iter()
        .find(|r| r.kind == RailKind::Mixes)
        .expect("mixes from the loaded albums");
    assert_eq!(mixes.title, "Deine Mixe");
    assert!(
        mixes.tiles.len() >= 3 && mixes.tiles.len() <= 6,
        "{}",
        mixes.tiles.len()
    );
    assert!(
        mixes
            .tiles
            .iter()
            .all(|t| t.mosaic.len() == 4 && t.id.starts_with("mix:"))
    );
}

/// A second account on the same server, which gives the same ids to other pictures: its source
/// knows no artist, so only somebody else's answer could change its list.
fn sign_in_ben(core: &swiftly_music_vm::MusicCore<swiftly_net::MockTransport>) {
    let account = swiftly_music_vm::MusicAccount::Subsonic {
        server: "https://music.example.org".into(),
        user: "ben".into(),
        password: "pw".into(),
        api_key: None,
        mode: swiftly_music_vm::StoredMode::Token,
        server_name: "Navidrome".into(),
        server_description: "Navidrome 0.64.0".into(),
    };
    let key = swiftly_music::AccountKey::new("https://music.example.org", "ben");
    core.adopt(account, Arc::new(music().with_account(key)));
    let store = core.active_store().expect("store");
    store.remember_recent(artist_with_picture("bens"), NOW - 5);
}

fn artist_with_picture(image: &str) -> CollectionRef {
    CollectionRef {
        image: Some(ImageRef::new(image)),
        ..CollectionRef::new(CollectionKind::Artist, "ar1", "Anna")
    }
}

fn kept_picture(core: &swiftly_music_vm::MusicCore<swiftly_net::MockTransport>) -> Option<String> {
    let list = core.active_store().expect("store").load_recent();
    let entry = list.into_iter().find(|r| r.id == "ar1").expect("kept");
    entry.image.map(|i| i.id)
}

fn annas_server() -> MockSource {
    rich().with_artists(vec![Artist {
        image: Some(ImageRef::new("annas")),
        ..Artist::new("ar1", "Anna")
    }])
}

#[test]
fn an_artist_page_of_one_account_does_not_write_into_the_list_of_the_next() {
    let (rig, _source) = rig_with(annas_server());
    let page = swiftly_music_vm::ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(common::RecordingSink::default()),
        now(),
    );
    page.send(swiftly_music_vm::ArtistIntent::Load);
    // The answer comes after the account changed.
    sign_in_ben(&rig.core);
    rig.spawner.run_all();
    assert!(
        matches!(
            page.view().screen,
            swiftly_music_vm::ArtistScreen::Loaded { .. }
        ),
        "{:?}",
        page.view().screen
    );
    assert_eq!(kept_picture(&rig.core).as_deref(), Some("bens"));
}

/// The account changes while the new releases, the last thing a refresh waits for, are read.
struct SwitchesAccount(
    swiftly_music_vm::MusicCore<swiftly_net::MockTransport>,
    std::sync::atomic::AtomicU32,
);

impl OutsideNewReleases for SwitchesAccount {
    fn new_releases(&self, _: Vec<(String, String)>, _: i32) -> BoxFuture<Vec<OutsideItem>> {
        if self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            sign_in_ben(&self.0);
        }
        Box::pin(async { Vec::new() })
    }
}

#[test]
fn a_refresh_for_one_account_does_not_write_into_the_list_of_the_next() {
    let (rig, source) = rig_with(annas_server());
    let store = rig.core.active_store().expect("store");
    store.remember_recent(artist_with_picture("old"), NOW - 5);
    let start = vm(&rig, "de");
    let switch = Arc::new(SwitchesAccount(rig.core.clone(), 0.into()));
    start.set_outside_new_releases(switch.clone());
    loaded(&rig, &start);
    assert!(
        switch.1.load(std::sync::atomic::Ordering::SeqCst) > 0,
        "the account changed"
    );
    assert!(
        source.calls().iter().any(|c| c == "artist ar1"),
        "Anna's answer was there"
    );
    assert_eq!(kept_picture(&rig.core).as_deref(), Some("bens"));
}
