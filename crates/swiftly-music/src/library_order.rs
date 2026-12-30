//! The order of the library (`Bibliotheksordnung.swift`): playlists, albums, artists and tracks in
//! one list, like Spotify.
//!
//! "Recently played": what was ever played, newest first (by the server's or the device's time,
//! the later counts), then the rest by name. "Recently added": newest first, without date by name.
//! "A-Z": by name, as people sort ("10" after "9"): the collator is
//! [`StandardCollator`], equal to Foundation's `localizedStandardCompare`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use swiftly_rules::natural_order::StandardCollator;

use crate::model::{Album, Artist, Playlist, Track, UnixMillis};

/// One entry of the library.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // entries are short-lived list items, boxing would only add noise
pub enum LibraryEntry {
    /// A playlist.
    Playlist(Playlist),
    /// An album.
    Album(Album),
    /// An artist.
    Artist(Artist),
    /// A track.
    Track(Track),
}

impl LibraryEntry {
    /// Unique over the kinds: `playlist:p`, `album:a`, `artist:k`, `track:t`.
    pub fn key(&self) -> String {
        match self {
            Self::Playlist(p) => format!("playlist:{}", p.id),
            Self::Album(a) => format!("album:{}", a.id),
            Self::Artist(k) => format!("artist:{}", k.id),
            Self::Track(t) => format!("track:{}", t.id),
        }
    }

    /// The name to sort by.
    pub fn name(&self) -> &str {
        match self {
            Self::Playlist(p) => &p.name,
            Self::Album(a) => &a.title,
            Self::Artist(k) => &k.name,
            Self::Track(t) => &t.title,
        }
    }

    /// When it was added, as far as the server says.
    pub fn added(&self) -> Option<UnixMillis> {
        match self {
            Self::Playlist(p) => p.changed,
            Self::Album(a) => a.added,
            Self::Artist(_) | Self::Track(_) => None,
        }
    }

    /// When last played, as far as the server says.
    pub fn played(&self) -> Option<UnixMillis> {
        match self {
            Self::Album(a) => a.last_played,
            _ => None,
        }
    }
}

/// How the library is sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LibrarySort {
    /// Recently added or played, whichever is later, across all kinds, newest first.
    Recent,
    /// Recently played first.
    RecentlyPlayed,
    /// Recently added first.
    RecentlyAdded,
    /// By name.
    Name,
    /// Albums by their artist, then by title; everything else by name behind them.
    Artist,
    /// Albums by year, newest first; everything without a year by name behind them.
    Year,
}

/// Newest first; entries without a time behind; ties by name.
fn by_time(
    a: Option<UnixMillis>,
    b: Option<UnixMillis>,
    by_name: impl FnOnce() -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) if x != y => y.cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => by_name(),
    }
}

/// Which of two entries comes first in this order.
pub(crate) fn compare(
    a: &LibraryEntry,
    b: &LibraryEntry,
    sort: LibrarySort,
    played_on_device: &HashMap<String, UnixMillis>,
    collator: &StandardCollator,
) -> Ordering {
    let by_name = || collator.compare(a.name(), b.name());
    let played = |e: &LibraryEntry| e.played().max(played_on_device.get(&e.key()).copied());
    match sort {
        LibrarySort::Name => by_name(),
        LibrarySort::Artist => {
            let artist = |e: &LibraryEntry| match e {
                LibraryEntry::Album(a) => a.artist.clone(),
                _ => None,
            };
            match (artist(a), artist(b)) {
                (Some(x), Some(y)) => collator.compare(&x, &y).then_with(by_name),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => by_name(),
            }
        }
        LibrarySort::Year => {
            let year = |e: &LibraryEntry| match e {
                LibraryEntry::Album(a) => a.year.map(UnixMillis::from),
                _ => None,
            };
            by_time(year(a), year(b), by_name)
        }
        LibrarySort::RecentlyAdded => by_time(a.added(), b.added(), by_name),
        LibrarySort::Recent => by_time(a.added().max(played(a)), b.added().max(played(b)), by_name),
        LibrarySort::RecentlyPlayed => by_time(played(a), played(b), by_name),
    }
}

/// **Orders the library.** `played_on_device` maps an entry's [`LibraryEntry::key`] to the time it
/// was last played on this device.
pub fn order_library(
    entries: &[LibraryEntry],
    sort: LibrarySort,
    played_on_device: &HashMap<String, UnixMillis>,
    collator: &StandardCollator,
) -> Vec<LibraryEntry> {
    let mut result = entries.to_vec();
    result.sort_by(|a, b| compare(a, b, sort, played_on_device, collator));
    result
}

/// **Everything mixed, out of the ordered shelves.** Only the first entries of the shelves are compared, so each shelf
/// keeps its own order, also where the server sorts names differently than this device. `stood` is what was shown
/// before a further page: it stays in front. A shelf that is `open` (playlists, albums, artists) and has nothing left
/// ends the list there, because its next page belongs right behind; its place in that order is returned with it.
pub(crate) fn mix_shelves(
    shelves: &LibraryShelves,
    open: [bool; 3],
    stood: &[LibraryEntry],
    first: impl Fn(&LibraryEntry, &LibraryEntry) -> Ordering,
) -> (Vec<LibraryEntry>, Option<usize>) {
    let lists = [&shelves.playlists, &shelves.albums, &shelves.artists];
    let known: HashMap<String, &LibraryEntry> = lists
        .iter()
        .flat_map(|l| l.iter())
        .map(|e| (e.key(), e))
        .collect();
    let stood: Vec<String> = stood.iter().map(LibraryEntry::key).collect();
    let mut mixed: Vec<LibraryEntry> = stood
        .iter()
        .filter_map(|key| known.get(key).map(|e| (*e).clone()))
        .collect();
    let stood: HashSet<String> = stood.into_iter().collect();
    let mut rest = lists.map(|l| l.iter().filter(|e| !stood.contains(&e.key())).peekable());
    loop {
        let heads = rest.each_mut().map(|l| l.peek().copied());
        if let Some(waits) = (0..3).find(|&i| open[i] && heads[i].is_none()) {
            return (mixed, Some(waits));
        }
        let mut next: Option<(usize, &LibraryEntry)> = None;
        for (i, head) in heads.into_iter().enumerate() {
            if let Some(head) = head
                && next.is_none_or(|(_, best)| first(head, best) == Ordering::Less)
            {
                next = Some((i, head));
            }
        }
        let Some((i, entry)) = next else {
            return (mixed, None);
        };
        rest[i].next();
        mixed.push(entry.clone());
    }
}

/// **A list as its server sent it**, page after page: it is not sorted again, or a further page would land between entries
/// that already stand. Only a time moves an entry: what was just played here comes first in the orders by time.
pub(crate) fn order_served(
    mut entries: Vec<LibraryEntry>,
    sort: LibrarySort,
    played_on_device: &HashMap<String, UnixMillis>,
) -> Vec<LibraryEntry> {
    let time = |e: &LibraryEntry| {
        let played = e.played().max(played_on_device.get(&e.key()).copied());
        match sort {
            LibrarySort::Recent => e.added().max(played),
            LibrarySort::RecentlyAdded => e.added(),
            _ => played,
        }
    };
    if matches!(
        sort,
        LibrarySort::Recent | LibrarySort::RecentlyAdded | LibrarySort::RecentlyPlayed
    ) {
        entries.sort_by_cached_key(|e| std::cmp::Reverse(time(e)));
    }
    entries
}

/// Puts what stood before at its old places; everything new follows behind it.
pub(crate) fn stand_first(entries: &mut [LibraryEntry], stood: &[LibraryEntry]) {
    let places: HashMap<String, usize> = stood
        .iter()
        .enumerate()
        .map(|(at, entry)| (entry.key(), at))
        .collect();
    entries.sort_by_cached_key(|e| places.get(&e.key()).copied().unwrap_or(usize::MAX));
}

/// **The ordered library split by kind**, in one pass without sorting again: each kind keeps the
/// order of the whole list. Computed once after loading; switching a capsule is then a lookup.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LibraryShelves {
    /// The playlists.
    pub playlists: Vec<LibraryEntry>,
    /// The albums.
    pub albums: Vec<LibraryEntry>,
    /// The artists.
    pub artists: Vec<LibraryEntry>,
    /// The tracks.
    pub tracks: Vec<LibraryEntry>,
}

impl LibraryShelves {
    /// Splits `entries` by kind.
    pub fn new(entries: &[LibraryEntry]) -> Self {
        let mut shelves = Self::default();
        for entry in entries {
            match entry {
                LibraryEntry::Playlist(_) => shelves.playlists.push(entry.clone()),
                LibraryEntry::Album(_) => shelves.albums.push(entry.clone()),
                LibraryEntry::Artist(_) => shelves.artists.push(entry.clone()),
                LibraryEntry::Track(_) => shelves.tracks.push(entry.clone()),
            }
        }
        shelves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: UnixMillis = 1_000_000;

    fn entries() -> Vec<LibraryEntry> {
        vec![
            LibraryEntry::Album(Album {
                last_played: Some(T0),
                ..Album::new("a", "Zebra")
            }),
            LibraryEntry::Album(Album {
                added: Some(T0 + 50_000),
                ..Album::new("b", "Album 10")
            }),
            LibraryEntry::Album(Album {
                added: Some(T0 + 10_000),
                ..Album::new("c", "Album 9")
            }),
            LibraryEntry::Playlist(Playlist {
                changed: Some(T0 + 30_000),
                ..Playlist::new("p", "Mittag")
            }),
            LibraryEntry::Artist(Artist::new("k", "Beta")),
        ]
    }

    fn names(list: &[LibraryEntry]) -> Vec<&str> {
        list.iter().map(LibraryEntry::name).collect()
    }

    fn collator() -> StandardCollator {
        StandardCollator::new("de").expect("collator")
    }

    // "A–Z sortiert wie Menschen"
    #[test]
    fn a_to_z_sorts_like_people() {
        let sorted = order_library(&entries(), LibrarySort::Name, &HashMap::new(), &collator());
        assert_eq!(
            names(&sorted),
            ["Album 9", "Album 10", "Beta", "Mittag", "Zebra"]
        );
    }

    #[test]
    fn by_artist_and_by_year_albums_first_the_rest_by_name() {
        let album = |id: &str, title: &str, artist: Option<&str>, year: Option<i32>| {
            LibraryEntry::Album(Album {
                artist: artist.map(str::to_owned),
                year,
                ..Album::new(id, title)
            })
        };
        let list = vec![
            LibraryEntry::Artist(Artist::new("k", "Anton")),
            album("a", "Zebra", Some("Alba"), Some(2001)),
            album("b", "Ohne", None, None),
            album("c", "Mitte", Some("Cora"), Some(2020)),
            album("d", "Früh", Some("Alba"), Some(2020)),
        ];
        let sorted = |sort| order_library(&list, sort, &HashMap::new(), &collator());
        assert_eq!(
            names(&sorted(LibrarySort::Artist)),
            ["Früh", "Zebra", "Mitte", "Anton", "Ohne"]
        );
        assert_eq!(
            names(&sorted(LibrarySort::Year)),
            ["Früh", "Mitte", "Zebra", "Anton", "Ohne"]
        );
    }

    // "Zuletzt hinzugefügt: neueste zuerst, ohne Datum nach Namen"
    #[test]
    fn recently_added_newest_first_without_date_by_name() {
        let sorted = order_library(
            &entries(),
            LibrarySort::RecentlyAdded,
            &HashMap::new(),
            &collator(),
        );
        assert_eq!(
            names(&sorted),
            ["Album 10", "Mittag", "Album 9", "Beta", "Zebra"]
        );
    }

    // "Zuletzt gespielt: Gespieltes zuerst, Server- oder Gerätezeit, dann nach Namen"
    #[test]
    fn recently_played_server_or_device_time_then_by_name() {
        let on_device = HashMap::from([
            ("artist:k".to_string(), T0 + 500_000),
            ("playlist:p".to_string(), T0 - 5_000),
        ]);
        let sorted = order_library(
            &entries(),
            LibrarySort::RecentlyPlayed,
            &on_device,
            &collator(),
        );
        assert_eq!(
            names(&sorted),
            ["Beta", "Zebra", "Mittag", "Album 9", "Album 10"]
        );
    }

    // "Zuletzt: Gehörtes und Neues gemischt, Neuestes oben, über alle Arten"
    #[test]
    fn recent_mixes_added_and_played_across_kinds() {
        let on_device = HashMap::from([("artist:k".to_string(), T0 + 20_000)]);
        let sorted = order_library(&entries(), LibrarySort::Recent, &on_device, &collator());
        // Album 10 added +50k, Mittag +30k, Beta played +20k, Album 9 +10k, Zebra played +0.
        assert_eq!(
            names(&sorted),
            ["Album 10", "Mittag", "Beta", "Album 9", "Zebra"]
        );
    }

    // "Zuletzt: die spätere von Hinzugefügt und Gehört zählt; ohne Zeit nach Namen"
    #[test]
    fn recent_takes_the_later_time_and_puts_undated_by_name() {
        let mixed = vec![
            LibraryEntry::Album(Album {
                added: Some(T0),
                last_played: Some(T0 + 90_000),
                ..Album::new("a", "Alt aber gehört")
            }),
            LibraryEntry::Album(Album {
                added: Some(T0 + 60_000),
                ..Album::new("b", "Neu")
            }),
            LibraryEntry::Artist(Artist::new("z", "Zora")),
            LibraryEntry::Artist(Artist::new("y", "Yuki")),
        ];
        let sorted = order_library(&mixed, LibrarySort::Recent, &HashMap::new(), &collator());
        assert_eq!(names(&sorted), ["Alt aber gehört", "Neu", "Yuki", "Zora"]);
    }

    // "Die Fächer behalten die Reihenfolge der ganzen Liste"
    #[test]
    fn the_shelves_keep_the_order_of_the_whole_list() {
        let ordered = order_library(
            &entries(),
            LibrarySort::RecentlyAdded,
            &HashMap::new(),
            &collator(),
        );
        let shelves = LibraryShelves::new(&ordered);
        assert_eq!(names(&shelves.albums), ["Album 10", "Album 9", "Zebra"]);
        assert_eq!(names(&shelves.playlists), ["Mittag"]);
        assert_eq!(names(&shelves.artists), ["Beta"]);
        assert!(shelves.tracks.is_empty());
        let only_albums: Vec<LibraryEntry> = entries()
            .into_iter()
            .filter(|e| matches!(e, LibraryEntry::Album(_)))
            .collect();
        let again = order_library(
            &only_albums,
            LibrarySort::RecentlyAdded,
            &HashMap::new(),
            &collator(),
        );
        let keys = |l: &[LibraryEntry]| l.iter().map(LibraryEntry::key).collect::<Vec<_>>();
        assert_eq!(keys(&shelves.albums), keys(&again));
    }
}
