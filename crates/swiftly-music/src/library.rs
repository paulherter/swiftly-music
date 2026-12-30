//! **The library** (`Bibliotheksseite.swift`) **and the search** (`Suchseite.swift`).
//!
//! The library is one list like Spotify's: playlists, albums and artists mixed, in the order of
//! [`LibrarySort`] ([`order_library`]), or narrowed to one [`Capsule`]. Above the list of
//! "all" and "playlists" two rows are pinned: *Lieblingssongs*, and *Geladen* when something is
//! downloaded ([`Library::pinned`]); offline they are gone and the lists show what is on the
//! device ([`Downloaded`]).
//!
//! Every list is one [`ListState`]; a capsule switch loads nothing (all lists are already there),
//! only *songs* is loaded when first asked for, because a library can hold tens of thousands.
//! Like the start page the library paints from the cache first ([`Library::restore`]) and refreshes
//! after ([`Library::refresh`]); lists page ([`Library::load_more`]): albums 100 at a time,
//! artists 200, songs 100. Singles are no albums here: they stand on their artist's page.
//!
//! The "one library" choice is the source's [`MusicSource::selected_library`]; it is part of every
//! cache key, so switching never shows the other library's lists.
//!
//! On Subsonic the whole song list is the search with an empty term, paged: the adapter does that
//! inside [`MusicSource::tracks`], so [`Capsule::Songs`] pages like any other list.
//!
//! The search is [`SearchState`]: one enum, one reducer. The host debounces typing by
//! [`SEARCH_DEBOUNCE`]; an answer for an old term is dropped; a failed search shows no old
//! results under a new term (they belonged to another question).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join3;
use swiftly_cache::{CacheError, EntityCache};
use swiftly_rules::natural_order::StandardCollator;

use crate::library_feed::{AlbumFeed, albums_page};
use crate::library_order::{
    LibraryEntry, LibraryShelves, LibrarySort, compare, mix_shelves, order_library, order_served,
    stand_first,
};
use crate::list_state::{ListEvent, ListState, Paging, is_connectivity};
use crate::listcache::{list_key, read_list, scope_of, write_list, write_page};
use crate::model::{Album, Artist, CollectionKind, CollectionRef, Playlist, Track, UnixMillis};
use crate::source::{ArtistSort, ListQuery, MusicError, MusicSource, SearchResults, TrackSort};

/// Albums per page.
pub const ALBUM_PAGE: usize = 100;
/// Artists per page.
pub const ARTIST_PAGE: usize = 200;
/// Songs per page.
pub const SONG_PAGE: usize = 100;
/// "Recent" and "Recently played" ask for this many played albums at a time.
pub const PLAYED_FIRST: usize = 100;
/// The host waits this long after the last keystroke before it searches.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);

/// The capsules under the title: one applies, or none (everything mixed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capsule {
    /// Playlists.
    Playlists,
    /// Albums.
    Albums,
    /// Artists.
    Artists,
    /// Songs.
    Songs,
}

/// The rows pinned above the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedRow {
    /// Lieblingssongs, with their number once known.
    Favourites {
        /// How many favourite songs.
        count: Option<usize>,
    },
    /// Geladen: what lies on the device.
    Downloaded {
        /// How many songs.
        songs: usize,
    },
}

/// What lies on the device (from the download directory); the host sets it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Downloaded {
    /// Downloaded albums.
    pub albums: Vec<Album>,
    /// Downloaded playlists.
    pub playlists: Vec<Playlist>,
    /// Number of downloaded songs.
    pub songs: usize,
    /// The artists of the downloaded songs (what "Künstler" shows without network).
    pub artists: Vec<Artist>,
    /// The downloaded songs themselves (what "Songs" shows without network), in file order.
    pub tracks: Vec<Track>,
    /// The entries that are on the device whole, by [`LibraryEntry::key`]: albums and playlists
    /// with every song loaded, and every downloaded song (`track:<id>`).
    pub complete: HashSet<String>,
}

impl Downloaded {
    /// Adds what only the files tell: the songs, their artists, and which collections are whole.
    #[must_use]
    pub fn with_files(mut self, directory: &crate::offline::Directory) -> Self {
        self.tracks = directory.files().map(|f| f.track.clone()).collect();
        let mut artists: Vec<Artist> = Vec::new();
        let mut albums_of: HashMap<String, HashSet<String>> = HashMap::new();
        for track in &self.tracks {
            let names = track.artist_names();
            let (Some(id), Some(name)) = (track.artist_id.as_ref(), names.first()) else {
                continue;
            };
            let seen = albums_of.entry(id.clone()).or_default();
            if let Some(album) = &track.album_id {
                seen.insert(album.clone());
            }
            if !artists.iter().any(|a| &a.id == id) {
                artists.push(Artist::new(id.clone(), name.clone()));
            }
        }
        for artist in &mut artists {
            let count = albums_of.get(&artist.id).map_or(0, HashSet::len);
            artist.album_count = u32::try_from(count).ok();
        }
        self.artists = artists;
        self.complete = directory
            .files()
            .map(|f| format!("track:{}", f.track.id))
            .collect();
        for kind in [CollectionKind::Album, CollectionKind::Playlist] {
            for c in directory.collections_of(kind) {
                let key = c.reference.key();
                if directory.progress(&key) == crate::offline::Progress::Whole {
                    self.complete.insert(key);
                }
            }
        }
        self
    }
}

/// Whether the lists come from the server or only from the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Server lists, cache first.
    Online,
    /// No network: only what is downloaded, no artists, no songs.
    DeviceOnly,
}

/// The server's own totals per capsule.
#[derive(Clone, Copy, Default)]
struct Totals {
    albums: Option<usize>,
    artists: Option<usize>,
    songs: Option<usize>,
}

/// The library's state.
#[derive(Clone)]
pub struct Library {
    collator: Arc<StandardCollator>,
    sort: LibrarySort,
    /// The order the user chose for the songs ([`Self::song_order`] says whether the server has it).
    song_sort: TrackSort,
    mode: Mode,
    library: Option<String>,
    /// When something was played on this device, by entry key.
    device_times: HashMap<String, UnixMillis>,
    /// Ranks of albums the server gave no time for (behind every real time).
    ranks: HashMap<String, UnixMillis>,
    downloaded: Downloaded,
    playlists: ListState<Playlist>,
    albums: ListState<Album>,
    artists: ListState<Artist>,
    songs: ListState<Track>,
    favourites: Option<usize>,
    /// How many the server says there are in all (albums, artists, songs); `None` = it did not say.
    totals: Totals,
    /// Everything mixed, in order, as far as it is shown: it ends where a further page still belongs.
    ordered: Vec<LibraryEntry>,
    /// The list that has to page on before the mixed one can.
    pages_next: Capsule,
    /// The lists of the capsules, in order.
    shelves: LibraryShelves,
    /// The pages of albums still to come, for the orders that are put together from two lists.
    feed: Option<AlbumFeed>,
    /// The list came from a server: its order holds. Only what lies on the device is sorted here.
    albums_served: bool,
    artists_served: bool,
    refused: Option<MusicError>,
    unreached: Option<MusicError>,
    /// The songs list shows the files on the device because the server did not answer.
    songs_from_device: bool,
}

/// The cache key of the songs in this order; by name the one of the versions before.
fn songs_key(order: TrackSort) -> &'static str {
    match order {
        TrackSort::New => "library.songs.added",
        TrackSort::RecentlyPlayed => "library.songs.played",
        _ => "library.songs",
    }
}

fn sort_name(sort: LibrarySort) -> &'static str {
    match sort {
        LibrarySort::Recent => "recent",
        LibrarySort::RecentlyPlayed => "played",
        LibrarySort::RecentlyAdded => "added",
        LibrarySort::Name => "name",
        LibrarySort::Artist => "artist",
        LibrarySort::Year => "year",
    }
}

fn device_state<T: Clone>(items: &[T]) -> ListState<T> {
    if items.is_empty() {
        ListState::Empty
    } else {
        ListState::Loaded {
            items: items.to_vec(),
            origin: crate::list_state::Origin::Cache,
            paging: Paging::Complete,
        }
    }
}

fn with_entries<T>(state: &ListState<T>, entries: Vec<LibraryEntry>) -> ListState<LibraryEntry> {
    match state {
        ListState::Loaded { origin, paging, .. } => ListState::Loaded {
            items: entries,
            origin: *origin,
            paging: *paging,
        },
        ListState::Loading => ListState::Loading,
        ListState::Empty => ListState::Empty,
        ListState::Failed(f) => ListState::Failed(f.clone()),
        ListState::Offline => ListState::Offline,
    }
}

/// A refresh asks for the first page again. What the user already scrolled past stays behind it, so the list does not
/// jump back to its first hundred: as long as the server still counts the same number (or, when it does not count,
/// still begins with the same entries). Otherwise the list starts over and pages again.
fn keep_loaded<T: Clone>(
    shown: &ListState<T>,
    totals: (Option<usize>, Option<usize>),
    mut items: Vec<T>,
    next: Option<usize>,
    id: fn(&T) -> &str,
) -> (Vec<T>, Option<usize>) {
    let ListState::Loaded {
        items: old,
        origin: crate::list_state::Origin::Server,
        paging,
    } = shown
    else {
        return (items, next);
    };
    let same = match totals {
        (Some(before), Some(now)) => before == now,
        _ => old.iter().zip(&items).all(|(a, b)| id(a) == id(b)),
    };
    if next.is_none() || old.len() <= items.len() || !same {
        return (items, next);
    }
    let have: HashSet<&str> = items.iter().map(id).collect();
    let rest: Vec<T> = old
        .iter()
        .filter(|t| !have.contains(id(t)))
        .cloned()
        .collect();
    items.extend(rest);
    let cursor = match *paging {
        Paging::Complete => None,
        Paging::More(at) | Paging::Loading(at) | Paging::Failed(at) => Some(at),
    };
    (items, cursor)
}

impl Library {
    /// An empty library; `collator` sorts names "like people" (see [`StandardCollator`]).
    pub fn new(collator: Arc<StandardCollator>) -> Self {
        Self {
            collator,
            sort: LibrarySort::RecentlyPlayed,
            song_sort: TrackSort::Name,
            mode: Mode::Online,
            library: None,
            device_times: HashMap::new(),
            ranks: HashMap::new(),
            downloaded: Downloaded::default(),
            playlists: ListState::Loading,
            albums: ListState::Loading,
            artists: ListState::Loading,
            songs: ListState::Loading,
            favourites: None,
            totals: Totals::default(),
            ordered: Vec::new(),
            pages_next: Capsule::Albums,
            shelves: LibraryShelves::default(),
            feed: None,
            albums_served: false,
            artists_served: false,
            refused: None,
            unreached: None,
            songs_from_device: false,
        }
    }

    /// Why the last refresh brought nothing, as long as what is shown is only remembered. Ends with
    /// the next answer of the server or [`Self::reachable_again`]; a refused sign-in is not one
    /// ([`Self::refused`]), and while the first refresh is on its way there is none yet.
    pub fn unreached(&self) -> Option<&MusicError> {
        self.unreached.as_ref()
    }

    /// The network is back: the old failure says nothing any more.
    pub fn reachable_again(&mut self) {
        self.unreached = None;
    }

    /// The answer with which the server refused the sign-in on the last refresh, when it did. The
    /// remembered lists stay on screen then, so the page alone does not show it.
    pub fn refused(&self) -> Option<&MusicError> {
        self.refused.as_ref()
    }

    /// Sets the heart of a song in every list that holds it (the songs list and the mixed list);
    /// returns whether anything changed.
    pub fn set_track_heart(&mut self, id: &str, on: bool) -> bool {
        let mut changed = false;
        if let ListState::Loaded { items, .. } = &mut self.songs {
            for t in items.iter_mut().filter(|t| t.id == id && t.favourite != on) {
                t.favourite = on;
                changed = true;
            }
        }
        for entry in &mut self.ordered {
            if let LibraryEntry::Track(t) = entry
                && t.id == id
                && t.favourite != on
            {
                t.favourite = on;
                changed = true;
            }
        }
        changed
    }

    /// The order in use.
    pub fn sort(&self) -> LibrarySort {
        self.sort
    }

    /// The orders the songs can be shown in: what the server can sort by, by name only for the songs
    /// on the device.
    pub fn song_orders(&self, source: &dyn MusicSource) -> Vec<TrackSort> {
        if self.mode == Mode::DeviceOnly || self.songs_from_device {
            return vec![TrackSort::Name];
        }
        let can = source.capabilities().track_sorts;
        [TrackSort::RecentlyPlayed, TrackSort::New, TrackSort::Name]
            .into_iter()
            .filter(|s| *s == TrackSort::Name || can.contains(s))
            .collect()
    }

    /// The order the songs are in.
    pub fn song_order(&self, source: &dyn MusicSource) -> TrackSort {
        if self.song_orders(source).contains(&self.song_sort) {
            self.song_sort
        } else {
            TrackSort::Name
        }
    }

    /// Changes the order of the songs. The server sorts, so they go back to placeholders: call
    /// [`refresh_songs`](Self::refresh_songs) after.
    pub fn set_song_sort(&mut self, sort: TrackSort) {
        if sort != self.song_sort {
            self.song_sort = sort;
            self.songs = ListState::Loading;
            self.songs_from_device = false;
            self.totals.songs = None;
        }
    }

    /// Server or device.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Changes the order. Albums are sorted by the server, so they go back to placeholders: call
    /// [`restore`](Self::restore) and [`refresh`](Self::refresh) after.
    pub fn set_sort(&mut self, sort: LibrarySort) {
        if sort != self.sort {
            self.sort = sort;
            self.albums = ListState::Loading;
            self.feed = None;
            self.reorder();
        }
    }

    /// What was played on this device, from the "recently heard" list: entries played here sort
    /// as recently played.
    pub fn set_played_on_device(&mut self, recent: &[CollectionRef]) {
        self.device_times.clear();
        for r in recent {
            let (Some(time), prefix) = (
                r.time,
                match r.kind {
                    CollectionKind::Album => "album",
                    CollectionKind::Artist => "artist",
                    CollectionKind::Playlist | CollectionKind::Audiobook => "playlist",
                },
            ) else {
                continue;
            };
            self.device_times.insert(format!("{prefix}:{}", r.id), time);
        }
        self.reorder();
    }

    /// What lies on the device.
    pub fn set_downloaded(&mut self, downloaded: Downloaded) {
        self.downloaded = downloaded;
        if self.mode == Mode::DeviceOnly {
            self.show_device();
        }
    }

    fn reorder(&mut self) {
        self.arrange(&[], &LibraryShelves::default());
    }

    /// The order after a further page: what already stands keeps its place, whatever changed on the server meanwhile.
    fn reorder_behind(&mut self) {
        let mixed = std::mem::take(&mut self.ordered);
        let shelves = std::mem::take(&mut self.shelves);
        self.arrange(&mixed, &shelves);
    }

    fn arrange(&mut self, stood: &[LibraryEntry], shelves: &LibraryShelves) {
        let mut played = self.ranks.clone();
        played.extend(self.device_times.iter().map(|(k, v)| (k.clone(), *v)));
        let order = |entries: Vec<LibraryEntry>, served: bool, stood: &[LibraryEntry]| {
            let mut entries = if served {
                order_served(entries, self.sort, &played)
            } else {
                order_library(&entries, self.sort, &played, &self.collator)
            };
            stand_first(&mut entries, stood);
            entries
        };
        let playlists = self.playlists.items().iter().cloned();
        let albums = self.albums.items().iter().cloned();
        let artists = self.artists.items().iter().cloned();
        let shelves = LibraryShelves {
            playlists: order(playlists.map(LibraryEntry::Playlist).collect(), false, &[]),
            albums: order(
                albums.map(LibraryEntry::Album).collect(),
                self.albums_served,
                &shelves.albums,
            ),
            artists: order(
                artists.map(LibraryEntry::Artist).collect(),
                self.artists_served,
                &shelves.artists,
            ),
            tracks: Vec::new(),
        };
        let open = [
            false,
            self.albums.paging().is_open(),
            self.artists.paging().is_open(),
        ];
        let (mixed, waits) = mix_shelves(&shelves, open, stood, |a, b| {
            compare(a, b, self.sort, &played, &self.collator)
        });
        self.pages_next = match waits {
            Some(2) => Capsule::Artists,
            _ => Capsule::Albums,
        };
        (self.ordered, self.shelves) = (mixed, shelves);
    }

    fn show_device(&mut self) {
        self.playlists = device_state(&self.downloaded.playlists);
        self.albums = device_state(&self.downloaded.albums);
        (self.albums_served, self.artists_served) = (false, false);
        // Artists and songs come from the files; with no file there is nothing to derive them from.
        self.artists = self.device_artists();
        self.songs = self.device_songs();
        self.reorder();
    }

    /// The server could not be reached and nothing of a list is remembered: what lies on the device
    /// is shown instead of nothing. [`unreached`](Self::unreached) says why the list is that short.
    fn fill_from_device(&mut self) {
        if matches!(self.playlists, ListState::Offline) && !self.downloaded.playlists.is_empty() {
            self.playlists = device_state(&self.downloaded.playlists);
        }
        if matches!(self.albums, ListState::Offline) && !self.downloaded.albums.is_empty() {
            self.albums = device_state(&self.downloaded.albums);
            self.albums_served = false;
        }
        if matches!(self.artists, ListState::Offline) {
            self.artists = self.device_artists();
            self.artists_served = false;
        }
    }

    fn device_artists(&self) -> ListState<Artist> {
        if self.downloaded.artists.is_empty() {
            return ListState::Offline;
        }
        let mut artists = self.downloaded.artists.clone();
        artists.sort_by(|a, b| self.collator.compare(&a.name, &b.name));
        device_state(&artists)
    }

    fn device_songs(&self) -> ListState<Track> {
        if self.downloaded.tracks.is_empty() {
            return ListState::Offline;
        }
        let mut tracks = self.downloaded.tracks.clone();
        tracks.sort_by(|a, b| self.collator.compare(&a.title, &b.title));
        device_state(&tracks)
    }

    /// Whether the entry with this [`LibraryEntry::key`] is on this device whole (the small mark
    /// beside it).
    pub fn is_downloaded(&self, key: &str) -> bool {
        self.downloaded.complete.contains(key)
    }

    fn reset(&mut self) {
        self.playlists = ListState::Loading;
        self.albums = ListState::Loading;
        self.artists = ListState::Loading;
        self.songs = ListState::Loading;
        self.songs_from_device = false;
        self.favourites = None;
        self.totals = Totals::default();
        self.feed = None;
        self.reorder();
    }

    // ------------------------------------------------------------------ views

    /// The list under a capsule (`None`: everything mixed), in order, as one state.
    pub fn shelf(&self, capsule: Option<Capsule>) -> ListState<LibraryEntry> {
        let shelves = &self.shelves;
        match capsule {
            Some(Capsule::Playlists) => with_entries(&self.playlists, shelves.playlists.clone()),
            Some(Capsule::Albums) => with_entries(&self.albums, shelves.albums.clone()),
            Some(Capsule::Artists) => with_entries(&self.artists, shelves.artists.clone()),
            Some(Capsule::Songs) => with_entries(
                &self.songs,
                self.songs
                    .items()
                    .iter()
                    .cloned()
                    .map(LibraryEntry::Track)
                    .collect(),
            ),
            None => self.mixed(),
        }
    }

    fn mixed(&self) -> ListState<LibraryEntry> {
        let parts = [
            shape(&self.playlists),
            shape(&self.albums),
            shape(&self.artists),
        ];
        if parts.iter().any(ListState::is_loaded) {
            let origin = if [
                self.playlists.origin(),
                self.albums.origin(),
                self.artists.origin(),
            ]
            .contains(&Some(crate::list_state::Origin::Server))
            {
                crate::list_state::Origin::Server
            } else {
                crate::list_state::Origin::Cache
            };
            return ListState::Loaded {
                items: self.ordered.clone(),
                origin,
                paging: self.paging(None),
            };
        }
        if parts.iter().any(ListState::is_loading) {
            return ListState::Loading;
        }
        if let Some(failed) = parts.iter().find(|p| matches!(p, ListState::Failed(_))) {
            return with_entries(failed, Vec::new());
        }
        if parts.iter().any(|p| matches!(p, ListState::Offline)) {
            return ListState::Offline;
        }
        ListState::Empty
    }

    /// How many favourites the pinned row names; `None` until known.
    pub fn favourites(&self) -> Option<usize> {
        self.favourites
    }

    /// The number of favourites arrived. Servers tell it only by listing them all, which can take
    /// long, so the lists never wait for it.
    pub fn set_favourites(&mut self, count: Option<usize>) {
        self.favourites = count;
    }

    /// The rows pinned above the list under this capsule.
    pub fn pinned(&self, capsule: Option<Capsule>) -> Vec<PinnedRow> {
        if self.mode == Mode::DeviceOnly || !matches!(capsule, None | Some(Capsule::Playlists)) {
            return Vec::new();
        }
        let mut rows = vec![PinnedRow::Favourites {
            count: self.favourites,
        }];
        if self.downloaded.songs > 0 {
            rows.push(PinnedRow::Downloaded {
                songs: self.downloaded.songs,
            });
        }
        rows
    }

    /// How many items the capsule holds, for the number beside the chips. Only once the server
    /// answered: `None` while loading, from the cache alone, on error, offline, and when the list is
    /// not complete and the server gave no total. A complete list counts what it shows.
    pub fn count(&self, capsule: Option<Capsule>) -> Option<u32> {
        fn of<T>(state: &ListState<T>, total: Option<usize>) -> Option<usize> {
            match state {
                ListState::Empty => Some(0),
                ListState::Loaded {
                    items,
                    origin: crate::list_state::Origin::Server,
                    paging,
                } => match paging {
                    Paging::Complete => Some(items.len()),
                    _ => total.filter(|t| *t >= items.len()),
                },
                _ => None,
            }
        }
        if self.mode == Mode::DeviceOnly {
            return None;
        }
        let n = match capsule? {
            Capsule::Playlists => of(&self.playlists, None),
            Capsule::Albums => of(&self.albums, self.totals.albums),
            Capsule::Artists => of(&self.artists, self.totals.artists),
            Capsule::Songs => of(&self.songs, self.totals.songs),
        };
        n.and_then(|n| u32::try_from(n).ok())
    }

    /// Whether the next page under this capsule may be asked for now (not after a failed page:
    /// that one waits for [`retry_paging`](Self::retry_paging)).
    pub fn has_more(&self, capsule: Option<Capsule>) -> bool {
        self.paging(capsule).next().is_some()
    }

    /// The end of the list under this capsule. Mixed pages the albums first, then the artists: while
    /// the albums are not complete, their end is the list's end.
    pub fn paging(&self, capsule: Option<Capsule>) -> Paging {
        match capsule {
            None => match self.pages_next {
                Capsule::Artists => self.artists.paging(),
                _ => self.albums.paging(),
            },
            Some(Capsule::Playlists) => Paging::Complete,
            Some(Capsule::Albums) => self.albums.paging(),
            Some(Capsule::Artists) => self.artists.paging(),
            Some(Capsule::Songs) => self.songs.paging(),
        }
    }

    /// "Erneut versuchen" at the list end: the page that failed under this capsule may be asked for
    /// again; [`load_more`](Self::load_more) then asks for the same page.
    pub fn retry_paging(&mut self, capsule: Option<Capsule>) {
        match capsule {
            None => {
                self.albums.apply(ListEvent::PagingRetry);
                self.artists.apply(ListEvent::PagingRetry);
            }
            Some(Capsule::Playlists) => {}
            Some(Capsule::Albums) => self.albums.apply(ListEvent::PagingRetry),
            Some(Capsule::Artists) => self.artists.apply(ListEvent::PagingRetry),
            Some(Capsule::Songs) => self.songs.apply(ListEvent::PagingRetry),
        }
    }

    // ------------------------------------------------------------------ cache first

    /// Paints what the cache has for this account and library (and the current order).
    pub fn restore(&mut self, cache: &EntityCache, source: &dyn MusicSource) {
        let library = source.selected_library();
        if library != self.library {
            self.library = library.clone();
            self.unreached = None;
            self.reset();
        }
        if self.mode == Mode::DeviceOnly {
            return;
        }
        let scope = scope_of(&source.account());
        let key = |base: &str| list_key(base, library.as_deref());
        if let Some(hit) = read_list::<Playlist>(cache, &scope, &key("library.playlists")) {
            self.playlists.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        let albums_key = key(&format!("library.albums.{}", sort_name(self.sort)));
        if let Some(hit) = read_list::<Album>(cache, &scope, &albums_key) {
            self.albums_served = true;
            self.albums.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        // The order of a server that tells no times, or the page would change it with the answer.
        let ranks_key = key(&format!("library.ranks.{}", sort_name(self.sort)));
        if let Some(ranked) = cache.get_list(&scope, &ranks_key) {
            let count = ranked.ids.len();
            for (i, id) in ranked.ids.into_iter().enumerate() {
                self.ranks.entry(id).or_insert((count - i) as UnixMillis);
            }
        }
        if let Some(hit) = read_list::<Artist>(cache, &scope, &key("library.artists")) {
            self.artists_served = true;
            self.artists.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        self.reorder();
    }

    // ------------------------------------------------------------------ refresh and paging

    /// Asks the server for playlists, the first albums and the first artists, and stores the
    /// answers. Without network the library shows the device's own. The number of favourites is not
    /// asked for here ([`set_favourites`](Self::set_favourites)).
    pub async fn refresh(&mut self, source: &dyn MusicSource, cache: &EntityCache, online: bool) {
        self.refused = None;
        if !online {
            self.mode = Mode::DeviceOnly;
            // Only what is on the device is shown, and the page says that.
            self.unreached = None;
            self.show_device();
            return;
        }
        if self.mode == Mode::DeviceOnly {
            self.mode = Mode::Online;
            self.reset();
        }
        if source.selected_library() != self.library {
            self.restore(cache, source);
        }
        let library = self.library.clone();
        let scope = scope_of(&source.account());
        let ticket = cache.ticket(&scope);
        let key = |base: &str| list_key(base, library.as_deref());
        let (sort, nothing) = (self.sort, HashSet::new());
        let (playlists, albums, artists) = join3(
            source.playlists(),
            albums_page(source, sort, 0, None, &nothing),
            source.artists(ListQuery {
                count: ARTIST_PAGE,
                ..ListQuery::new(ArtistSort::Name)
            }),
        )
        .await;
        // Another library was chosen while the calls were in flight: the answers belong to neither.
        if source.selected_library() != library {
            return;
        }
        self.refused = crate::source::refused_login([
            playlists.as_ref().err(),
            albums.as_ref().err(),
            artists.as_ref().err(),
        ]);
        self.unreached = match (&playlists, &albums, &artists) {
            (Err(_), Err(error), Err(_)) if self.refused.is_none() => Some(error.clone()),
            _ => None,
        };
        let gone = |r: Result<(), CacheError>| r == Err(CacheError::StaleTicket);

        match playlists {
            Ok(list) => {
                if gone(write_list(
                    cache,
                    &ticket,
                    &key("library.playlists"),
                    &list,
                    None,
                )) {
                    return;
                }
                self.playlists.apply(ListEvent::Fetched {
                    items: list,
                    next: None,
                });
            }
            Err(e) => self.playlists.apply(ListEvent::FetchFailed(e)),
        }
        match albums {
            Ok(page) => {
                let albums_key = key(&format!("library.albums.{}", sort_name(sort)));
                let first = page.albums.len();
                let (items, next) = keep_loaded(
                    &self.albums,
                    (self.totals.albums, page.total),
                    page.albums,
                    page.next,
                    |a| &a.id,
                );
                if gone(write_list(cache, &ticket, &albums_key, &items, None)) {
                    return;
                }
                self.totals.albums = page.total;
                // Highest rank first, as the server gave them: the place alone says it again later.
                let ranked: Vec<String> = page.ranks.iter().map(|(id, _)| id.clone()).collect();
                let ranks_key = key(&format!("library.ranks.{}", sort_name(sort)));
                if gone(cache.put_list(&ticket, &ranks_key, &ranked, None).map(drop)) {
                    return;
                }
                self.ranks.extend(page.ranks);
                // What was scrolled past stays, and with it the place where its next page starts.
                if items.len() == first || self.feed.is_none() {
                    self.feed = page.feed;
                }
                self.albums_served = true;
                self.albums.apply(ListEvent::Fetched { items, next });
            }
            Err(e) => self.albums.apply(ListEvent::FetchFailed(e)),
        }
        match artists {
            Ok(page) => {
                let (items, next) = keep_loaded(
                    &self.artists,
                    (self.totals.artists, page.total),
                    page.items,
                    page.next_offset,
                    |a| &a.id,
                );
                if gone(write_list(
                    cache,
                    &ticket,
                    &key("library.artists"),
                    &items,
                    None,
                )) {
                    return;
                }
                self.totals.artists = page.total;
                self.artists_served = true;
                self.artists.apply(ListEvent::Fetched { items, next });
            }
            Err(e) => self.artists.apply(ListEvent::FetchFailed(e)),
        }
        if self.unreached.is_some() {
            self.fill_from_device();
        } else if std::mem::take(&mut self.songs_from_device) {
            // The server is back: the songs are asked for again, not left at what the device has.
            self.songs = ListState::Loading;
        }
        self.reorder();
    }

    /// The order to ask the server in, whatever the list shows until it answers.
    fn server_song_order(&self, source: &dyn MusicSource) -> TrackSort {
        if source.capabilities().track_sorts.contains(&self.song_sort) {
            self.song_sort
        } else {
            TrackSort::Name
        }
    }

    /// Loads the first songs (the capsule *Songs* is the only list that waits until asked for).
    pub async fn refresh_songs(
        &mut self,
        source: &dyn MusicSource,
        cache: &EntityCache,
        online: bool,
    ) {
        if !online {
            // The songs on the device; with none the list says "no network" as before.
            self.songs = match self.device_songs() {
                ListState::Offline => {
                    self.songs.apply(ListEvent::WentOffline);
                    return;
                }
                device => device,
            };
            return;
        }
        if source.selected_library() != self.library {
            self.restore(cache, source);
        }
        let library = self.library.clone();
        let scope = scope_of(&source.account());
        let ticket = cache.ticket(&scope);
        let order = self.server_song_order(source);
        let key = list_key(songs_key(order), library.as_deref());
        if let Some(hit) = read_list::<Track>(cache, &scope, &key) {
            self.songs.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        match source
            .tracks(ListQuery {
                count: SONG_PAGE,
                ..ListQuery::new(order)
            })
            .await
        {
            _ if source.selected_library() != library => {}
            Ok(page) => {
                let (items, next) = keep_loaded(
                    &self.songs,
                    (self.totals.songs, page.total),
                    page.items,
                    page.next_offset,
                    |t| &t.id,
                );
                if write_list(cache, &ticket, &key, &items, page.total)
                    == Err(CacheError::StaleTicket)
                {
                    return;
                }
                self.totals.songs = page.total;
                self.songs.apply(ListEvent::Fetched { items, next });
                self.songs_from_device = false;
                self.unreached = None;
            }
            Err(e) => {
                if crate::source::refused_login([Some(&e)]).is_none() {
                    self.unreached = Some(e.clone());
                }
                self.songs.apply(ListEvent::FetchFailed(e));
                if matches!(self.songs, ListState::Offline) {
                    self.songs = self.device_songs();
                    self.songs_from_device = self.songs.is_loaded();
                }
            }
        }
    }

    /// The next page of what is not yet complete under the capsule: under *Artists* the artists,
    /// not all albums first. A failed page keeps its cursor and waits for
    /// [`retry_paging`](Self::retry_paging); mixed does not skip to the artists past it.
    pub async fn load_more(
        &mut self,
        capsule: Option<Capsule>,
        source: &dyn MusicSource,
        cache: &EntityCache,
    ) {
        let library = self.library.clone();
        let scope = scope_of(&source.account());
        let ticket = cache.ticket(&scope);
        let key = |base: &str| list_key(base, library.as_deref());
        // Another library was chosen while the page was in flight: it belongs to neither list.
        let moved = || source.selected_library() != library;
        if moved() {
            return;
        }
        if capsule == Some(Capsule::Songs) {
            let Some(start) = self.songs.next() else {
                return;
            };
            let order = self.server_song_order(source);
            match source
                .tracks(ListQuery {
                    offset: start,
                    count: SONG_PAGE,
                    ..ListQuery::new(order)
                })
                .await
            {
                _ if moved() => {}
                Ok(page) => {
                    // The catalogue may shift between two pages: a song seen twice is shown once.
                    let have: HashSet<&str> =
                        self.songs.items().iter().map(|t| t.id.as_str()).collect();
                    let fresh: Vec<Track> = page
                        .items
                        .into_iter()
                        .filter(|t| !have.contains(t.id.as_str()))
                        .collect();
                    let before = self.songs.items().len();
                    let _ = write_page(
                        cache,
                        &ticket,
                        &key(songs_key(order)),
                        before,
                        &fresh,
                        page.total,
                    );
                    self.songs.apply(ListEvent::Appended {
                        items: fresh,
                        next: page.next_offset,
                    });
                }
                Err(_) => self.songs.apply(ListEvent::PagingFailed),
            }
            return;
        }
        // Everything mixed: the list that holds the others back. A failed page waits for "Erneut versuchen".
        let which = capsule.unwrap_or(self.pages_next);
        if which == Capsule::Albums
            && let Some(start) = self.albums.next()
        {
            let have = self.albums.items().iter().map(|a| a.id.clone()).collect();
            match albums_page(source, self.sort, start, self.feed.clone(), &have).await {
                _ if moved() => return,
                Ok(page) => {
                    let fresh = page.albums;
                    let before = self.albums.items().len();
                    let albums_key = key(&format!("library.albums.{}", sort_name(self.sort)));
                    let _ = write_page(cache, &ticket, &albums_key, before, &fresh, None);
                    self.ranks.extend(page.ranks);
                    self.feed = page.feed;
                    self.albums.apply(ListEvent::Appended {
                        items: fresh,
                        next: page.next,
                    });
                }
                Err(_) => self.albums.apply(ListEvent::PagingFailed),
            }
        } else if which == Capsule::Artists
            && let Some(start) = self.artists.next()
        {
            match source
                .artists(ListQuery {
                    offset: start,
                    count: ARTIST_PAGE,
                    ..ListQuery::new(ArtistSort::Name)
                })
                .await
            {
                _ if moved() => return,
                Ok(page) => {
                    let have: HashSet<&str> =
                        self.artists.items().iter().map(|a| a.id.as_str()).collect();
                    let fresh: Vec<Artist> = page
                        .items
                        .into_iter()
                        .filter(|a| !have.contains(a.id.as_str()))
                        .collect();
                    let before = self.artists.items().len();
                    let _ = write_page(
                        cache,
                        &ticket,
                        &key("library.artists"),
                        before,
                        &fresh,
                        None,
                    );
                    self.artists.apply(ListEvent::Appended {
                        items: fresh,
                        next: page.next_offset,
                    });
                }
                Err(_) => self.artists.apply(ListEvent::PagingFailed),
            }
        }
        self.reorder_behind();
    }
}

/// A state without its items: lists of different item types are combined by their state only.
fn shape<T>(state: &ListState<T>) -> ListState<()> {
    match state {
        ListState::Loaded { origin, paging, .. } => ListState::Loaded {
            items: Vec::new(),
            origin: *origin,
            paging: *paging,
        },
        ListState::Loading => ListState::Loading,
        ListState::Empty => ListState::Empty,
        ListState::Failed(f) => ListState::Failed(f.clone()),
        ListState::Offline => ListState::Offline,
    }
}

// ====================================================================== search

/// What the search page shows.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchState {
    /// Nothing typed: the page shows its idle view.
    Idle,
    /// A search runs; the old results stay until the new ones are there.
    Searching {
        /// The term being searched.
        term: String,
        /// The results of the previous term, still shown.
        previous: Option<Box<SearchResults>>,
    },
    /// Hits.
    Results {
        /// The term they belong to (the hit is marked in the titles).
        term: String,
        /// The hits.
        results: Box<SearchResults>,
    },
    /// The server found nothing.
    NoResults {
        /// The term.
        term: String,
    },
    /// The search failed. There are no old results under a new term.
    Failed {
        /// The term.
        term: String,
        /// Why.
        error: MusicError,
    },
    /// No network.
    Offline {
        /// The term.
        term: String,
    },
}

/// What happens to the search.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchEvent {
    /// The text field changed (the host has debounced by [`SEARCH_DEBOUNCE`]).
    Typed(String),
    /// The answer to a term.
    Answered {
        /// The term it answers.
        term: String,
        /// The hits.
        results: SearchResults,
    },
    /// The search failed.
    Failed {
        /// The term.
        term: String,
        /// Why.
        error: MusicError,
    },
    /// The device has no network.
    WentOffline,
    /// "Erneut versuchen".
    Retry,
}

/// The four kinds of hits (the capsules of the search page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchKind {
    /// Songs.
    Songs,
    /// Albums.
    Albums,
    /// Artists.
    Artists,
    /// Playlists.
    Playlists,
}

impl SearchState {
    /// The term in play, trimmed; empty when idle.
    pub fn term(&self) -> &str {
        match self {
            Self::Idle => "",
            Self::Searching { term, .. }
            | Self::Results { term, .. }
            | Self::NoResults { term }
            | Self::Failed { term, .. }
            | Self::Offline { term } => term,
        }
    }

    /// The hits to show: the new ones, or the previous ones while a search runs.
    pub fn results(&self) -> Option<&SearchResults> {
        match self {
            Self::Results { results, .. } => Some(results),
            Self::Searching { previous, .. } => previous.as_deref(),
            _ => None,
        }
    }

    /// Sets the heart of a song hit (also in the results still shown while a search runs); returns
    /// whether a hit changed.
    pub fn set_track_heart(&mut self, id: &str, on: bool) -> bool {
        let results = match self {
            Self::Results { results, .. } => Some(&mut **results),
            Self::Searching {
                previous: Some(previous),
                ..
            } => Some(&mut **previous),
            _ => None,
        };
        let mut changed = false;
        for t in results
            .into_iter()
            .flat_map(|r| r.tracks.iter_mut())
            .filter(|t| t.id == id && t.favourite != on)
        {
            t.favourite = on;
            changed = true;
        }
        changed
    }

    /// The one place where every transition happens.
    #[must_use]
    pub fn reduce(self, event: SearchEvent) -> Self {
        match (self, event) {
            (state, SearchEvent::Typed(text)) => {
                let term = text.trim().to_owned();
                if term.is_empty() {
                    return Self::Idle;
                }
                if state.term() == term
                    && !matches!(state, Self::Failed { .. } | Self::Offline { .. })
                {
                    return state;
                }
                let previous = match state {
                    Self::Results { results, .. } => Some(results),
                    Self::Searching { previous, .. } => previous,
                    _ => None,
                };
                Self::Searching { term, previous }
            }
            (
                Self::Searching { term, .. },
                SearchEvent::Answered {
                    term: for_term,
                    results,
                },
            ) if term == for_term => {
                if results.is_empty() {
                    Self::NoResults { term }
                } else {
                    Self::Results {
                        term,
                        results: Box::new(results),
                    }
                }
            }
            (
                Self::Searching { term, .. },
                SearchEvent::Failed {
                    term: for_term,
                    error,
                },
            ) if term == for_term => {
                if is_connectivity(&error) {
                    Self::Offline { term }
                } else {
                    Self::Failed { term, error }
                }
            }
            (Self::Searching { term, .. }, SearchEvent::WentOffline) => Self::Offline { term },
            (Self::Failed { term, .. } | Self::Offline { term }, SearchEvent::Retry) => {
                Self::Searching {
                    term,
                    previous: None,
                }
            }
            // An answer for an old term, a retry of nothing ...: dropped.
            (state, _) => state,
        }
    }
}

/// The hits of one kind (`None`: all four, in the order songs, albums, artists, playlists) as
/// library entries, in the server's order.
pub fn search_entries(results: &SearchResults, kind: Option<SearchKind>) -> Vec<LibraryEntry> {
    let mut entries = Vec::new();
    if matches!(kind, None | Some(SearchKind::Songs)) {
        entries.extend(results.tracks.iter().cloned().map(LibraryEntry::Track));
    }
    if matches!(kind, None | Some(SearchKind::Albums)) {
        entries.extend(results.albums.iter().cloned().map(LibraryEntry::Album));
    }
    if matches!(kind, None | Some(SearchKind::Artists)) {
        entries.extend(results.artists.iter().cloned().map(LibraryEntry::Artist));
    }
    if matches!(kind, None | Some(SearchKind::Playlists)) {
        entries.extend(
            results
                .playlists
                .iter()
                .cloned()
                .map(LibraryEntry::Playlist),
        );
    }
    entries
}

/// Types a term and searches: moves `state` through [`SearchEvent`]s. Returns when the answer is in
/// (or at once for an empty term). The host cancels by dropping the future when a newer term is
/// typed; an answer that still arrives for an old term is dropped by the reducer anyway.
pub async fn search(state: &mut SearchState, source: &dyn MusicSource, text: &str, online: bool) {
    *state =
        std::mem::replace(state, SearchState::Idle).reduce(SearchEvent::Typed(text.to_owned()));
    let SearchState::Searching { term, .. } = state else {
        return;
    };
    let term = term.clone();
    if !online {
        *state = std::mem::replace(state, SearchState::Idle).reduce(SearchEvent::WentOffline);
        return;
    }
    let event = match source.search(&term).await {
        Ok(results) => SearchEvent::Answered { term, results },
        Err(error) => SearchEvent::Failed { term, error },
    };
    *state = std::mem::replace(state, SearchState::Idle).reduce(event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::AccountKey;
    use crate::list_state::{Failure, Origin};
    use crate::mock::MockSource;
    use crate::model::{AlbumKind, SourceKind};
    use crate::source::PlaylistDetail;
    use futures_executor::block_on;
    use swiftly_cache::CacheConfig;
    use swiftly_net::ErrorKind;

    const T0: UnixMillis = 1_000_000;

    fn account() -> AccountKey {
        AccountKey::new("https://music.example", "u1")
    }

    fn cache() -> EntityCache {
        EntityCache::in_memory(CacheConfig::default()).expect("cache")
    }

    fn lib() -> Library {
        Library::new(Arc::new(StandardCollator::new("de").expect("collator")))
    }

    fn source() -> MockSource {
        MockSource::new(SourceKind::Jellyfin, account(), "paul")
    }

    fn names(state: &ListState<LibraryEntry>) -> Vec<String> {
        state.items().iter().map(|e| e.name().to_owned()).collect()
    }

    fn playlist(id: &str, name: &str) -> PlaylistDetail {
        PlaylistDetail::with_positions(Playlist::new(id, name), Vec::new())
    }

    fn fixture() -> MockSource {
        let mut single = Album::new("s", "Hit Single");
        single.kind = Some(AlbumKind::Single);
        source()
            .with_albums(vec![
                Album::new("a1", "Zebra"),
                Album::new("a2", "Album 10"),
                Album::new("a3", "Album 9"),
                single,
            ])
            .with_artists(vec![Artist::new("k1", "Beta")])
            .with_playlists(vec![playlist("p1", "Mittag")])
            .with_tracks(vec![Track {
                favourite: true,
                ..Track::new("t1", "Song")
            }])
    }

    fn load(library: &mut Library, source: &MockSource, cache: &EntityCache) {
        library.restore(cache, source);
        block_on(library.refresh(source, cache, true));
    }

    fn server_error() -> MusicError {
        MusicError::Http { status: 500 }
    }

    fn network_error() -> MusicError {
        MusicError::Net(swiftly_net::ErrorKind::Network { code: -1009 })
    }

    // ------------------------------------------------------------ lists and order

    #[test]
    fn one_list_per_capsule_and_everything_mixed_a_to_z() {
        let (source, cache) = (fixture(), cache());
        let mut library = lib();
        library.set_sort(LibrarySort::Name);
        load(&mut library, &source, &cache);
        // The single stands on its artist's page, not here ("Album 10" after "Album 9").
        assert_eq!(
            names(&library.shelf(Some(Capsule::Albums))),
            ["Album 9", "Album 10", "Zebra"]
        );
        assert_eq!(names(&library.shelf(Some(Capsule::Playlists))), ["Mittag"]);
        assert_eq!(names(&library.shelf(Some(Capsule::Artists))), ["Beta"]);
        assert_eq!(
            names(&library.shelf(None)),
            ["Album 9", "Album 10", "Beta", "Mittag", "Zebra"]
        );
        // Songs wait until asked for.
        assert!(library.shelf(Some(Capsule::Songs)).is_loading());
        assert!(!source.calls().iter().any(|c| c.starts_with("tracks")));
    }

    #[test]
    fn recently_played_puts_the_played_first_and_the_device_counts_too() {
        let source = source().with_albums(vec![
            Album {
                last_played: Some(T0),
                ..Album::new("x", "Xylophon")
            },
            Album {
                last_played: Some(T0 + 10),
                ..Album::new("y", "Yacht")
            },
            Album::new("z", "Zebra"),
        ]);
        let (cache, mut library) = (cache(), lib());
        load(&mut library, &source, &cache);
        assert_eq!(
            names(&library.shelf(Some(Capsule::Albums))),
            ["Yacht", "Xylophon", "Zebra"]
        );
        // Played on this device later than the server knows: it moves up.
        let mut played = CollectionRef::new(CollectionKind::Album, "z", "Zebra");
        played.time = Some(T0 + 100);
        library.set_played_on_device(&[played]);
        assert_eq!(
            names(&library.shelf(Some(Capsule::Albums))),
            ["Zebra", "Yacht", "Xylophon"]
        );
    }

    #[test]
    fn recently_added_sorts_newest_first() {
        let source = source().with_albums(vec![
            Album {
                added: Some(T0),
                ..Album::new("a", "Alt")
            },
            Album {
                added: Some(T0 + 5),
                ..Album::new("b", "Neu")
            },
        ]);
        let (cache, mut library) = (cache(), lib());
        library.set_sort(LibrarySort::RecentlyAdded);
        load(&mut library, &source, &cache);
        assert_eq!(names(&library.shelf(Some(Capsule::Albums))), ["Neu", "Alt"]);
    }

    // ------------------------------------------------------------ pinned rows

    #[test]
    fn lieblingssongs_and_geladen_are_pinned_above_all_and_playlists_only() {
        let (source, cache) = (fixture(), cache());
        let mut library = lib();
        load(&mut library, &source, &cache);
        // The lists are there without the count, which nobody waited for.
        let uncounted = PinnedRow::Favourites { count: None };
        assert_eq!(library.pinned(None), [uncounted]);
        assert!(!source.calls().iter().any(|c| c == "favourite_tracks"));
        let count = block_on(source.favourite_tracks())
            .expect("favourites")
            .len();
        library.set_favourites(Some(count));
        let favourites = PinnedRow::Favourites { count: Some(1) };
        assert_eq!(library.pinned(None), [favourites]);
        // "Geladen" only when something lies on the device.
        library.set_downloaded(Downloaded {
            songs: 12,
            ..Downloaded::default()
        });
        let both = [favourites, PinnedRow::Downloaded { songs: 12 }];
        assert_eq!(library.pinned(None), both);
        assert_eq!(library.pinned(Some(Capsule::Playlists)), both);
        for capsule in [Capsule::Albums, Capsule::Artists, Capsule::Songs] {
            assert!(library.pinned(Some(capsule)).is_empty(), "{capsule:?}");
        }
    }

    #[test]
    fn offline_the_library_shows_the_device_and_no_pinned_rows() {
        let (source, cache) = (fixture(), cache());
        let mut library = lib();
        library.set_downloaded(Downloaded {
            albums: vec![Album::new("d1", "Geladenes Album")],
            playlists: Vec::new(),
            songs: 9,
            ..Downloaded::default()
        });
        load(&mut library, &source, &cache);
        block_on(library.refresh(&source, &cache, false));
        assert_eq!(library.mode(), Mode::DeviceOnly);
        assert_eq!(
            names(&library.shelf(Some(Capsule::Albums))),
            ["Geladenes Album"]
        );
        assert!(library.shelf(Some(Capsule::Playlists)).is_empty_answer());
        assert_eq!(library.shelf(Some(Capsule::Artists)), ListState::Offline);
        assert_eq!(names(&library.shelf(None)), ["Geladenes Album"]);
        assert!(library.pinned(None).is_empty());
        // Back online: the server's lists come back.
        block_on(library.refresh(&source, &cache, true));
        assert_eq!(library.mode(), Mode::Online);
        assert_eq!(library.pinned(None).len(), 2);
        assert!(names(&library.shelf(Some(Capsule::Albums))).contains(&"Zebra".to_owned()));
    }

    fn device_track(id: &str, title: &str, artist: (&str, &str), album: &str) -> Track {
        Track {
            artist: Some(artist.1.into()),
            artists: vec![artist.1.into()],
            artist_id: Some(artist.0.into()),
            album_id: Some(album.into()),
            ..Track::new(id, title)
        }
    }

    fn stored(track: &Track) -> crate::offline::StoredFile {
        crate::offline::StoredFile {
            track: track.clone(),
            path: format!("{}.mp3", track.id),
            size: 10,
            kind: crate::source::PlayKind::Direct,
            mime: None,
            loaded_at: 1,
        }
    }

    #[test]
    fn offline_artists_and_songs_come_from_the_files_and_marks_need_a_whole_album() {
        let (source, cache) = (fixture(), cache());
        let a = device_track("t1", "Zeta", ("k1", "Kira"), "d1");
        let b = device_track("t2", "Alpha", ("k1", "Kira"), "d2");
        let c = device_track("t3", "Mitte", ("k2", "Anton"), "d3");
        let missing = device_track("t9", "Fehlt", ("k2", "Anton"), "d3");
        let mut dir = crate::offline::Directory::new();
        dir.add_collection(
            CollectionRef::new(CollectionKind::Album, "d1", "Eins"),
            vec![a.clone()],
            1,
        );
        dir.add_collection(
            CollectionRef::new(CollectionKind::Album, "d3", "Drei"),
            vec![c.clone(), missing],
            2,
        );
        for t in [&a, &b, &c] {
            dir.record(stored(t));
        }
        let mut library = lib();
        library.set_downloaded(
            Downloaded {
                albums: vec![Album::new("d1", "Eins"), Album::new("d3", "Drei")],
                songs: 3,
                ..Downloaded::default()
            }
            .with_files(&dir),
        );
        load(&mut library, &source, &cache);
        block_on(library.refresh(&source, &cache, false));
        let artists = library.shelf(Some(Capsule::Artists));
        assert_eq!(names(&artists), ["Anton", "Kira"], "sorted, once each");
        block_on(library.refresh_songs(&source, &cache, false));
        assert_eq!(
            names(&library.shelf(Some(Capsule::Songs))),
            ["Alpha", "Mitte", "Zeta"]
        );
        let album = |id: &str| LibraryEntry::Album(Album::new(id, id));
        assert!(library.is_downloaded(&album("d1").key()), "whole");
        assert!(
            !library.is_downloaded(&album("d3").key()),
            "one song still missing"
        );
        assert!(library.is_downloaded(&LibraryEntry::Track(a).key()));
    }

    // ------------------------------------------------------------ states

    #[test]
    fn cached_first_and_a_failed_refresh_keeps_it() {
        let (source, cache) = (fixture(), cache());
        let mut warm = lib();
        load(&mut warm, &source, &cache);

        let broken = source_with_error(server_error());
        let mut library = lib();
        library.restore(&cache, &broken);
        let shown = library.shelf(None);
        assert_eq!(shown.origin(), Some(Origin::Cache));
        assert_eq!(names(&shown).len(), 5);
        assert!(broken.calls().is_empty());
        block_on(library.refresh(&broken, &cache, true));
        assert_eq!(
            library.shelf(None),
            shown,
            "cached content stays when the refresh fails"
        );
    }

    #[test]
    fn the_order_of_a_server_without_times_is_remembered() {
        let (source, cache) = (fixture(), cache());
        let mut warm = lib();
        load(&mut warm, &source, &cache);
        let order = names(&warm.shelf(Some(Capsule::Albums)));
        assert_eq!(
            order,
            ["Zebra", "Album 10", "Album 9"],
            "as the server gives it"
        );
        let mut library = lib();
        library.restore(&cache, &source);
        assert_eq!(names(&library.shelf(Some(Capsule::Albums))), order);
        assert_eq!(
            names(&library.shelf(None)),
            names(&warm.shelf(None)),
            "nothing moves when the server answers"
        );
    }

    fn source_with_error(error: MusicError) -> MockSource {
        let source = source();
        source.fail_with(Some(error));
        source
    }

    #[test]
    fn empty_failed_and_offline_are_different_states() {
        let cache = cache();
        let mut library = lib();
        load(&mut library, &source(), &cache);
        assert!(library.shelf(None).is_empty_answer());

        let mut library = lib();
        load(&mut library, &source_with_error(server_error()), &cache);
        assert_eq!(
            library.shelf(None),
            ListState::Failed(Failure::Error(server_error()))
        );

        let mut library = lib();
        let network = MusicError::Net(ErrorKind::Network { code: -1009 });
        load(&mut library, &source_with_error(network), &cache);
        assert_eq!(library.shelf(None), ListState::Offline);

        assert!(lib().shelf(None).is_loading());
    }

    #[test]
    fn the_chosen_library_never_shows_the_other_ones_lists() {
        let (source, cache) = (fixture(), cache());
        source.select_library(Some("m1".into()));
        let mut library = lib();
        load(&mut library, &source, &cache);
        source.select_library(Some("m2".into()));
        library.restore(&cache, &source);
        assert!(library.shelf(None).is_loading());
        source.select_library(Some("m1".into()));
        library.restore(&cache, &source);
        assert_eq!(library.shelf(None).origin(), Some(Origin::Cache));
    }

    #[test]
    fn an_answer_that_arrives_after_another_library_was_chosen_is_kept_under_neither() {
        for call in ["albums", "tracks"] {
            let (source, cache) = (fixture(), cache());
            source.select_library(Some("m1".into()));
            let mut library = lib();
            library.restore(&cache, &source);
            source.select_library_during(call, "m2");
            if call == "albums" {
                block_on(library.refresh(&source, &cache, true));
            } else {
                block_on(library.refresh_songs(&source, &cache, true));
            }
            for id in ["m1", "m2"] {
                source.select_library(Some(id.into()));
                let mut fresh = lib();
                fresh.restore(&cache, &source);
                assert!(
                    fresh.shelf(Some(Capsule::Albums)).is_loading(),
                    "{call} {id}"
                );
                let songs = list_key("library.songs", Some(id));
                let scope = scope_of(&source.account());
                assert!(
                    read_list::<Track>(&cache, &scope, &songs).is_none(),
                    "{call} {id}"
                );
            }
        }
    }

    // ------------------------------------------------------------ paging

    #[test]
    fn albums_and_artists_page_and_a_capsule_pages_its_own_list() {
        let albums = (0..250).map(|i| Album::new(format!("a{i:03}"), format!("Album {i:03}")));
        let artists = (0..450).map(|i| Artist::new(format!("k{i:03}"), format!("Artist {i:03}")));
        let source = source()
            .with_albums(albums.collect())
            .with_artists(artists.collect());
        let (cache, mut library) = (cache(), lib());
        library.set_sort(LibrarySort::Name);
        load(&mut library, &source, &cache);
        assert_eq!(
            library.shelf(Some(Capsule::Albums)).items().len(),
            ALBUM_PAGE
        );
        assert_eq!(
            library.shelf(Some(Capsule::Artists)).items().len(),
            ARTIST_PAGE
        );
        assert!(
            library.has_more(Some(Capsule::Albums)) && library.has_more(Some(Capsule::Artists))
        );
        assert!(!library.has_more(Some(Capsule::Playlists)));

        // Under "Artists" the artists page, not all albums first.
        block_on(library.load_more(Some(Capsule::Artists), &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Artists)).items().len(), 400);
        assert_eq!(
            library.shelf(Some(Capsule::Albums)).items().len(),
            ALBUM_PAGE
        );

        // Mixed: albums first, then the artists once the albums are complete.
        block_on(library.load_more(None, &source, &cache));
        block_on(library.load_more(None, &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Albums)).items().len(), 250);
        assert!(library.has_more(None), "the artists are still not complete");
        block_on(library.load_more(None, &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Artists)).items().len(), 450);
        assert!(!library.has_more(None));

        // What was paged in comes back from the cache.
        let mut again = lib();
        again.set_sort(LibrarySort::Name);
        again.restore(&cache, &source);
        assert_eq!(again.shelf(Some(Capsule::Albums)).items().len(), 250);
    }

    #[test]
    fn a_failed_page_stops_paging_and_keeps_the_list() {
        let albums = (0..150).map(|i| Album::new(format!("a{i:03}"), format!("Album {i:03}")));
        let source = source().with_albums(albums.collect());
        let (cache, mut library) = (cache(), lib());
        library.set_sort(LibrarySort::Name);
        load(&mut library, &source, &cache);
        source.fail_with(Some(server_error()));
        block_on(library.load_more(Some(Capsule::Albums), &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Albums)).items().len(), 100);
        assert!(!library.has_more(Some(Capsule::Albums)));
        assert_eq!(library.paging(Some(Capsule::Albums)), Paging::Failed(100));
        assert_eq!(library.paging(None), Paging::Failed(100));
        // Still failing: asking again without the button does nothing.
        block_on(library.load_more(Some(Capsule::Albums), &source, &cache));
        assert_eq!(library.paging(Some(Capsule::Albums)), Paging::Failed(100));
        // Network back, "Erneut versuchen": the same page comes, the list end clears.
        source.fail_with(None);
        library.retry_paging(Some(Capsule::Albums));
        assert!(library.has_more(Some(Capsule::Albums)));
        block_on(library.load_more(Some(Capsule::Albums), &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Albums)).items().len(), 150);
        assert_eq!(library.paging(Some(Capsule::Albums)), Paging::Complete);
    }

    #[test]
    fn a_failed_songs_page_is_retried_from_the_same_place() {
        let tracks = (0..150).map(|i| Track::new(format!("t{i:03}"), format!("Song {i:03}")));
        let source = source().with_tracks(tracks.collect());
        let (cache, mut library) = (cache(), lib());
        load(&mut library, &source, &cache);
        block_on(library.refresh_songs(&source, &cache, true));
        assert_eq!(library.paging(Some(Capsule::Songs)), Paging::More(100));
        source.fail_with(Some(network_error()));
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        assert_eq!(library.paging(Some(Capsule::Songs)), Paging::Failed(100));
        assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 100);
        source.fail_with(None);
        library.retry_paging(Some(Capsule::Songs));
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 150);
        assert_eq!(library.paging(Some(Capsule::Songs)), Paging::Complete);
    }

    #[test]
    fn the_count_beside_the_chips_needs_the_servers_answer() {
        let tracks = (0..250).map(|i| Track::new(format!("t{i:03}"), format!("Song {i:03}")));
        let source = source()
            .with_playlists(vec![playlist("p1", "Eins"), playlist("p2", "Zwei")])
            .with_tracks(tracks.collect());
        let (cache, mut library) = (cache(), lib());
        // Nothing asked yet: no number for any capsule.
        assert_eq!(library.count(Some(Capsule::Playlists)), None);
        assert_eq!(library.count(None), None);
        load(&mut library, &source, &cache);
        assert_eq!(library.count(Some(Capsule::Playlists)), Some(2));
        assert_eq!(library.count(None), None, "mixed has no single number");
        // Songs wait until asked for.
        assert_eq!(library.count(Some(Capsule::Songs)), None);
        block_on(library.refresh_songs(&source, &cache, true));
        let first = library.count(Some(Capsule::Songs));
        assert!(
            first.is_none() || first == Some(250),
            "a total or nothing, never the page size"
        );
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        assert_eq!(
            library.count(Some(Capsule::Songs)),
            Some(250),
            "complete list counts what it shows"
        );
        // Offline: the device's own list, no number.
        block_on(library.refresh(&source, &cache, false));
        assert_eq!(library.count(Some(Capsule::Playlists)), None);
        // A failed answer shows no number.
        let mut failed = lib();
        load(&mut failed, &source_with_error(server_error()), &cache);
        assert_eq!(failed.count(Some(Capsule::Playlists)), None);
    }

    #[test]
    fn songs_load_when_first_asked_for_and_page() {
        let tracks = (0..250).map(|i| Track::new(format!("t{i:03}"), format!("Song {i:03}")));
        let source = source().with_tracks(tracks.collect());
        let (cache, mut library) = (cache(), lib());
        load(&mut library, &source, &cache);
        block_on(library.refresh_songs(&source, &cache, true));
        assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), SONG_PAGE);
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        block_on(library.load_more(Some(Capsule::Songs), &source, &cache));
        assert_eq!(library.shelf(Some(Capsule::Songs)).items().len(), 250);
        assert!(!library.has_more(Some(Capsule::Songs)));
        block_on(library.refresh_songs(&source, &cache, false));
        assert_eq!(
            library.shelf(Some(Capsule::Songs)).items().len(),
            250,
            "offline keeps them"
        );
    }

    // ------------------------------------------------------------ search

    fn hits(titles: &[&str]) -> SearchResults {
        SearchResults {
            tracks: titles.iter().map(|t| Track::new(*t, *t)).collect(),
            ..SearchResults::default()
        }
    }

    #[test]
    fn typing_searches_and_an_empty_term_is_idle() {
        let state = SearchState::Idle.reduce(SearchEvent::Typed("  ".into()));
        assert_eq!(state, SearchState::Idle);
        let state = state.reduce(SearchEvent::Typed(" abba ".into()));
        assert_eq!(
            state,
            SearchState::Searching {
                term: "abba".into(),
                previous: None
            }
        );
        let state = state.reduce(SearchEvent::Answered {
            term: "abba".into(),
            results: hits(&["x"]),
        });
        assert_eq!(state.results().map(|r| r.tracks.len()), Some(1));
        // Clearing the field ends the search state.
        assert_eq!(
            state.reduce(SearchEvent::Typed(String::new())),
            SearchState::Idle
        );
    }

    #[test]
    fn old_results_stay_while_the_next_term_searches_and_a_late_answer_is_dropped() {
        let state = SearchState::Idle
            .reduce(SearchEvent::Typed("ab".into()))
            .reduce(SearchEvent::Answered {
                term: "ab".into(),
                results: hits(&["old"]),
            })
            .reduce(SearchEvent::Typed("abb".into()));
        assert_eq!(state.term(), "abb");
        assert_eq!(
            state.results().map(|r| r.tracks[0].id.clone()).as_deref(),
            Some("old")
        );
        // The answer to the old term arrives late.
        let state = state.reduce(SearchEvent::Answered {
            term: "ab".into(),
            results: hits(&["late"]),
        });
        assert_eq!(state.term(), "abb");
        assert!(matches!(state, SearchState::Searching { .. }));
        let state = state.reduce(SearchEvent::Answered {
            term: "abb".into(),
            results: SearchResults::default(),
        });
        assert_eq!(state, SearchState::NoResults { term: "abb".into() });
    }

    #[test]
    fn a_failed_search_shows_no_old_results_under_a_new_term() {
        let state = SearchState::Idle
            .reduce(SearchEvent::Typed("ab".into()))
            .reduce(SearchEvent::Answered {
                term: "ab".into(),
                results: hits(&["old"]),
            })
            .reduce(SearchEvent::Typed("abc".into()))
            .reduce(SearchEvent::Failed {
                term: "abc".into(),
                error: server_error(),
            });
        assert_eq!(
            state,
            SearchState::Failed {
                term: "abc".into(),
                error: server_error()
            }
        );
        assert!(state.results().is_none());
        let state = state.reduce(SearchEvent::Retry);
        assert_eq!(
            state,
            SearchState::Searching {
                term: "abc".into(),
                previous: None
            }
        );
        let offline = state.reduce(SearchEvent::Failed {
            term: "abc".into(),
            error: MusicError::Net(ErrorKind::Network { code: -1009 }),
        });
        assert_eq!(offline, SearchState::Offline { term: "abc".into() });
    }

    #[test]
    fn the_search_page_asks_the_source_and_finds_every_kind() {
        let source = fixture();
        let mut state = SearchState::Idle;
        block_on(search(&mut state, &source, "  ", true));
        assert_eq!(state, SearchState::Idle);
        assert!(source.calls().is_empty(), "an empty term asks nothing");
        block_on(search(&mut state, &source, "zebra", true));
        let results = state.results().expect("results");
        assert_eq!(results.albums.len(), 1);
        assert_eq!(search_entries(results, None).len(), 1);
        assert!(search_entries(results, Some(SearchKind::Songs)).is_empty());
        block_on(search(&mut state, &source, "mittag", false));
        assert_eq!(
            state,
            SearchState::Offline {
                term: "mittag".into()
            }
        );
        source.fail_with(Some(server_error()));
        block_on(search(&mut state, &source, "mittag", true));
        assert!(matches!(state, SearchState::Failed { .. }));
        source.fail_with(None);
        block_on(search(&mut state, &source, "nichts-da", true));
        assert_eq!(
            state,
            SearchState::NoResults {
                term: "nichts-da".into()
            }
        );
    }
}
