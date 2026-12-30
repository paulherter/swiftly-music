//! **The start page** (`Startseite.swift`): the "recently heard" grid on top, then the rails in
//! page order: "Neu erschienen" → "Für Fans von …" → "Zuletzt hinzugefügt" → "Oft gehört" →
//! "Playlists" → "Zufällige Alben" → "Genres" (the view model puts them together).
//!
//! Each rail has its own [`ListState`]: the fast one never waits for the slow ones (on Jellyfin
//! "recently played" and "frequent" go over up to 800 played songs, while the new albums are done at
//! once). Painting is stale-while-revalidate: [`Home::restore`] reads the cache first (and the
//! device's own list), [`Home::refresh`] asks the server and stores the answer. What is shown stays
//! when a refresh fails.
//!
//! * **Zuletzt gehört** (the grid): [`RecentlyHeard::COUNT`] (8) shown, [`RecentlyHeard::REMEMBERED`]
//!   (40) remembered on the device; the server's "recently played" albums fill what the device list
//!   does not have (see [`RecentlyHeard::grid`]: the most played and the newest albums fill up).
//! * **Neu erschienen**: [`Home::releases`], the library's albums with the newest release year;
//!   the view model prefers what a Swiftly Engine knows of the library's artists' new releases.
//! * **Für Fans von …**: [`Home::similar`], albums of the artists the server finds similar to one
//!   of the most played artists ([`Home::top_artists`]).
//! * **Zuletzt hinzugefügt**: the newest albums; the NEW badge is [`Home::is_new`] (14 days, never
//!   heard).
//! * **Sofortmix**: [`MixSuggestions::standard`] of the played and the frequent albums.
//! * **Oft gehört**: the most played albums ([`FREQUENT_COUNT`]), the same answer the mixes use.
//! * **Playlists**: [`PlaylistTile::Favourites`] ("Lieblingssongs", pinned first like in the
//!   library) and then the server's playlists.
//! * **Zufällige Alben**: [`RANDOM_COUNT`] random albums. The cache paints the last set at the
//!   start; every refresh draws a new one.
//! * **Genres**: the server's genre list.
//!
//! Every rail has its own state and its own cache key, a failing rail never blocks the others, and
//! a rail whose answer is empty is [`ListState::Empty`], which the screen hides.
//!
//! The poll watchdog rule ([`PollWatchdog`]) judges the refreshes: three failed refreshes in a row
//! mean the shown content is outdated ([`Home::is_outdated`]); [`Home::timeout_passed`] ends the wait
//! of placeholders that nothing filled.

use std::collections::HashMap;

use futures_util::future::{join, join_all, join5};
use swiftly_cache::{CacheError, EntityCache};
use swiftly_queue::poll_watchdog::{PollWatchdog, State as ConnectionState};

use crate::ids::AccountKey;
use crate::list_state::{Failure, ListEvent, ListState};
use crate::listcache::{list_key, read_list, scope_of, write_list};
use crate::model::{
    Album, AlbumKind, Artist, CollectionKind, CollectionRef, Genre, Playlist, UnixMillis,
};
use crate::release_kind::release_kind;
use crate::source::{AlbumSort, FavouriteTarget, ListQuery, MusicError, MusicSource};
use crate::start_rules::{MixSuggestion, MixSuggestions, Novelty, RecentlyHeard};

/// How many "recently played" albums the page asks for.
pub const PLAYED_COUNT: usize = 16;
/// How many "recently added" albums the page asks for.
pub const ADDED_COUNT: usize = 20;
/// How many "most played" albums feed the mixes.
pub const FREQUENT_COUNT: usize = 30;
/// How many random albums the page draws.
pub const RANDOM_COUNT: usize = 30;
/// The old page refreshed when the app came back after this many seconds.
pub const FOREGROUND_REFRESH_SECS: u64 = 30;

const KEY_PLAYED: &str = "home.played";
const KEY_ADDED: &str = "home.added";
const KEY_FREQUENT: &str = "home.frequent";
const KEY_PLAYLISTS: &str = "home.playlists";
const KEY_RANDOM: &str = "home.random";
const KEY_GENRES: &str = "home.genres";
const KEY_RELEASES: &str = "home.releases";
const KEY_SIMILAR: &str = "home.similar";
const KEY_SIMILAR_ARTIST: &str = "home.similar.artist";

/// How many albums sorted by release year the page asks for ("Neu erschienen").
pub const RELEASES_COUNT: usize = 20;
/// How many of the most played artists are tried for "Für Fans von …".
pub const SIMILAR_SEEDS: usize = 3;
/// How many similar artists are asked for.
pub const SIMILAR_ARTISTS: usize = 4;
/// How many albums "Für Fans von …" shows at most.
pub const SIMILAR_ALBUMS: usize = 12;

/// "Für Fans von <artist>": the artist the page is based on and the albums of similar artists
/// that the library holds.
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarRail {
    /// The artist the suggestion starts from (one of the most played).
    pub artist: Artist,
    /// Albums of similar artists, one artist after the other in turns.
    pub albums: Vec<Album>,
}

/// A tile of the "Playlists" rail.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaylistTile {
    /// "Lieblingssongs", always first; the number of songs once known.
    Favourites {
        /// How many favourite songs.
        count: Option<usize>,
    },
    /// One of the server's playlists, in the server's order.
    Playlist(Playlist),
}

/// What the page as a whole shows.
#[derive(Debug, Clone, PartialEq)]
pub enum HomePage {
    /// Placeholders.
    Loading,
    /// At least one rail has something.
    Content,
    /// The server has nothing: "Hier ist noch nichts".
    Empty,
    /// "Kein Netz": nothing cached and no network.
    Offline,
    /// Nothing to show and the server did not answer.
    Failed(Failure),
}

/// The start page's state.
#[derive(Debug, Clone)]
pub struct Home {
    library: Option<String>,
    own: Vec<CollectionRef>,
    played: Option<Vec<Album>>,
    played_from_server: bool,
    frequent: Option<Vec<Album>>,
    frequent_from_server: bool,
    recent: ListState<CollectionRef>,
    added: ListState<Album>,
    mixes: ListState<MixSuggestion>,
    most_played: ListState<Album>,
    playlist_list: Option<Vec<Playlist>>,
    playlists_from_server: bool,
    favourites: Option<usize>,
    playlists: ListState<PlaylistTile>,
    random: ListState<Album>,
    genres: ListState<Genre>,
    releases: Vec<Album>,
    similar: Option<SimilarRail>,
    watchdog: PollWatchdog,
    refused: Option<MusicError>,
    unreached: Option<MusicError>,
}

impl Home {
    /// A page that has not loaded; `own` is the device's remembered "recently heard" list
    /// (see [`crate::persist`]).
    pub fn new(own: Vec<CollectionRef>) -> Self {
        let mut home = Self {
            library: None,
            own,
            played: None,
            played_from_server: false,
            frequent: None,
            frequent_from_server: false,
            recent: ListState::Loading,
            added: ListState::Loading,
            mixes: ListState::Loading,
            most_played: ListState::Loading,
            playlist_list: None,
            playlists_from_server: false,
            favourites: None,
            playlists: ListState::Loading,
            random: ListState::Loading,
            genres: ListState::Loading,
            releases: Vec::new(),
            similar: None,
            watchdog: PollWatchdog::new(),
            refused: None,
            unreached: None,
        };
        home.recompute();
        home
    }

    /// The answer with which the server refused the sign-in on the last refresh, when it did. The
    /// remembered rails stay on screen then, so the page alone does not show it.
    pub fn refused(&self) -> Option<&MusicError> {
        self.refused.as_ref()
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

    /// "Zuletzt gehört", the start grid: up to [`RecentlyHeard::COUNT`] collections, newest first.
    pub fn recent(&self) -> &ListState<CollectionRef> {
        &self.recent
    }

    /// "Zuletzt hinzugefügt".
    pub fn added(&self) -> &ListState<Album> {
        &self.added
    }

    /// "Sofortmix".
    pub fn mixes(&self) -> &ListState<MixSuggestion> {
        &self.mixes
    }

    /// "Oft gehört".
    pub fn most_played(&self) -> &ListState<Album> {
        &self.most_played
    }

    /// "Playlists": Lieblingssongs first, then the server's playlists.
    pub fn playlists(&self) -> &ListState<PlaylistTile> {
        &self.playlists
    }

    /// "Zufällige Alben".
    pub fn random(&self) -> &ListState<Album> {
        &self.random
    }

    /// "Genres".
    pub fn genres(&self) -> &ListState<Genre> {
        &self.genres
    }

    /// The library's albums with the newest release year first (the page keeps the recent years).
    pub fn releases(&self) -> &[Album] {
        &self.releases
    }

    /// "Für Fans von …", when the server knew similar artists that the library holds.
    pub fn similar(&self) -> Option<&SimilarRail> {
        self.similar.as_ref()
    }

    /// The most played artists as (id, name), best first: what the frequent albums say, then the
    /// recently played ones. Albums without an artist id are skipped.
    pub fn top_artists(&self, limit: usize) -> Vec<(String, String)> {
        // (id, name, score, first seen)
        let mut seen: Vec<(String, String, u64, usize)> = Vec::new();
        let albums = self
            .frequent
            .iter()
            .chain(self.played.iter())
            .flatten()
            .filter(|a| a.artist_id.is_some());
        for (at, album) in albums.enumerate() {
            let Some(id) = album.artist_id.clone() else {
                continue;
            };
            let plays = u64::from(album.play_count.unwrap_or(0));
            match seen.iter_mut().find(|e| e.0 == id) {
                Some(entry) => entry.2 += plays,
                None => {
                    let name = album
                        .artists
                        .first()
                        .or(album.artist.as_ref())
                        .cloned()
                        .unwrap_or_default();
                    seen.push((id, name, plays, at));
                }
            }
        }
        seen.sort_by(|a, b| b.2.cmp(&a.2).then(a.3.cmp(&b.3)));
        seen.into_iter()
            .filter(|e| !e.1.is_empty())
            .take(limit)
            .map(|e| (e.0, e.1))
            .collect()
    }

    /// The albums "recently heard" refers to (kind and details of the tiles), if loaded.
    pub fn played_albums(&self) -> &[Album] {
        self.played.as_deref().unwrap_or(&[])
    }

    /// Every album the page holds, some more than once.
    pub fn albums(&self) -> impl Iterator<Item = &Album> {
        self.played
            .iter()
            .chain(&self.frequent)
            .flatten()
            .chain(self.added.items())
            .chain(self.most_played.items())
            .chain(self.random.items())
            .chain(&self.releases)
            .chain(self.similar.iter().flat_map(|rail| &rail.albums))
    }

    /// Asks `heart` for the heart of every album and playlist of the page (it gets the one shown)
    /// and takes what it says. Whether one changed.
    pub fn set_hearts(&mut self, heart: impl Fn(&FavouriteTarget, bool) -> bool) -> bool {
        let mut changed = false;
        let mut take = |target: FavouriteTarget, shown: &mut bool| {
            let on = heart(&target, *shown);
            changed |= on != *shown;
            *shown = on;
        };
        let albums = self
            .played
            .iter_mut()
            .chain(&mut self.frequent)
            .flatten()
            .chain(self.added.items_mut())
            .chain(self.most_played.items_mut())
            .chain(self.random.items_mut())
            .chain(&mut self.releases)
            .chain(self.similar.iter_mut().flat_map(|rail| &mut rail.albums));
        for album in albums {
            take(
                FavouriteTarget::Album(album.id.clone()),
                &mut album.favourite,
            );
        }
        let tiles = self
            .playlists
            .items_mut()
            .iter_mut()
            .filter_map(|tile| match tile {
                PlaylistTile::Playlist(p) => Some(p),
                PlaylistTile::Favourites { .. } => None,
            });
        for list in self.playlist_list.iter_mut().flatten().chain(tiles) {
            take(
                FavouriteTarget::Playlist(list.id.clone()),
                &mut list.favourite,
            );
        }
        changed
    }

    /// The NEW badge of an album: added within 14 days and never heard.
    pub fn is_new(album: &Album, now: UnixMillis) -> bool {
        Novelty::is_new(album.added, album.play_count, now)
    }

    /// The device's list changed (something was played): the rail follows without a network call.
    pub fn set_own(&mut self, own: Vec<CollectionRef>) {
        self.own = own;
        self.recompute_recent();
    }

    /// How the page as a whole looks (the old page's order of checks).
    pub fn page(&self) -> HomePage {
        let rails = [
            self.recent.is_loaded(),
            self.added.is_loaded(),
            self.mixes.is_loaded(),
            self.most_played.is_loaded(),
            self.playlists.is_loaded(),
            self.random.is_loaded(),
            self.genres.is_loaded(),
        ];
        if rails.iter().any(|&loaded| loaded) {
            return HomePage::Content;
        }
        let states = [
            matches!(self.recent, ListState::Loading),
            matches!(self.added, ListState::Loading),
        ];
        if states.iter().any(|&loading| loading) {
            return HomePage::Loading;
        }
        if self.recent.is_empty_answer() || self.added.is_empty_answer() {
            return HomePage::Empty;
        }
        if matches!(self.recent, ListState::Offline) || matches!(self.added, ListState::Offline) {
            return HomePage::Offline;
        }
        match (&self.recent, &self.added) {
            (ListState::Failed(failure), _) | (_, ListState::Failed(failure)) => {
                HomePage::Failed(failure.clone())
            }
            _ => HomePage::Loading,
        }
    }

    /// The poll watchdog's verdict over the refreshes.
    pub fn connection(&self) -> ConnectionState {
        self.watchdog.state()
    }

    /// Content is shown, but the last refreshes failed three times in a row: the screen may hint
    /// that it is outdated.
    pub fn is_outdated(&self) -> bool {
        self.watchdog.state() == ConnectionState::Disturbed && self.page() == HomePage::Content
    }

    // ------------------------------------------------------------------ cache first

    /// Paints what the cache has for this account and library, and what the device remembers.
    /// Call it before [`refresh`](Self::refresh), and again when the chosen library changes.
    pub fn restore(&mut self, cache: &EntityCache, source: &dyn MusicSource) {
        let library = source.selected_library();
        let scope = scope_of(&source.account());
        if library != self.library {
            *self = Self::new(std::mem::take(&mut self.own));
            self.library = library.clone();
        }
        let key = |base: &str| list_key(base, library.as_deref());
        if let Some(hit) = read_list::<Album>(cache, &scope, &key(KEY_ADDED)) {
            self.added.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        if let Some(hit) = read_list::<Album>(cache, &scope, &key(KEY_PLAYED)) {
            self.played = Some(hit.items);
        }
        if let Some(hit) = read_list::<Album>(cache, &scope, &key(KEY_FREQUENT)) {
            self.frequent = Some(hit.items);
        }
        if let Some(hit) = read_list::<Playlist>(cache, &scope, &key(KEY_PLAYLISTS)) {
            self.playlist_list = Some(hit.items);
        }
        if let Some(hit) = read_list::<Album>(cache, &scope, &key(KEY_RANDOM)) {
            self.random.apply(ListEvent::Cached {
                items: hit.items,
                next: None,
            });
        }
        if let Some(hit) = read_list::<Genre>(cache, &scope, &key(KEY_GENRES)) {
            self.genres.apply(ListEvent::Cached {
                // A list kept by an older version still has several genres in one name.
                items: crate::genre_merge::merge_genres(hit.items),
                next: None,
            });
        }
        if let Some(hit) = read_list::<Album>(cache, &scope, &key(KEY_RELEASES)) {
            self.releases = hit.items;
        }
        let similar_artist = read_list::<Artist>(cache, &scope, &key(KEY_SIMILAR_ARTIST))
            .and_then(|hit| hit.items.into_iter().next());
        let similar_albums = read_list::<Album>(cache, &scope, &key(KEY_SIMILAR));
        if let (Some(artist), Some(hit)) = (similar_artist, similar_albums) {
            self.similar = Some(SimilarRail {
                artist,
                albums: hit.items,
            });
        }
        self.recompute();
    }

    // ------------------------------------------------------------------ refresh

    /// Asks the server for all rails at once, stores the answers in the cache and updates
    /// the rails. `online` is the device's network state: without it nothing is asked and the
    /// rails that show nothing say "offline".
    pub async fn refresh(&mut self, source: &dyn MusicSource, cache: &EntityCache, online: bool) {
        let library = source.selected_library();
        if library != self.library {
            self.restore(cache, source);
        }
        self.refused = None;
        if !online {
            self.recent.apply(ListEvent::WentOffline);
            self.added.apply(ListEvent::WentOffline);
            self.mixes.apply(ListEvent::WentOffline);
            self.most_played.apply(ListEvent::WentOffline);
            self.playlists.apply(ListEvent::WentOffline);
            self.random.apply(ListEvent::WentOffline);
            self.genres.apply(ListEvent::WentOffline);
            self.unreached = Some(crate::source::no_network());
            return;
        }
        let account: AccountKey = source.account();
        let scope = scope_of(&account);
        let ticket = cache.ticket(&scope);
        let random_query = ListQuery {
            count: RANDOM_COUNT,
            ..ListQuery::new(AlbumSort::Random)
        };
        let ((played, added, frequent, playlists, favourites), (random, genres)) = join(
            join5(
                source.recently_heard_albums(PLAYED_COUNT),
                source.recently_added(ADDED_COUNT),
                source.frequent_albums(FREQUENT_COUNT),
                source.playlists(),
                source.favourite_tracks(),
            ),
            join(source.albums(random_query), source.genres()),
        )
        .await;
        // Another library was chosen while the calls were in flight: the answers belong to neither.
        if source.selected_library() != library {
            return;
        }
        self.refused = crate::source::refused_login([
            played.as_ref().err(),
            added.as_ref().err(),
            frequent.as_ref().err(),
            playlists.as_ref().err(),
            favourites.as_ref().err(),
            random.as_ref().err(),
            genres.as_ref().err(),
        ]);
        let key = |base: &str| list_key(base, library.as_deref());
        // A dropped account (sign-out while the call was in flight): the answer is thrown away.
        let store = |base: &str, albums: &[Album]| {
            write_list(cache, &ticket, &key(base), albums, None) != Err(CacheError::StaleTicket)
        };
        let mut answered = false;
        let mut first_error: Option<MusicError> = None;

        match played {
            Ok(albums) => {
                if !store(KEY_PLAYED, &albums) {
                    return;
                }
                answered = true;
                self.played = Some(albums);
                self.played_from_server = true;
            }
            Err(error) => {
                first_error.get_or_insert(error.clone());
                self.recent.apply(ListEvent::FetchFailed(error));
            }
        }
        match added {
            Ok(albums) => {
                if !store(KEY_ADDED, &albums) {
                    return;
                }
                answered = true;
                self.added.apply(ListEvent::Fetched {
                    items: albums,
                    next: None,
                });
            }
            Err(error) => {
                first_error.get_or_insert(error.clone());
                self.added.apply(ListEvent::FetchFailed(error));
            }
        }
        match frequent {
            Ok(albums) => {
                if !store(KEY_FREQUENT, &albums) {
                    return;
                }
                answered = true;
                self.frequent = Some(albums);
                self.frequent_from_server = true;
            }
            Err(error) => {
                first_error.get_or_insert(error.clone());
                self.most_played.apply(ListEvent::FetchFailed(error));
            }
        }
        // The rails below are independent: each keeps what it shows when its own call fails.
        match playlists {
            Ok(list) => {
                if write_list(cache, &ticket, &key(KEY_PLAYLISTS), &list, None)
                    == Err(CacheError::StaleTicket)
                {
                    return;
                }
                answered = true;
                self.playlist_list = Some(list);
                self.playlists_from_server = true;
            }
            Err(error) => self.playlists.apply(ListEvent::FetchFailed(error)),
        }
        // The number of favourites is a nicety: a failure leaves the tile without it.
        if let Ok(list) = favourites {
            self.favourites = Some(list.len());
        }
        match random {
            Ok(page) => {
                if !store(KEY_RANDOM, &page.items) {
                    return;
                }
                answered = true;
                self.random.apply(ListEvent::Fetched {
                    items: page.items,
                    next: None,
                });
            }
            Err(error) => self.random.apply(ListEvent::FetchFailed(error)),
        }
        match genres {
            Ok(list) => {
                if write_list(cache, &ticket, &key(KEY_GENRES), &list, None)
                    == Err(CacheError::StaleTicket)
                {
                    return;
                }
                answered = true;
                self.genres.apply(ListEvent::Fetched {
                    items: list,
                    next: None,
                });
            }
            Err(error) => self.genres.apply(ListEvent::FetchFailed(error)),
        }

        if answered {
            self.watchdog.answered();
            self.unreached = None;
        } else {
            self.watchdog.failed();
            self.unreached = first_error.clone().filter(|_| self.refused.is_none());
        }
        // The mixes wait for both sources, like the old page: they would reorder after the second
        // answer. A failed source simply contributes nothing; only when both failed it is an error.
        if self.played_from_server || self.frequent_from_server {
            self.recompute();
        } else {
            self.recompute_playlists();
            if let Some(error) = first_error {
                self.mixes.apply(ListEvent::FetchFailed(error));
            }
        }
    }

    /// The slow rails after the main refresh: the albums of the newest release years and the
    /// suggestion "Für Fans von …". A failure keeps what is shown; nothing here is an error for the
    /// page. Call it after [`refresh`](Self::refresh), with the same `online`.
    pub async fn refresh_discovery(
        &mut self,
        source: &dyn MusicSource,
        cache: &EntityCache,
        online: bool,
    ) {
        if !online {
            return;
        }
        let library = source.selected_library();
        if library != self.library {
            return;
        }
        let scope = scope_of(&source.account());
        let ticket = cache.ticket(&scope);
        let key = |base: &str| list_key(base, library.as_deref());
        let query = ListQuery {
            count: RELEASES_COUNT,
            ..ListQuery::new(AlbumSort::Year)
        };
        let (releases, similar) = join(source.albums(query), self.find_similar(source)).await;
        if source.selected_library() != library {
            return;
        }
        if let Ok(page) = releases {
            if write_list(cache, &ticket, &key(KEY_RELEASES), &page.items, None)
                == Err(CacheError::StaleTicket)
            {
                return;
            }
            self.releases = page.items;
        }
        if let Some(found) = similar {
            let stale = write_list(
                cache,
                &ticket,
                &key(KEY_SIMILAR_ARTIST),
                std::slice::from_ref(&found.artist),
                None,
            ) == Err(CacheError::StaleTicket)
                || write_list(cache, &ticket, &key(KEY_SIMILAR), &found.albums, None)
                    == Err(CacheError::StaleTicket);
            if stale {
                return;
            }
            self.similar = Some(found);
        }
    }

    /// Tries the most played artists one after the other until the server names similar artists
    /// whose albums the library holds.
    async fn find_similar(&self, source: &dyn MusicSource) -> Option<SimilarRail> {
        for (id, name) in self.top_artists(SIMILAR_SEEDS) {
            let Ok(similar) = source.similar_artists(&id, SIMILAR_ARTISTS).await else {
                continue;
            };
            let similar: Vec<Artist> = similar
                .into_iter()
                .filter(|a| a.id != id && !a.id.is_empty())
                .take(SIMILAR_ARTISTS)
                .collect();
            if similar.is_empty() {
                continue;
            }
            let details = join_all(similar.iter().map(|a| source.artist(&a.id))).await;
            let lists: Vec<Vec<Album>> = details
                .into_iter()
                .map(|d| d.map(|d| d.albums).unwrap_or_default())
                .collect();
            let albums = take_in_turns(lists, SIMILAR_ALBUMS);
            if albums.is_empty() {
                continue;
            }
            let mut artist = Artist::new(id, name);
            // The picture of the seed artist is not needed: the rail only names it.
            artist.image = None;
            return Some(SimilarRail { artist, albums });
        }
        None
    }

    /// The wait is over (12 s without an answer): placeholders become a failure, content stays.
    pub fn timeout_passed(&mut self) {
        self.watchdog.timeout_passed();
        self.recent.apply(ListEvent::TimedOut);
        self.added.apply(ListEvent::TimedOut);
        self.mixes.apply(ListEvent::TimedOut);
        self.most_played.apply(ListEvent::TimedOut);
        self.playlists.apply(ListEvent::TimedOut);
        self.random.apply(ListEvent::TimedOut);
        self.genres.apply(ListEvent::TimedOut);
    }

    /// "Erneut versuchen": the failure goes back to placeholders; the caller refreshes again.
    pub fn retry(&mut self) {
        self.watchdog.restart();
        self.recent.apply(ListEvent::Retry);
        self.added.apply(ListEvent::Retry);
        self.mixes.apply(ListEvent::Retry);
        self.most_played.apply(ListEvent::Retry);
        self.playlists.apply(ListEvent::Retry);
        self.random.apply(ListEvent::Retry);
        self.genres.apply(ListEvent::Retry);
    }

    // ------------------------------------------------------------------ derived rails

    fn recompute(&mut self) {
        self.recompute_recent();
        self.recompute_mixes();
        self.recompute_most_played();
        self.recompute_playlists();
    }

    /// "Oft gehört": the frequent albums the mixes also use.
    fn recompute_most_played(&mut self) {
        let Some(items) = self.frequent.clone() else {
            return;
        };
        let event = if self.frequent_from_server {
            ListEvent::Fetched { items, next: None }
        } else {
            ListEvent::Cached { items, next: None }
        };
        self.most_played.apply(event);
    }

    /// "Playlists": Lieblingssongs pinned first (unless the server said it has none), then the
    /// playlists.
    fn recompute_playlists(&mut self) {
        let Some(list) = &self.playlist_list else {
            return;
        };
        let pinned = (self.favourites != Some(0)).then_some(PlaylistTile::Favourites {
            count: self.favourites,
        });
        let items: Vec<PlaylistTile> = pinned
            .into_iter()
            .chain(list.iter().cloned().map(PlaylistTile::Playlist))
            .collect();
        let event = if self.playlists_from_server {
            ListEvent::Fetched { items, next: None }
        } else {
            ListEvent::Cached { items, next: None }
        };
        self.playlists.apply(event);
    }

    /// **Heard collections from the device list `own` and the server's `played` albums**
    /// ([`RecentlyHeard::COUNT`] at most, newest first), without a fill: read by the car browse
    /// tree.
    pub fn recent_of(own: &[CollectionRef], played: &[Album]) -> Vec<CollectionRef> {
        let kinds = kinds_of(&[played]);
        RecentlyHeard::heard(
            own,
            &refs_of(played),
            RecentlyHeard::COUNT,
            kind_lookup(&kinds),
        )
    }

    /// **The start grid: always eight albums and collections** ([`RecentlyHeard::grid`]): what
    /// was heard (the device list and the albums of the recently heard songs), filled up with the
    /// most played albums and then the recently added ones.
    pub fn grid_of(
        own: &[CollectionRef],
        played: &[Album],
        frequent: &[Album],
        added: &[Album],
    ) -> Vec<CollectionRef> {
        let kinds = kinds_of(&[played, frequent, added]);
        let fill: Vec<CollectionRef> = refs_of(frequent)
            .into_iter()
            .chain(refs_of(added))
            .collect();
        RecentlyHeard::grid(
            own,
            &refs_of(played),
            &fill,
            RecentlyHeard::COUNT,
            kind_lookup(&kinds),
        )
    }

    /// "Zuletzt gehört" from the device list and the server's albums.
    fn recompute_recent(&mut self) {
        let list = Self::grid_of(
            &self.own,
            self.played.as_deref().unwrap_or(&[]),
            self.frequent.as_deref().unwrap_or(&[]),
            self.added.items(),
        );
        let event = if self.played_from_server {
            ListEvent::Fetched {
                items: list,
                next: None,
            }
        } else {
            ListEvent::Cached {
                items: list,
                next: None,
            }
        };
        self.recent.apply(event);
    }

    /// "Sofortmix" from the played and the frequent albums.
    fn recompute_mixes(&mut self) {
        if self.played.is_none() && self.frequent.is_none() {
            return;
        }
        let albums: Vec<Album> = self
            .played
            .iter()
            .chain(self.frequent.iter())
            .flatten()
            .cloned()
            .collect();
        let items = MixSuggestions::standard(&albums);
        let event = if self.played_from_server || self.frequent_from_server {
            ListEvent::Fetched { items, next: None }
        } else {
            ListEvent::Cached { items, next: None }
        };
        self.mixes.apply(event);
    }
}

/// The albums as collection entries (their time is the album's last play).
fn refs_of(albums: &[Album]) -> Vec<CollectionRef> {
    albums
        .iter()
        .map(|a| CollectionRef::from_album(a, a.last_played))
        .collect()
}

/// What the release rule says about each album, by id.
fn kinds_of(lists: &[&[Album]]) -> HashMap<String, AlbumKind> {
    lists
        .iter()
        .flat_map(|l| l.iter())
        .map(|a| (a.id.clone(), release_kind(a, &[])))
        .collect()
}

/// The kind of an album entry from [`kinds_of`]; other collections have none.
fn kind_lookup(
    kinds: &HashMap<String, AlbumKind>,
) -> impl Fn(&CollectionRef) -> Option<AlbumKind> + '_ {
    |r| {
        (r.kind == CollectionKind::Album)
            .then(|| kinds.get(r.id.as_str()).copied())
            .flatten()
    }
}

/// One album from each list in turn, until `limit`; an album that is already there is skipped.
fn take_in_turns(lists: Vec<Vec<Album>>, limit: usize) -> Vec<Album> {
    let mut out: Vec<Album> = Vec::new();
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    for row in 0..longest {
        for list in &lists {
            if let Some(album) = list.get(row)
                && !out.iter().any(|a| a.id == album.id)
            {
                out.push(album.clone());
            }
        }
    }
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_state::Origin;
    use crate::mock::MockSource;
    use crate::model::{Album, AlbumKind, Genre, Playlist, SourceKind, Track};
    use crate::source::PlaylistDetail;
    use futures_executor::block_on;
    use swiftly_cache::CacheConfig;
    use swiftly_net::ErrorKind;

    const NOW: UnixMillis = 1_700_000_000_000;
    const DAY: UnixMillis = 86_400_000;

    fn account() -> AccountKey {
        AccountKey::new("https://music.example", "u1")
    }

    fn cache() -> EntityCache {
        EntityCache::in_memory(CacheConfig::default()).expect("cache")
    }

    fn mock(albums: Vec<Album>) -> MockSource {
        MockSource::new(SourceKind::Subsonic, account(), "paul").with_albums(albums)
    }

    fn album(id: &str, played: Option<UnixMillis>, added: Option<UnixMillis>) -> Album {
        Album {
            last_played: played,
            added,
            play_count: played.map(|_| 3),
            artist: Some(format!("Artist {id}")),
            artist_id: Some(format!("k{id}")),
            genres: vec!["Rock".into()],
            ..Album::new(id, format!("Album {id}"))
        }
    }

    fn ids<T>(state: &ListState<T>, id: impl Fn(&T) -> String) -> Vec<String> {
        state.items().iter().map(id).collect()
    }

    fn album_ids(state: &ListState<Album>) -> Vec<String> {
        ids(state, |a| a.id.clone())
    }

    fn ref_ids(state: &ListState<CollectionRef>) -> Vec<String> {
        ids(state, |r| r.id.clone())
    }

    fn refresh(home: &mut Home, source: &MockSource, cache: &EntityCache, online: bool) {
        block_on(home.refresh(source, cache, online));
    }

    fn server_error() -> MusicError {
        MusicError::Http { status: 500 }
    }

    #[test]
    fn nothing_yet_shows_placeholders() {
        let home = Home::new(Vec::new());
        assert_eq!(home.page(), HomePage::Loading);
        assert!(
            home.recent().is_loading() && home.added().is_loading() && home.mixes().is_loading()
        );
    }

    #[test]
    fn cached_first_then_refreshed() {
        let cache = cache();
        let old = mock(vec![album("a1", Some(NOW - 2 * DAY), Some(NOW - 9 * DAY))]);
        let mut first = Home::new(Vec::new());
        first.restore(&cache, &old);
        refresh(&mut first, &old, &cache, true);
        assert_eq!(album_ids(first.added()), ["a1"]);

        // A new start: the old answer is painted before the server is asked.
        let new = mock(vec![
            album("b1", Some(NOW - DAY), Some(NOW - DAY)),
            album("b2", None, Some(NOW - 3 * DAY)),
        ]);
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &new);
        assert_eq!(home.page(), HomePage::Content);
        assert_eq!(home.added().origin(), Some(Origin::Cache));
        assert_eq!(album_ids(home.added()), ["a1"]);
        assert_eq!(ref_ids(home.recent()), ["a1"]);
        assert!(
            new.calls().is_empty(),
            "the cache is read without a server call"
        );

        refresh(&mut home, &new, &cache, true);
        assert_eq!(home.added().origin(), Some(Origin::Server));
        assert_eq!(album_ids(home.added()), ["b1", "b2"]);
        // The played album first, the added one fills up behind it: two, so the columns are even.
        assert_eq!(ref_ids(home.recent()), ["b1", "b2"]);
    }

    #[test]
    fn a_failed_refresh_keeps_the_cached_content_and_three_failures_say_outdated() {
        let cache = cache();
        let good = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        let mut warm = Home::new(Vec::new());
        warm.restore(&cache, &good);
        refresh(&mut warm, &good, &cache, true);

        let broken = mock(Vec::new());
        broken.fail_with(Some(server_error()));
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &broken);
        let before = (album_ids(home.added()), ref_ids(home.recent()));
        refresh(&mut home, &broken, &cache, true);
        refresh(&mut home, &broken, &cache, true);
        assert_eq!(home.page(), HomePage::Content);
        assert!(!home.is_outdated(), "two failures are not yet outdated");
        refresh(&mut home, &broken, &cache, true);
        assert_eq!((album_ids(home.added()), ref_ids(home.recent())), before);
        assert_eq!(home.added().origin(), Some(Origin::Cache));
        assert!(home.is_outdated(), "three failed refreshes in a row");

        // The server is back: fresh content, the watchdog calms down.
        broken.fail_with(None);
        refresh(&mut home, &broken, &cache, true);
        assert_eq!(home.page(), HomePage::Empty);
        assert!(!home.is_outdated());
        assert_eq!(home.connection(), ConnectionState::Present);
    }

    #[test]
    fn offline_with_nothing_cached_says_so_and_with_cache_keeps_content() {
        let cache = cache();
        let source = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &source);
        refresh(&mut home, &source, &cache, false);
        assert_eq!(home.page(), HomePage::Offline);
        assert!(source.calls().is_empty(), "no call without network");

        refresh(&mut home, &source, &cache, true);
        assert_eq!(home.page(), HomePage::Content);
        refresh(&mut home, &source, &cache, false);
        assert_eq!(home.page(), HomePage::Content);
        assert_eq!(home.added().origin(), Some(Origin::Server));
    }

    #[test]
    fn a_network_error_is_offline_any_other_error_is_failed() {
        let cache = cache();
        let source = mock(Vec::new());
        source.fail_with(Some(MusicError::Net(ErrorKind::Network { code: -1009 })));
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert_eq!(home.page(), HomePage::Offline);

        let mut home = Home::new(Vec::new());
        source.fail_with(Some(server_error()));
        refresh(&mut home, &source, &cache, true);
        assert_eq!(
            home.page(),
            HomePage::Failed(Failure::Error(server_error()))
        );
        home.retry();
        assert_eq!(home.page(), HomePage::Loading);
    }

    #[test]
    fn an_empty_server_is_empty_not_failed() {
        let cache = cache();
        let source = mock(Vec::new());
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert_eq!(home.page(), HomePage::Empty);
        assert!(home.recent().is_empty_answer() && home.added().is_empty_answer());
    }

    #[test]
    fn placeholders_do_not_stand_forever() {
        let mut home = Home::new(Vec::new());
        home.timeout_passed();
        assert_eq!(home.page(), HomePage::Failed(Failure::TimedOut));
        assert_eq!(home.connection(), ConnectionState::Disturbed);
        home.retry();
        assert_eq!(home.page(), HomePage::Loading);
        assert_eq!(home.connection(), ConnectionState::Loading);

        // Content that is already there is not touched by the timeout.
        let cache = cache();
        let source = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        refresh(&mut home, &source, &cache, true);
        home.timeout_passed();
        assert_eq!(home.page(), HomePage::Content);
    }

    fn own(n: usize) -> Vec<CollectionRef> {
        (0..n)
            .map(|i| CollectionRef {
                time: Some(NOW - i as i64 * 1_000),
                ..CollectionRef::new(CollectionKind::Album, format!("own{i}"), format!("Own {i}"))
            })
            .collect()
    }

    #[test]
    fn recently_heard_shows_eight_of_the_device_list() {
        let cache = cache();
        let source = mock(vec![album("s1", Some(NOW - 5 * DAY), Some(NOW - DAY))]);
        let mut home = Home::new(own(40));
        // The device list paints at once, before any server call.
        assert_eq!(home.recent().items().len(), RecentlyHeard::COUNT);
        assert_eq!(home.recent().origin(), Some(Origin::Cache));
        refresh(&mut home, &source, &cache, true);
        assert_eq!(home.recent().items().len(), 8);
        assert_eq!(ref_ids(home.recent())[0], "own0");
        assert!(
            !ref_ids(home.recent()).contains(&"s1".to_owned()),
            "the device list wins"
        );
    }

    #[test]
    fn recently_heard_falls_back_to_the_server_and_leaves_singles_out() {
        let cache = cache();
        let mut single = album("single", Some(NOW - DAY), Some(NOW - DAY));
        single.kind = Some(AlbumKind::Single);
        let source = mock(vec![
            album("full", Some(NOW - 2 * DAY), Some(NOW - 2 * DAY)),
            single,
        ]);
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert_eq!(ref_ids(home.recent()), ["full"]);
        // The device list changes after a play: the rail follows without a network call.
        home.set_own(own(2));
        // The own entries first, the server's album behind them; three would leave the second
        // column short, so the last one is dropped.
        assert_eq!(ref_ids(home.recent()), ["own0", "own1"]);
    }

    #[test]
    fn the_grid_has_eight_newest_first_without_doubles_and_the_server_fills_up() {
        let cache = cache();
        let albums: Vec<Album> = (0..10)
            .map(|i| {
                album(
                    &format!("s{i}"),
                    Some(NOW - (i + 5) * DAY),
                    Some(NOW - 50 * DAY),
                )
            })
            .collect();
        let source = mock(albums);
        let mut own_list = vec![
            CollectionRef::new(CollectionKind::Playlist, "favourites", "Lieblingssongs"),
            CollectionRef::new(CollectionKind::Artist, "k1", "Artist 1"),
            // The same album as the server's s0, played more recently here.
            CollectionRef::new(CollectionKind::Album, "s0", "Album s0"),
        ];
        for (i, r) in own_list.iter_mut().enumerate() {
            r.time = Some(NOW - (i as i64) * 1000);
        }
        let mut home = Home::new(own_list);
        refresh(&mut home, &source, &cache, true);
        let ids = ref_ids(home.recent());
        assert_eq!(ids.len(), RecentlyHeard::COUNT);
        assert_eq!(
            &ids[..3],
            ["favourites", "k1", "s0"],
            "own entries first, newest first"
        );
        assert_eq!(
            &ids[3..],
            ["s1", "s2", "s3", "s4", "s5"],
            "the server fills the rest"
        );
        let unique: std::collections::HashSet<_> = home
            .recent()
            .items()
            .iter()
            .map(CollectionRef::key)
            .collect();
        assert_eq!(unique.len(), ids.len(), "no double");
    }

    #[test]
    fn playing_only_inside_favourites_still_fills_the_grid_with_albums() {
        let cache = cache();
        // Three albums with one heard song each, then never-played albums: a most played one,
        // some only added, and a single that must stay out.
        let mut albums = vec![
            album("h1", Some(NOW - 2 * DAY), Some(NOW - 90 * DAY)),
            album("h2", Some(NOW - 3 * DAY), Some(NOW - 91 * DAY)),
            album("h3", Some(NOW - 5 * DAY), Some(NOW - 92 * DAY)),
        ];
        let mut top = album("top", None, Some(NOW - 60 * DAY));
        top.play_count = Some(99);
        albums.push(top);
        let mut single = album("single", None, Some(NOW - DAY));
        single.kind = Some(AlbumKind::Single);
        single.play_count = Some(500);
        albums.push(single);
        for i in 0..6 {
            albums.push(album(&format!("n{i}"), None, Some(NOW - (10 + i) * DAY)));
        }
        let source = mock(albums);
        let favourites = CollectionRef {
            time: Some(NOW - DAY),
            ..CollectionRef::new(CollectionKind::Playlist, "favourites", "Lieblingssongs")
        };
        let mut home = Home::new(vec![favourites]);
        refresh(&mut home, &source, &cache, true);
        let ids = ref_ids(home.recent());
        assert_eq!(
            &ids[..4],
            ["favourites", "h1", "h2", "h3"],
            "the favourites and the albums of the single songs, by time"
        );
        assert_eq!(ids[4], "top", "then the most played");
        assert_eq!(ids.len(), RecentlyHeard::COUNT);
        assert!(!ids.contains(&"single".to_owned()), "never a single");
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "each once");
    }

    #[test]
    fn similar_artists_of_the_most_played_give_albums_and_new_releases_come_by_year() {
        let cache = cache();
        let mut old = album("old", None, Some(NOW - DAY));
        old.year = Some(1999);
        let mut new = album("new", None, Some(NOW - DAY));
        new.year = Some(2023);
        let mut fan = album("fan", None, Some(NOW - DAY));
        fan.artist_id = Some("kz".into());
        fan.play_count = Some(1);
        let mut top = album("top", Some(NOW - DAY), Some(NOW - DAY));
        top.play_count = Some(40);
        let source = mock(vec![old, new, fan, top])
            .with_artists(vec![Artist::new("ktop", "Top"), Artist::new("kz", "Zed")])
            .with_similar_artists("ktop", vec![Artist::new("kz", "Zed")]);
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        block_on(home.refresh_discovery(&source, &cache, true));
        assert_eq!(
            home.top_artists(2)[0].0,
            "ktop",
            "the most played artist leads"
        );
        let similar = home.similar().expect("rail");
        assert_eq!(similar.artist.name, "Artist top");
        assert_eq!(
            similar
                .albums
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["fan"]
        );
        assert_eq!(home.releases()[0].id, "new", "newest year first");
        // The cache paints both on the next start.
        let mut second = Home::new(Vec::new());
        second.restore(&cache, &source);
        assert_eq!(second.similar().map(|s| s.albums.len()), Some(1));
        assert_eq!(second.releases().len(), 4);
    }

    #[test]
    fn instant_mixes_come_from_played_and_frequent_albums() {
        let cache = cache();
        let source = mock(vec![
            album("a1", Some(NOW - DAY), Some(NOW - DAY)),
            album("a2", Some(NOW - 2 * DAY), Some(NOW - 2 * DAY)),
            album("a3", None, Some(NOW - 3 * DAY)),
        ]);
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert!(home.mixes().is_loaded());
        assert!(!home.mixes().items().is_empty());
        // Artist, genre, artist ...: the first mix is an artist's.
        assert!(home.mixes().items()[0].id().starts_with("k:"));
    }

    fn full_mock(albums: Vec<Album>) -> MockSource {
        let mut loved = Track::new("t1", "Song");
        loved.favourite = true;
        mock(albums)
            .with_tracks(vec![loved])
            .with_playlists(vec![
                PlaylistDetail::with_positions(Playlist::new("p1", "Morgens"), Vec::new()),
                PlaylistDetail::with_positions(Playlist::new("p2", "Laufen"), Vec::new()),
            ])
            .with_genres(vec![
                Genre {
                    name: "Rock".into(),
                    ..Genre::default()
                },
                Genre {
                    name: "Jazz".into(),
                    ..Genre::default()
                },
            ])
    }

    fn playlist_names(state: &ListState<PlaylistTile>) -> Vec<String> {
        ids(state, |tile| match tile {
            PlaylistTile::Favourites { .. } => "Lieblingssongs".to_owned(),
            PlaylistTile::Playlist(p) => p.name.clone(),
        })
    }

    #[test]
    fn the_new_rails_fill_and_lieblingssongs_comes_first() {
        let cache = cache();
        let source = full_mock(vec![
            album("a1", Some(NOW - DAY), Some(NOW - DAY)),
            album("a2", Some(NOW - 2 * DAY), Some(NOW - 2 * DAY)),
        ]);
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert_eq!(album_ids(home.most_played()), ["a1", "a2"]);
        assert_eq!(album_ids(home.random()), ["a1", "a2"]);
        assert_eq!(
            playlist_names(home.playlists()),
            ["Lieblingssongs", "Morgens", "Laufen"]
        );
        assert_eq!(
            home.playlists().items()[0],
            PlaylistTile::Favourites { count: Some(1) }
        );
        assert_eq!(
            ids(home.genres(), |g| g.name.clone()),
            ["Rock", "Jazz"],
            "the server's order"
        );
        assert_eq!(home.random().origin(), Some(Origin::Server));
    }

    #[test]
    fn the_new_rails_paint_from_the_cache_and_random_draws_again_on_refresh() {
        let cache = cache();
        let first = full_mock(vec![album("r1", None, None), album("r2", None, None)]);
        let mut warm = Home::new(Vec::new());
        refresh(&mut warm, &first, &cache, true);

        let second = full_mock(vec![album("r3", None, None)]);
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &second);
        assert!(second.calls().is_empty());
        assert_eq!(album_ids(home.random()), ["r1", "r2"], "the last set");
        assert_eq!(home.random().origin(), Some(Origin::Cache));
        assert_eq!(album_ids(home.most_played()), ["r1", "r2"]);
        assert_eq!(
            playlist_names(home.playlists()),
            ["Lieblingssongs", "Morgens", "Laufen"]
        );
        assert_eq!(home.genres().items().len(), 2);

        refresh(&mut home, &second, &cache, true);
        assert_eq!(album_ids(home.random()), ["r3"], "a new draw");
        assert_eq!(home.random().origin(), Some(Origin::Server));
    }

    #[test]
    fn one_failing_rail_does_not_block_the_others() {
        let cache = cache();
        let source = full_mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        for broken in ["genres", "playlists", "albums", "favourite_tracks"] {
            source.fail_call(broken, Some(server_error()));
            let mut home = Home::new(Vec::new());
            refresh(&mut home, &source, &cache, true);
            assert!(
                home.added().is_loaded() && home.recent().is_loaded() && home.mixes().is_loaded(),
                "{broken}: the old rails stand"
            );
            assert!(!home.is_outdated());
            match broken {
                "genres" => {
                    assert!(matches!(home.genres(), ListState::Failed(_)));
                    assert!(home.random().is_loaded() && home.playlists().is_loaded());
                }
                "playlists" => {
                    assert!(matches!(home.playlists(), ListState::Failed(_)));
                    assert!(home.genres().is_loaded() && home.random().is_loaded());
                }
                "albums" => {
                    assert!(matches!(home.random(), ListState::Failed(_)));
                    assert!(home.genres().is_loaded() && home.playlists().is_loaded());
                }
                _ => {
                    // Only the count is missing; the pinned tile stays.
                    assert_eq!(
                        home.playlists().items()[0],
                        PlaylistTile::Favourites { count: None }
                    );
                }
            }
            source.fail_call(broken, None);
        }
    }

    #[test]
    fn a_failing_rail_keeps_what_the_cache_painted() {
        let cache = cache();
        let source = full_mock(vec![album("a1", None, None)]);
        let mut warm = Home::new(Vec::new());
        refresh(&mut warm, &source, &cache, true);

        source.fail_call("genres", Some(server_error()));
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &source);
        refresh(&mut home, &source, &cache, true);
        assert_eq!(home.genres().items().len(), 2);
        assert_eq!(home.genres().origin(), Some(Origin::Cache));
    }

    #[test]
    fn empty_rails_are_empty_not_failed_and_no_favourites_drops_the_pin() {
        let cache = cache();
        let source = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        let mut home = Home::new(Vec::new());
        refresh(&mut home, &source, &cache, true);
        assert!(home.playlists().is_empty_answer(), "no playlists, no songs");
        assert!(home.genres().is_empty_answer());
        assert!(home.random().is_loaded());
    }

    #[test]
    fn the_chosen_library_is_part_of_the_cache() {
        let cache = cache();
        let source = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        source.select_library(Some("m1".into()));
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &source);
        refresh(&mut home, &source, &cache, true);

        source.select_library(Some("m2".into()));
        home.restore(&cache, &source);
        assert_eq!(
            home.page(),
            HomePage::Loading,
            "the other library's lists are not shown"
        );
        source.select_library(Some("m1".into()));
        home.restore(&cache, &source);
        assert_eq!(album_ids(home.added()), ["a1"]);
        assert_eq!(home.added().origin(), Some(Origin::Cache));
    }

    #[test]
    fn an_answer_that_arrives_after_another_library_was_chosen_is_kept_under_neither() {
        let cache = cache();
        let source = mock(vec![album("a1", Some(NOW - DAY), Some(NOW - DAY))]);
        source.select_library(Some("m1".into()));
        let mut home = Home::new(Vec::new());
        home.restore(&cache, &source);
        source.select_library_during("genres", "m2");
        refresh(&mut home, &source, &cache, true);
        assert_eq!(source.selected_library().as_deref(), Some("m2"));
        for id in ["m1", "m2"] {
            source.select_library(Some(id.into()));
            let mut fresh = Home::new(Vec::new());
            fresh.restore(&cache, &source);
            assert_eq!(fresh.page(), HomePage::Loading, "{id}");
        }
    }

    #[test]
    fn new_means_added_within_fourteen_days_and_never_heard() {
        let fresh = album("n", None, Some(NOW - 13 * DAY));
        let old = album("o", None, Some(NOW - 15 * DAY));
        let heard = album("h", Some(NOW - DAY), Some(NOW - DAY));
        assert!(Home::is_new(&fresh, NOW));
        assert!(!Home::is_new(&old, NOW));
        assert!(!Home::is_new(&heard, NOW));
    }
}
