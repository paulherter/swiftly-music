//! **`RailListVm`: the paged "Alle" list behind one rail of the start page.** The same tiles as the
//! rail ([`Tile`]), without its cut-off, in pages of [`PAGE`] where the server pages (the album
//! rails); playlists, genres, mixes and the random albums come in one piece.
//!
//! The same list also serves the "Alle" next to an artist's albums
//! ([`RailListVm::artist_albums`]): the artist's albums without singles, newest year first, in one
//! piece (the server gives an artist's albums whole).
//!
//! One enum for the screen ([`RailListScreen`]): loading, loaded (with its [`ListEnd`]), empty,
//! offline, error. A failed page keeps what is shown and its cursor; `RetryMore` asks for it again.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Locale, Translator};
use swiftly_music::home::Home;
use swiftly_music::list_state::{Paging, PagingEvent, is_connectivity};
use swiftly_music::model::{Album, Genre, Playlist};
use swiftly_music::release_kind::is_single;
use swiftly_music::source::{AlbumSort, FavouriteTarget, ListQuery, ServerFilter};
use swiftly_music::start_rules::{MixSuggestion, MixSuggestions};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::favourites::{NewerHearts, flip_album};
use crate::list_end::ListEnd;
use crate::network::{Comeback, keep_place};
use crate::rows::{Marks, songs_text};
use crate::sign_in_text::music_error_text;
use crate::start::{
    Badge, BadgeKind, RailKind, Tile, TileTarget, album_tile_of, genre_tile, mix_tile,
    playlist_tile,
};
use crate::view::Now;

/// Albums per page.
pub const PAGE: usize = 100;
/// The mixes of the "Alle" list: this many artist and genre mixes at most.
pub const MIXES: usize = 12;

/// Bits of the parts of [`RailListVm`].
pub mod rail_list_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The screen as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum RailListScreen {
    /// Placeholders.
    Loading,
    /// The tiles.
    Loaded {
        /// The tiles in the rail's order.
        tiles: Vec<Tile>,
        /// The end of the list: complete, more, a page on its way, or a page that failed.
        end: ListEnd,
    },
    /// The server has nothing.
    Empty {
        /// "Hier ist noch nichts".
        title: String,
    },
    /// No network.
    Offline {
        /// "Kein Netz".
        title: String,
        /// The button.
        retry_label: String,
    },
    /// The server did not answer.
    Failed {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The one part of [`RailListVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct RailListView {
    /// The rail's heading ("Zuletzt gehört" ...).
    pub title: String,
    /// The screen.
    pub screen: RailListScreen,
}

/// What the screen can ask of [`RailListVm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailListIntent {
    /// The page appears: loads the first page (once).
    Load,
    /// "Erneut versuchen".
    Retry,
    /// The list reached its end: the next page.
    LoadMore,
    /// "Erneut versuchen" at the list end: the page that failed, again.
    RetryMore,
}

enum Items {
    Albums(Vec<Album>),
    Playlists {
        favourites: Option<usize>,
        playlists: Vec<Playlist>,
    },
    Genres(Vec<Genre>),
    Mixes(Vec<MixSuggestion>),
}

impl Items {
    /// The hearts of an answer that are newer than it.
    fn take_hearts(&mut self, hearts: &NewerHearts) {
        match self {
            Self::Albums(albums) => hearts.onto_albums(albums),
            Self::Playlists { playlists, .. } => hearts.onto_playlists(playlists),
            Self::Genres(_) | Self::Mixes(_) => {}
        }
    }

    /// Flips one heart; whether it was here and changed.
    fn flip(&mut self, target: &FavouriteTarget, on: bool) -> bool {
        match (self, target) {
            (Self::Albums(albums), _) => flip_album(albums, target, on),
            (Self::Playlists { playlists, .. }, FavouriteTarget::Playlist(id)) => playlists
                .iter_mut()
                .find(|p| &p.id == id)
                .is_some_and(|p| std::mem::replace(&mut p.favourite, on) != on),
            _ => false,
        }
    }
}

enum Data {
    Loading,
    Loaded { items: Items, paging: Paging },
    Failed(MusicError),
}

struct Live {
    data: Data,
    loading: bool,
    /// The network came back while a request was on its way: ask again if that one fails.
    again: bool,
    run: u64,
    /// What lay on the device whole when the marks were last read ([`Marks::loaded`]).
    loaded: Option<u64>,
}

/// What the list shows.
#[derive(Clone, PartialEq, Eq)]
enum What {
    Rail(RailKind),
    ArtistAlbums(String),
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    what: What,
    translator: Translator,
    locale: String,
    now: Now,
    live: Mutex<Live>,
    comeback: Comeback,
    cell: Cell<RailListView>,
}

/// One "Alle" list's view model.
pub struct RailListVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for RailListVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl What {
    fn title(&self) -> &'static str {
        match self {
            Self::Rail(kind) => rail_title(kind),
            // l10n:keep (catalogue keys: the caller translates the title)
            Self::ArtistAlbums(_) => "Alben",
        }
    }
}

fn rail_title(kind: &RailKind) -> &'static str {
    match kind {
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Mixes => "Deine Mixe",
        RailKind::Recent => "Zuletzt gehört",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Added => "Zuletzt hinzugefügt",
        RailKind::Frequent => "Oft gehört",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Playlists => "Playlists",
        RailKind::Random => "Zufällige Alben",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Genres => "Genres",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::NewReleases => "Neu erschienen",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::FavouriteAlbums => "Lieblingsalben",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Unheard => "Noch nie gehört",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Rediscover => "Wiederentdecken",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Discover => "Mehr zum Entdecken",
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::AllAlbums => "Deine Alben",
        // The title of these rails names an artist, a decade or a genre; their pages have no
        // "Alle" list of their own (a genre rail's "Alle" is the genre page).
        // l10n:keep (catalogue keys: the caller translates the title)
        RailKind::Similar | RailKind::Decade { .. } | RailKind::GenreAlbums { .. } => "Alben",
    }
}

fn album_sort(kind: &RailKind) -> Option<AlbumSort> {
    match kind {
        RailKind::Recent | RailKind::Mixes => Some(AlbumSort::RecentlyPlayed),
        RailKind::Added | RailKind::AllAlbums | RailKind::FavouriteAlbums | RailKind::Unheard => {
            Some(AlbumSort::New)
        }
        RailKind::Frequent => Some(AlbumSort::MostPlayed),
        RailKind::Random | RailKind::Discover => Some(AlbumSort::Random),
        RailKind::NewReleases => Some(AlbumSort::Year),
        RailKind::Playlists
        | RailKind::Genres
        | RailKind::Similar
        | RailKind::Rediscover
        | RailKind::Decade { .. }
        | RailKind::GenreAlbums { .. } => None,
    }
}

/// The server-side filter of a rail's "Alle" list.
fn server_filter(kind: &RailKind) -> ServerFilter {
    ServerFilter {
        only_favourites: *kind == RailKind::FavouriteAlbums,
        only_unheard: *kind == RailKind::Unheard,
    }
}

/// The shown list after its first page came again.
fn renewed(old: Items, paging: Paging, new: Items, next: Option<usize>) -> (Items, Paging) {
    match (old, new) {
        (Items::Albums(old), Items::Albums(new)) => {
            let (albums, paging) = keep_place(&old, paging, new, next, |a| a.id.as_str());
            (Items::Albums(albums), paging)
        }
        // The number of favourites is a request of its own: a known one stays when that failed.
        (
            Items::Playlists {
                favourites: old, ..
            },
            Items::Playlists {
                favourites,
                playlists,
            },
        ) => (
            Items::Playlists {
                favourites: favourites.or(old),
                playlists,
            },
            Paging::from_next(next),
        ),
        (_, new) => (new, Paging::from_next(next)),
    }
}

/// One request for `kind`, from `offset`: the items and where the next page starts.
async fn fetch(
    source: &dyn MusicSource,
    what: &What,
    offset: usize,
) -> Result<(Items, Option<usize>), MusicError> {
    let kind = match what {
        What::Rail(kind) => kind.clone(),
        What::ArtistAlbums(id) => {
            let mut albums: Vec<Album> = source
                .artist(id)
                .await?
                .albums
                .into_iter()
                .filter(|a| !is_single(a))
                .collect();
            albums.sort_by_key(|a| std::cmp::Reverse(a.year.unwrap_or(i32::MIN)));
            return Ok((Items::Albums(albums), None));
        }
    };
    match kind {
        RailKind::Playlists => {
            let playlists = source.playlists().await?;
            let favourites = source.favourite_tracks().await.ok().map(|t| t.len());
            Ok((
                Items::Playlists {
                    favourites,
                    playlists,
                },
                None,
            ))
        }
        RailKind::Genres => Ok((Items::Genres(source.genres().await?), None)),
        // The rails derived from the loaded albums have no "Alle" list until the source contract can
        // filter by them.
        RailKind::Similar
        | RailKind::Rediscover
        | RailKind::Decade { .. }
        | RailKind::GenreAlbums { .. } => Ok((Items::Albums(Vec::new()), None)),
        _ => {
            let sort = album_sort(&kind).unwrap_or(AlbumSort::New);
            let page = source
                .albums(ListQuery {
                    offset,
                    count: PAGE,
                    filter: server_filter(&kind),
                    ..ListQuery::new(sort)
                })
                .await?;
            // A random list has no second page: the next one would repeat the first.
            let next = page
                .next_offset
                .filter(|_| !matches!(kind, RailKind::Random | RailKind::Discover));
            if kind == RailKind::Mixes {
                let mixes = MixSuggestions::build(&page.items, MIXES, MIXES);
                return Ok((Items::Mixes(mixes), None));
            }
            Ok((Items::Albums(page.items), next))
        }
    }
}

impl<T: HttpTransport + 'static> RailListVm<T> {
    /// The "Alle" list of `kind` on the core's active account. Send [`RailListIntent::Load`] when
    /// it appears.
    pub fn new(core: MusicCore<T>, locale: Locale, kind: RailKind, now: Now) -> Self {
        Self::build(core, locale, What::Rail(kind), now)
    }

    /// The "Alle" list of an artist's albums (singles stand on the artist's page only). Send
    /// [`RailListIntent::Load`] when it appears.
    pub fn artist_albums(
        core: MusicCore<T>,
        locale: Locale,
        artist_id: impl Into<String>,
        now: Now,
    ) -> Self {
        Self::build(core, locale, What::ArtistAlbums(artist_id.into()), now)
    }

    fn build(core: MusicCore<T>, locale: Locale, what: What, now: Now) -> Self {
        let source = core.active_source();
        let translator = Translator::new(locale.clone());
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                source,
                what: what.clone(),
                locale: locale.tag(),
                now,
                live: Mutex::new(Live {
                    data: Data::Loading,
                    loading: false,
                    again: false,
                    run: 0,
                    loaded: None,
                }),
                comeback: Comeback::default(),
                cell: Cell::new(RailListView {
                    title: translator.t(what.title()),
                    screen: RailListScreen::Loading,
                }),
                translator,
            }),
        };
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_library(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.library_chosen();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_collection_hearts(move |target, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.collection_heart(target, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_network(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.network_back();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.downloads_moved();
                true
            })
        });
        vm.rebuild();
        vm
    }

    /// A download moved: when something became whole or went, the marks of the tiles are read
    /// again. That reads the disk: not on the thread that reported it.
    fn downloads_moved(&self) {
        let loaded = Marks::of(&self.shell.core).loaded();
        {
            let mut live = self.live();
            if !matches!(live.data, Data::Loaded { .. })
                || live.loaded.replace(loaded) == Some(loaded)
            {
                return;
            }
        }
        let me = self.clone();
        let spawner = Arc::clone(&self.shell.core.inner().host.spawner);
        spawner.spawn(Box::pin(async move { me.rebuild() }));
    }

    /// Another music library was chosen: the list starts over, its cursor belongs to the old one.
    fn library_chosen(&self) {
        {
            let mut live = self.live();
            if !live.loading && matches!(live.data, Data::Loading) {
                return;
            }
            live.run += 1;
            live.loading = false;
            live.data = Data::Loading;
        }
        self.load(false);
    }

    /// The heart of an album or playlist changed on some screen. The tiles are built off the thread
    /// that reported it: their marks are read from the disk.
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        let changed = match &mut self.live().data {
            Data::Loaded { items, .. } => items.flip(target, on),
            _ => false,
        };
        if changed {
            let me = self.clone();
            let spawner = Arc::clone(&self.shell.core.inner().host.spawner);
            spawner.spawn(Box::pin(async move { me.rebuild() }));
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<RailListView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`. While somebody waits here the page counts as
    /// looked at: it follows the network's return.
    pub fn changed(&self, seen: u64) -> Changed {
        let changed = self.shell.cell.changed(seen);
        self.catch_up();
        changed
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: RailListIntent) {
        match intent {
            RailListIntent::Load => self.load(false),
            RailListIntent::Retry => self.load(true),
            RailListIntent::LoadMore => self.load_more(false),
            RailListIntent::RetryMore => self.load_more(true),
        }
    }

    fn load(&self, retry: bool) {
        let run = {
            let mut live = self.live();
            let wanted = match live.data {
                Data::Loading => !live.loading,
                Data::Failed(_) => retry,
                Data::Loaded { .. } => false,
            };
            if !wanted {
                return;
            }
            live.loading = true;
            live.again = false;
            live.run += 1;
            live.data = Data::Loading;
            live.run
        };
        self.rebuild();
        self.ask(run);
    }

    /// The network is back: asks again now when somebody looks at the page, else once somebody does.
    fn network_back(&self) {
        self.shell.comeback.note();
        self.catch_up();
    }

    /// Asks again if the page is behind and somebody looks at it.
    fn catch_up(&self) {
        if self.shell.cell.watched() && self.shell.comeback.take(&self.shell.core) {
            self.ask_again();
        }
    }

    /// The first page again. What is shown stays until the answer is there.
    fn ask_again(&self) {
        let run = {
            let mut live = self.live();
            if live.loading {
                live.again = true;
                return;
            }
            match &live.data {
                Data::Loaded { .. } => {
                    // Every answer is another throw of the dice, no news.
                    if matches!(
                        self.shell.what,
                        What::Rail(RailKind::Random | RailKind::Discover)
                    ) {
                        return;
                    }
                    live.loading = true;
                    live.again = false;
                    Some(live.run)
                }
                Data::Failed(error) if is_connectivity(error) => None,
                Data::Loading | Data::Failed(_) => return,
            }
        };
        match run {
            Some(run) => self.ask(run),
            None => self.load(true),
        }
    }

    /// Asks the server for the first page.
    fn ask(&self, run: u64) {
        let since = self.shell.core.heart_moment();
        let Some(source) = self.shell.source.clone() else {
            self.first_page(run, since, Err(MusicError::NotSignedIn));
            return;
        };
        let me = self.clone();
        let what = self.shell.what.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = fetch(&*source, &what, 0).await;
                me.first_page(run, since, result);
            }));
    }

    /// `since`: when the request left ([`MusicCore::heart_moment`]).
    fn first_page(&self, run: u64, since: u64, result: Result<(Items, Option<usize>), MusicError>) {
        if let Some(source) = &self.shell.source {
            self.shell.core.login_seen(source, result.as_ref().err());
        }
        let again = {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            live.loading = false;
            let again = live.again && result.is_err();
            match result {
                Ok((mut items, next)) => {
                    items.take_hearts(&self.shell.core.hearts_since(since));
                    live.data = match std::mem::replace(&mut live.data, Data::Loading) {
                        Data::Loaded { items: old, paging } => {
                            let (items, paging) = renewed(old, paging, items, next);
                            Data::Loaded { items, paging }
                        }
                        Data::Loading | Data::Failed(_) => Data::Loaded {
                            items,
                            paging: Paging::from_next(next),
                        },
                    };
                }
                // What the server said before stays.
                Err(_) if matches!(live.data, Data::Loaded { .. }) => {}
                Err(error) => live.data = Data::Failed(error),
            }
            again
        };
        if again {
            self.network_back();
        }
        self.rebuild();
    }

    /// The next page; `retry` first re-arms a page that failed (the same cursor).
    fn load_more(&self, retry: bool) {
        let (run, offset) = {
            let mut live = self.live();
            let run = live.run;
            let Data::Loaded { paging, .. } = &mut live.data else {
                return;
            };
            if retry {
                *paging = paging.reduce(PagingEvent::Retry);
            }
            let Some(offset) = paging.next() else {
                return;
            };
            *paging = paging.reduce(PagingEvent::Requested);
            (run, offset)
        };
        self.rebuild();
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let me = self.clone();
        let what = self.shell.what.clone();
        let since = self.shell.core.heart_moment();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = fetch(&*source, &what, offset).await;
                {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    if let Data::Loaded { items, paging } = &mut live.data {
                        match (result, items) {
                            (Ok((Items::Albums(mut more), after)), Items::Albums(have)) => {
                                me.shell.core.hearts_since(since).onto_albums(&mut more);
                                for album in more {
                                    if !have.iter().any(|a| a.id == album.id) {
                                        have.push(album);
                                    }
                                }
                                *paging = paging.reduce(PagingEvent::Arrived { next: after });
                            }
                            // A failed page keeps the list and its cursor; the end offers a retry.
                            (Err(_), _) => *paging = paging.reduce(PagingEvent::Failed),
                            // Only album lists page; anything else ends the list.
                            _ => *paging = Paging::Complete,
                        }
                    }
                }
                me.rebuild();
            }));
    }

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> RailListView {
    let tr = &shell.translator;
    let retry_label = tr.t("Erneut versuchen");
    let screen = match (&live.data, &shell.source) {
        (Data::Loading, _) | (Data::Loaded { .. }, None) => RailListScreen::Loading,
        (Data::Failed(error), _) if is_connectivity(error) => RailListScreen::Offline {
            title: tr.t("Kein Netz"),
            retry_label,
        },
        (Data::Failed(error), _) => RailListScreen::Failed {
            message: music_error_text(tr, error),
            retry_label,
        },
        (Data::Loaded { items, paging }, Some(source)) => {
            let mut tiles = tiles_of(shell, &**source, items);
            let complete = shell
                .core
                .active_store()
                .map(|s| crate::library_page::downloaded_of(&s.load_offline(None)).complete)
                .unwrap_or_default();
            crate::start::mark_downloaded(&mut tiles, &complete);
            if tiles.is_empty() {
                RailListScreen::Empty {
                    title: tr.t("Hier ist noch nichts"),
                }
            } else {
                RailListScreen::Loaded {
                    tiles,
                    end: ListEnd::of(tr, *paging),
                }
            }
        }
    };
    RailListView {
        title: tr.t(shell.what.title()),
        screen,
    }
}

fn tiles_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    source: &dyn MusicSource,
    items: &Items,
) -> Vec<Tile> {
    let tr = &shell.translator;
    let locale = shell.locale.as_str();
    match items {
        Items::Albums(albums) => {
            let now = (shell.now)();
            albums
                .iter()
                .map(|a| {
                    let badge = (shell.what == What::Rail(RailKind::Added) && Home::is_new(a, now))
                        .then(|| Badge {
                            kind: BadgeKind::New,
                            text: tr.t("NEU"),
                        });
                    let mut tile = album_tile_of(source, locale, a, badge);
                    if matches!(shell.what, What::ArtistAlbums(_)) {
                        // On an artist's own list the artist is known: the year is the news.
                        tile.line = a.year.map(|y| y.to_string());
                    }
                    tile
                })
                .collect()
        }
        Items::Playlists {
            favourites,
            playlists,
        } => {
            let songs = |n: Option<usize>| n.map(|n| songs_text(tr, n));
            let mut tiles = vec![Tile {
                id: "favourites".to_owned(),
                target: TileTarget::Favourites,
                title: tr.t("Lieblingssongs"),
                line: songs(*favourites),
                images: None,
                mosaic: Vec::new(),
                badge: None,
                tint_key: None,
                track_count: None,
                downloaded: false,
                artist_id: None,
                favourite: None,
            }];
            tiles.extend(playlists.iter().map(|p| playlist_tile(p, source, &songs)));
            tiles
        }
        Items::Genres(genres) => genres.iter().map(|g| genre_tile(g, source, tr)).collect(),
        Items::Mixes(mixes) => mixes.iter().map(|m| mix_tile(m, source, tr)).collect(),
    }
}
