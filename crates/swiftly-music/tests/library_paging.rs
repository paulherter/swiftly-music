//! Library paging (songs, artists, albums), the order of the library and the search lists:
//! pages append without a duplicate even when the server's catalogue shifts between two pages,
//! a failed page stops paging, the sorts are permutations in the promised order.

#![allow(clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use futures_executor::block_on;
use proptest::prelude::*;
use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_music::library::{Capsule, Library, SearchKind, search_entries};
use swiftly_music::library_order::{LibraryEntry, LibrarySort, order_library};
use swiftly_music::list_state::{ListEvent, ListState, Origin, Paging};
use swiftly_music::model::{Album, AlbumKind, Artist, Playlist, SourceKind, Track, UnixMillis};
use swiftly_music::source::SearchResults;
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_rules::natural_order::StandardCollator;

fn collator() -> Arc<StandardCollator> {
    Arc::new(StandardCollator::new("de").expect("collator"))
}

fn lib() -> Library {
    Library::new(collator())
}

fn cache() -> EntityCache {
    EntityCache::in_memory(CacheConfig::default()).expect("cache")
}

fn source() -> MockSource {
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example", "u1"),
        "paul",
    )
}

fn songs(n: usize) -> Vec<Track> {
    (0..n)
        .map(|i| Track::new(format!("t{i:03}"), format!("Song {i:03}")))
        .collect()
}

fn artists(n: usize) -> Vec<Artist> {
    (0..n)
        .map(|i| Artist::new(format!("k{i:03}"), format!("Artist {i:03}")))
        .collect()
}

fn ids(state: &ListState<LibraryEntry>) -> Vec<String> {
    state.items().iter().map(LibraryEntry::key).collect()
}

fn assert_distinct(ids: &[String]) {
    let set: HashSet<&String> = ids.iter().collect();
    assert_eq!(set.len(), ids.len(), "duplicate rows: {ids:?}");
}

fn calls(source: &MockSource, name: &str) -> usize {
    source
        .calls()
        .iter()
        .filter(|c| c.starts_with(name))
        .count()
}

// ------------------------------------------------------------------ songs

#[test]
fn songs_page_in_hundreds_to_the_end_without_a_duplicate() {
    let source = source().with_tracks(songs(250));
    let (cache, mut library) = (cache(), lib());
    block_on(library.refresh_songs(&source, &cache, true));
    let shelf = library.shelf(Some(Capsule::Songs));
    assert_eq!(shelf.items().len(), 100);
    assert_eq!(shelf.origin(), Some(Origin::Server));
    assert!(library.has_more(Some(Capsule::Songs)));
    assert_eq!(library.count(Some(Capsule::Songs)), Some(250));

    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 200);
    assert!(library.has_more(Some(Capsule::Songs)));

    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    let shelf = library.shelf(Some(Capsule::Songs));
    assert_eq!(shelf.items().len(), 250);
    assert!(!library.has_more(Some(Capsule::Songs)));
    let all = ids(&shelf);
    assert_distinct(&all);
    let mut sorted = all.clone();
    sorted.sort();
    assert_eq!(all, sorted, "the server's order is kept across pages");
}

#[test]
fn a_page_at_the_end_asks_nobody() {
    let source = source().with_tracks(songs(30));
    let (cache, mut library) = (cache(), lib());
    block_on(library.refresh_songs(&source, &cache, true));
    assert!(!library.has_more(Some(Capsule::Songs)));
    let before = calls(&source, "tracks");
    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    assert_eq!(
        calls(&source, "tracks"),
        before,
        "no request for a complete list"
    );
    assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 30);
}

#[test]
fn a_failed_page_stops_paging_and_keeps_the_rows() {
    let source = source().with_tracks(songs(250));
    let (cache, mut library) = (cache(), lib());
    block_on(library.refresh_songs(&source, &cache, true));
    source.fail_call("tracks", Some(MusicError::Http { status: 500 }));
    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    let shelf = library.shelf(Some(Capsule::Songs));
    assert_eq!(shelf.items().len(), 100, "rows stay");
    assert!(shelf.is_loaded(), "no error screen over a shown list");
    assert!(!library.has_more(Some(Capsule::Songs)), "paging stopped");
}

#[test]
fn songs_that_shift_between_two_pages_never_show_twice() {
    let source = source().with_tracks(songs(250));
    let (cache, mut library) = (cache(), lib());
    block_on(library.refresh_songs(&source, &cache, true));
    // A song that sorts first arrives on the server: page two now starts with the last song of page one.
    let mut shifted = songs(250);
    shifted.push(Track::new("new", "Aaa first"));
    source.replace_tracks(shifted);
    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
    let all = ids(&library.shelf(Some(Capsule::Songs)));
    assert_distinct(&all);
}

#[test]
fn a_refresh_keeps_what_was_scrolled_past_and_starts_over_when_the_server_has_more() {
    let source = source()
        .with_tracks(songs(250))
        .with_artists(artists(450))
        .with_albums(
            (0..230)
                .map(|i| Album::new(format!("a{i:03}"), format!("Album {i:03}")))
                .collect(),
        );
    let (cache, mut library) = (cache(), lib());
    library.set_sort(LibrarySort::Name);
    block_on(library.refresh(&source, &cache, true));
    block_on(library.refresh_songs(&source, &cache, true));
    let capsules = [Capsule::Songs, Capsule::Artists, Capsule::Albums];
    for c in capsules {
        block_on(library.load_more(Some(c), &source, &cache));
    }
    let shown = capsules.map(|c| ids(&library.shelf(Some(c))));
    assert_eq!(shown.each_ref().map(Vec::len), [200, 400, 200]);

    block_on(library.refresh(&source, &cache, true));
    block_on(library.refresh_songs(&source, &cache, true));
    assert_eq!(capsules.map(|c| ids(&library.shelf(Some(c)))), shown);
    // Paging goes on where it was.
    for c in capsules {
        block_on(library.load_more(Some(c), &source, &cache));
        assert!(!library.has_more(Some(c)));
    }
    assert_eq!(
        capsules.map(|c| library.shelf(Some(c)).items().len()),
        [250, 450, 230]
    );

    // One more on the server: the rows behind the first page may have moved.
    let mut more = songs(250);
    more.push(Track::new("new", "Zzz last"));
    source.replace_tracks(more);
    block_on(library.refresh_songs(&source, &cache, true));
    assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 100);
    assert!(library.has_more(Some(Capsule::Songs)));
}

// ------------------------------------------------------------------ artists and albums

#[test]
fn artists_page_in_twohundreds_and_a_shift_never_duplicates() {
    let source = source().with_artists(artists(450));
    let (cache, mut library) = (cache(), lib());
    block_on(library.refresh(&source, &cache, true));
    assert!(library.has_more(Some(Capsule::Artists)));
    let mut shifted = artists(450);
    shifted.push(Artist::new("new", "Aaa first"));
    source.replace_artists(shifted);
    for _ in 0..4 {
        block_on(library.load_more(Some(Capsule::Artists), &source, &cache));
    }
    let shelf = library.shelf(Some(Capsule::Artists));
    assert_distinct(&ids(&shelf));
    assert!(shelf.items().len() >= 450);
    assert!(!library.has_more(Some(Capsule::Artists)));
}

#[test]
fn albums_page_by_name_without_singles_or_duplicates() {
    let albums: Vec<Album> = (0..230)
        .map(|i| Album::new(format!("a{i:03}"), format!("Album {i:03}")))
        .collect();
    let source = source().with_albums(albums);
    let (cache, mut library) = (cache(), lib());
    library.set_sort(LibrarySort::Name);
    block_on(library.refresh(&source, &cache, true));
    while library.has_more(Some(Capsule::Albums)) {
        block_on(library.load_more(Some(Capsule::Albums), &source, &cache));
    }
    let shelf = library.shelf(Some(Capsule::Albums));
    assert_eq!(shelf.items().len(), 230);
    let all = ids(&shelf);
    assert_distinct(&all);
    let mut sorted = all.clone();
    sorted.sort();
    assert_eq!(all, sorted, "A to Z across the pages");
}

const SORTS: [LibrarySort; 6] = [
    LibrarySort::Recent,
    LibrarySort::RecentlyPlayed,
    LibrarySort::RecentlyAdded,
    LibrarySort::Name,
    LibrarySort::Artist,
    LibrarySort::Year,
];

/// Many albums whose names, times, artists and years run across each other; a third was played, some are singles.
fn mixed_up(n: usize) -> Vec<Album> {
    (0..n)
        .map(|i| {
            // Even times for one, odd ones for the other: no two albums share a time.
            let time = |k: usize, odd: usize| {
                UnixMillis::try_from(1_000_000 + (i * k) % 1009 * 2 + odd).expect("a time")
            };
            Album {
                added: Some(time(367, 0)),
                last_played: (i % 3 == 0).then(|| time(701, 1)),
                artist: Some(format!("Artist {:03}", (i * 13) % 41)),
                year: i32::try_from(1960 + (i * 7) % 60).ok(),
                kind: (i % 17 == 5).then_some(AlbumKind::Single),
                ..Album::new(format!("a{i:03}"), format!("Album {:03}", (i * 211) % 1009))
            }
        })
        .collect()
}

/// Pages the list under `capsule` to its end. Whatever stood before a page stands at the same place after it.
fn page_through(
    library: &mut Library,
    capsule: Option<Capsule>,
    source: &MockSource,
    cache: &EntityCache,
) -> Vec<String> {
    let mut stood = ids(&library.shelf(capsule));
    let mut pages = 0;
    while library.has_more(capsule) {
        block_on(library.load_more(capsule, source, cache));
        let now = ids(&library.shelf(capsule));
        assert!(
            now.starts_with(&stood),
            "{:?}: page {pages} moved what already stood",
            library.sort()
        );
        stood = now;
        pages += 1;
        assert!(pages < 100, "the list never ends");
    }
    assert_distinct(&stood);
    stood
}

#[test]
fn every_order_pages_on_without_moving_an_album_and_ends_as_the_whole_list_in_order() {
    let albums = mixed_up(700);
    let entries: Vec<LibraryEntry> = albums
        .iter()
        .filter(|a| a.kind != Some(AlbumKind::Single))
        .cloned()
        .map(LibraryEntry::Album)
        .collect();
    let source = source().with_albums(albums);
    for sort in SORTS {
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        let paged = page_through(&mut library, Some(Capsule::Albums), &source, &cache);
        let whole: Vec<String> = order_library(&entries, sort, &HashMap::new(), &collator())
            .iter()
            .map(LibraryEntry::key)
            .collect();
        assert_eq!(paged, whole, "{sort:?}");
    }
}

#[test]
fn everything_mixed_pages_on_without_moving_a_row() {
    let source = source()
        .with_albums(mixed_up(430))
        .with_artists(artists(450));
    for sort in SORTS {
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        assert!(
            !library.shelf(None).items().is_empty(),
            "{sort:?}: never an empty page"
        );
        let all = page_through(&mut library, None, &source, &cache);
        let singles = (0..430).filter(|i| i % 17 == 5).count();
        assert_eq!(
            all.len(),
            430 - singles + 450,
            "{sort:?}: nothing is missing"
        );
    }
}

/// A server leaves out "The" when it sorts, this device does not: the mixed list keeps the server's order all the same.
#[test]
fn everything_mixed_keeps_the_order_of_a_server_that_sorts_names_its_own_way() {
    let albums: Vec<Album> = mixed_up(430)
        .into_iter()
        .enumerate()
        .map(|(i, album)| Album {
            title: if i % 3 == 0 {
                format!("The {}", album.title)
            } else {
                album.title.clone()
            },
            ..album
        })
        .collect();
    let source = source().with_albums(albums).with_artists(artists(450));
    for sort in SORTS {
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        assert!(
            !library.shelf(None).items().is_empty(),
            "{sort:?}: never an empty page"
        );
        let mut stood = ids(&library.shelf(None));
        while library.has_more(None) {
            block_on(library.load_more(None, &source, &cache));
            let now = ids(&library.shelf(None));
            assert!(
                now.starts_with(&stood),
                "{sort:?}: a page moved what already stood"
            );
            // What is heard elsewhere arranges the list anew: with nothing new in it, no row moves.
            library.set_played_on_device(&[]);
            assert_eq!(
                ids(&library.shelf(None)),
                now,
                "{sort:?}: a row moved without a reason"
            );
            stood = now;
        }
        for (capsule, kind) in [(Capsule::Albums, "album:"), (Capsule::Artists, "artist:")] {
            let of_kind: Vec<String> = stood
                .iter()
                .filter(|id| id.starts_with(kind))
                .cloned()
                .collect();
            assert_eq!(
                of_kind,
                ids(&library.shelf(Some(capsule))),
                "{sort:?}: {kind} in the server's order"
            );
        }
    }
}

#[test]
fn albums_added_at_the_same_moment_come_once_each() {
    let albums: Vec<Album> = (0..350)
        .map(|i| Album {
            added: Some(1_000_000),
            ..Album::new(format!("a{i:03}"), format!("Album {i:03}"))
        })
        .collect();
    let source = source().with_albums(albums);
    for sort in SORTS {
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        let all = page_through(&mut library, Some(Capsule::Albums), &source, &cache);
        assert_eq!(all.len(), 350, "{sort:?}");
    }
}

#[test]
fn an_album_that_arrives_on_the_server_between_two_pages_moves_nothing() {
    for sort in SORTS {
        let source = source().with_albums(mixed_up(500));
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        let mut more = mixed_up(500);
        more.push(Album {
            added: Some(9_000_000),
            last_played: Some(9_000_000),
            year: Some(2030),
            artist: Some("Aaa".into()),
            ..Album::new("new", "Aaa first")
        });
        source.replace_albums(more);
        let singles = (0..500).filter(|i| i % 17 == 5).count();
        let all = page_through(&mut library, Some(Capsule::Albums), &source, &cache);
        let known = all.iter().filter(|id| *id != "album:new").count();
        assert_eq!(known, 500 - singles, "{sort:?}: nothing is missing");
    }
}

#[test]
fn without_the_played_list_the_other_one_goes_on_to_its_end() {
    let source = source().with_albums(mixed_up(400));
    let singles = (0..400).filter(|i| i % 17 == 5).count();
    let gone = Some(MusicError::Http { status: 500 });
    for sort in [LibrarySort::Recent, LibrarySort::RecentlyPlayed] {
        for fails_at_first in [true, false] {
            source.fail_call(
                "albums RecentlyPlayed",
                gone.clone().filter(|_| fails_at_first),
            );
            let (cache, mut library) = (cache(), lib());
            library.set_sort(sort);
            block_on(library.refresh(&source, &cache, true));
            source.fail_call("albums RecentlyPlayed", gone.clone());
            let all = page_through(&mut library, Some(Capsule::Albums), &source, &cache);
            assert_eq!(all.len(), 400 - singles, "{sort:?}");
        }
    }
}

#[test]
fn a_page_that_failed_is_asked_for_again_and_nothing_is_missing() {
    let source = source().with_albums(mixed_up(400));
    let singles = (0..400).filter(|i| i % 17 == 5).count();
    for sort in SORTS {
        let (cache, mut library) = (cache(), lib());
        library.set_sort(sort);
        block_on(library.refresh(&source, &cache, true));
        let stood = ids(&library.shelf(Some(Capsule::Albums)));
        source.fail_call("albums", Some(MusicError::Http { status: 500 }));
        block_on(library.load_more(Some(Capsule::Albums), &source, &cache));
        source.fail_call("albums", None);
        assert_eq!(
            ids(&library.shelf(Some(Capsule::Albums))),
            stood,
            "{sort:?}"
        );
        assert!(
            matches!(library.paging(Some(Capsule::Albums)), Paging::Failed(_)),
            "{sort:?}"
        );
        library.retry_paging(Some(Capsule::Albums));
        let all = page_through(&mut library, Some(Capsule::Albums), &source, &cache);
        assert_eq!(all.len(), 400 - singles, "{sort:?}");
    }
}

// ------------------------------------------------------------------ list state, property style

fn state_with(items: Vec<u8>, next: Option<usize>) -> ListState<u8> {
    ListState::Loaded {
        items,
        origin: Origin::Server,
        paging: Paging::from_next(next),
    }
}

proptest! {
    #[test]
    fn appended_pages_concatenate_in_order(
        first in prop::collection::vec(any::<u8>(), 1..8),
        pages in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..8), 0..6),
    ) {
        let mut state = state_with(first.clone(), Some(first.len()));
        let mut expected = first;
        for page in pages {
            expected.extend(page.iter().copied());
            state.apply(ListEvent::Appended { items: page, next: Some(expected.len()) });
            prop_assert_eq!(state.items(), &expected[..]);
        }
        state.apply(ListEvent::Appended { items: Vec::new(), next: None });
        prop_assert_eq!(state.next(), None);
        prop_assert_eq!(state.items(), &expected[..]);
    }

    #[test]
    fn a_late_page_never_revives_a_list_that_is_not_shown(items in prop::collection::vec(any::<u8>(), 0..5)) {
        for start in [ListState::<u8>::Loading, ListState::Empty, ListState::Offline] {
            let mut state = start.clone();
            state.apply(ListEvent::Appended { items: items.clone(), next: None });
            prop_assert_eq!(state, start);
        }
    }

    #[test]
    fn a_failed_page_keeps_every_row_and_ends_paging(items in prop::collection::vec(any::<u8>(), 1..8)) {
        let mut state = state_with(items.clone(), Some(items.len()));
        state.apply(ListEvent::PagingFailed);
        prop_assert_eq!(state.items(), &items[..]);
        prop_assert_eq!(state.next(), None);
        prop_assert!(state.is_loaded());
        prop_assert_eq!(state.paging(), Paging::Failed(items.len()));
        state.apply(ListEvent::PagingRetry);
        prop_assert_eq!(state.next(), Some(items.len()));
    }
}

// ------------------------------------------------------------------ order and search lists

fn entry_strategy() -> impl Strategy<Value = LibraryEntry> {
    (
        0u8..4,
        0u32..40,
        "[a-zA-Z0-9 ]{1,6}",
        prop::option::of(0i64..1000),
        prop::option::of(0i64..1000),
    )
        .prop_map(|(kind, n, name, added, played)| match kind {
            0 => LibraryEntry::Playlist(Playlist {
                changed: added,
                ..Playlist::new(format!("p{n}"), name)
            }),
            1 => LibraryEntry::Album(Album {
                added,
                last_played: played,
                ..Album::new(format!("a{n}"), name)
            }),
            2 => LibraryEntry::Artist(Artist::new(format!("k{n}"), name)),
            _ => LibraryEntry::Track(Track::new(format!("t{n}"), name)),
        })
}

fn unique(entries: Vec<LibraryEntry>) -> Vec<LibraryEntry> {
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .filter(|e| seen.insert(e.key()))
        .collect()
}

proptest! {
    #[test]
    fn every_sort_is_a_permutation(entries in prop::collection::vec(entry_strategy(), 0..25)) {
        let entries = unique(entries);
        let collator = collator();
        for sort in [LibrarySort::Recent, LibrarySort::RecentlyPlayed, LibrarySort::RecentlyAdded, LibrarySort::Name, LibrarySort::Artist, LibrarySort::Year] {
            let out = order_library(&entries, sort, &HashMap::new(), &collator);
            let mut a: Vec<String> = entries.iter().map(LibraryEntry::key).collect();
            let mut b: Vec<String> = out.iter().map(LibraryEntry::key).collect();
            a.sort();
            b.sort();
            prop_assert_eq!(a, b);
        }
    }

    #[test]
    fn recently_added_runs_newest_first_with_the_undated_behind(entries in prop::collection::vec(entry_strategy(), 0..25)) {
        let entries = unique(entries);
        let out = order_library(&entries, LibrarySort::RecentlyAdded, &HashMap::new(), &collator());
        let times: Vec<Option<i64>> = out.iter().map(LibraryEntry::added).collect();
        let dated: Vec<i64> = times.iter().copied().take_while(Option::is_some).flatten().collect();
        prop_assert!(dated.windows(2).all(|w| w[0] >= w[1]), "{dated:?}");
        prop_assert!(times[dated.len()..].iter().all(Option::is_none), "undated entries come last: {times:?}");
    }

    #[test]
    fn the_device_time_lifts_an_entry_in_recently_played(entries in prop::collection::vec(entry_strategy(), 1..20), pick in any::<prop::sample::Index>()) {
        let entries = unique(entries);
        let chosen = entries[pick.index(entries.len())].key();
        let played = HashMap::from([(chosen.clone(), 1_000_000i64)]);
        let out = order_library(&entries, LibrarySort::RecentlyPlayed, &played, &collator());
        prop_assert_eq!(out[0].key(), chosen, "a time later than any server time stands first");
    }
}

fn results() -> SearchResults {
    SearchResults {
        tracks: vec![Track::new("t1", "One"), Track::new("t2", "Two")],
        albums: vec![Album::new("a1", "Album")],
        artists: vec![
            Artist::new("k1", "Artist"),
            Artist::new("k2", "Artist 2"),
            Artist::new("k3", "Artist 3"),
        ],
        playlists: vec![Playlist::new("p1", "Mix")],
    }
}

#[test]
fn search_lists_keep_the_servers_order_songs_albums_artists_playlists() {
    let keys: Vec<String> = search_entries(&results(), None)
        .iter()
        .map(LibraryEntry::key)
        .collect();
    assert_eq!(
        keys,
        [
            "track:t1",
            "track:t2",
            "album:a1",
            "artist:k1",
            "artist:k2",
            "artist:k3",
            "playlist:p1"
        ]
    );
}

#[test]
fn a_search_kind_shows_only_its_own_hits() {
    let r = results();
    let count = |kind| search_entries(&r, Some(kind)).len();
    assert_eq!(count(SearchKind::Songs), 2);
    assert_eq!(count(SearchKind::Albums), 1);
    assert_eq!(count(SearchKind::Artists), 3);
    assert_eq!(count(SearchKind::Playlists), 1);
    let total: usize = [
        SearchKind::Songs,
        SearchKind::Albums,
        SearchKind::Artists,
        SearchKind::Playlists,
    ]
    .into_iter()
    .map(count)
    .sum();
    assert_eq!(total, search_entries(&r, None).len());
    assert!(search_entries(&SearchResults::default(), None).is_empty());
}
