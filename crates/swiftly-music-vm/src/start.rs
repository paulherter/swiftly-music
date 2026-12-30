//! **`StartVm`: the start page of the music app** over [`swiftly_music::home::Home`].
//!
//! Two parts, like the other view models: `rails` (what the page shows, in page order) and
//! `status` (one enum for the page as a whole). The first frame comes from what the device
//! remembers (the entity cache and the recent list), then the server is asked; what is shown stays
//! when a refresh fails.
//!
//! The page starts with the **grid** ([`StartGridItem`]s): up to eight compact items of what was started
//! last (albums, playlists with Lieblingssongs, artists, mixes), newest first. Then the rails, in
//! page order: Neu erschienen, Für Fans von <Artist>, Zuletzt hinzugefügt (with the NEU badge), Oft
//! gehört, Deine Mixe (2 x 2 mosaic cards), Playlists (Lieblingssongs first), then the rails
//! derived from the albums already loaded (Wiederentdecken, Lieblingsalben, Noch nie gehört, Aus
//! den <Jahrzehnt>er Jahren), Zufällige Alben, <Genre>-Alben, Genres.
//!
//! **Small libraries** (under [`SMALL_LIBRARY_ALBUMS`] albums): one rail "Deine Alben" holds every
//! album, next to the rails that are not albums (mixes, playlists, genres); no rule below cuts
//! anything there.
//!
//! **Never empty, never cluttered**: [`shape_rails`] keeps a rail only with
//! [`RAIL_MIN_TILES`] tiles or more, lets an album stand in at most [`ALBUM_MAX_RAILS`] rails (the
//! grid does not count), shows at most [`MAX_RAILS`] rails (the derived fillers go first), and
//! splits the random albums in two rails when the page would otherwise have fewer than
//! [`MIN_RAILS`]. A rail that has nothing to show (empty answer, failed with nothing cached, still
//! loading, no data for it) is left out; the page-wide placeholders and hints are the `status`.
//!
//! The view model owns no clock and no network: effects run on the host's [`Spawner`], time comes
//! from [`Now`], connectivity from [`StartIntent::SetOnline`].
// l10n:key-fns push_text*

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::MusicSource;
use swiftly_music::artist_names;
use swiftly_music::home::{Home, HomePage, PlaylistTile};
use swiftly_music::list_state::Failure;
use swiftly_music::model::{
    Album, CollectionKind, CollectionRef, Genre, ImageRef, Playlist, UnixMillis,
};
use swiftly_music::offline::FAVOURITES_ID;
use swiftly_music::source::FavouriteTarget;
use swiftly_music::start_rules::{MixSuggestion, MixSuggestionTarget, MixSuggestions};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::{Bell, Changed};

use crate::core::MusicCore;
use crate::outside::{OutsideItem, OutsideNewReleases};
use crate::play::is_passing_mix;
use crate::rows::{Marks, songs_text};
use crate::sign_in_text::music_error_text;
use crate::view::{ImageUrls, Now, tint_key};

/// Bits of the parts of [`StartVm`] (the `parts` mask of a change).
pub mod start_part {
    /// The rails.
    pub const RAILS: u32 = 1;
    /// The page-wide status.
    pub const STATUS: u32 = 2;
}

/// How many of the most played artists are asked for new releases outside the library.
const RELEASE_ARTISTS: usize = 6;
/// How many tiles "Neu erschienen" shows at most.
const RELEASES_SHOWN: usize = 12;
/// A rail with fewer tiles looks empty on the page.
pub const RAIL_MIN_TILES: usize = 3;
/// More rails than this look cluttered: the derived fillers go first.
pub const MAX_RAILS: usize = 8;
/// Fewer rails than this look empty: the random albums are then split in two rails.
pub const MIN_RAILS: usize = 3;
/// An album stands in at most this many rails; the grid does not count.
pub const ALBUM_MAX_RAILS: usize = 2;
/// A library with fewer albums shows them all in one rail; the rules above apply from here on.
pub const SMALL_LIBRARY_ALBUMS: usize = 12;
/// How many tiles a rail derived from the loaded albums shows at most.
const DERIVED_SHOWN: usize = 12;
/// How many mix cards "Deine Mixe" shows at most, and how many artist and genre mixes are built
/// from the loaded albums when the heard ones give fewer than [`RAIL_MIN_TILES`].
const MIXES_SHOWN: usize = 6;
const MIXES_PER_KIND: usize = 3;
/// "Wiederentdecken": heard, but not within this many days.
const REDISCOVER_DAYS: i64 = 60;
/// How many decade rails and how many genre rails at most.
const DERIVED_GROUP_RAILS: usize = 2;
const DAY_MILLIS: i64 = 86_400_000;

const RAILS_INDEX: usize = 0;
const STATUS_INDEX: usize = 1;

/// Which rail.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RailKind {
    /// Deine Mixe: cards with a 2x2 mosaic, under Oft gehört. From the heard and
    /// frequent albums; a library without that history gets them from the loaded albums.
    Mixes,
    /// Zuletzt gehört. No longer a rail of the start page (it is the grid); the "see all" list of
    /// it still exists.
    Recent,
    /// Neu erschienen: new releases of the library's artists (what a Swiftly Engine knows of them,
    /// else the library's newest albums).
    NewReleases,
    /// Für Fans von <Artist>: albums of artists similar to one of the most played.
    Similar,
    /// Zuletzt hinzugefügt.
    Added,
    /// Oft gehört.
    Frequent,
    /// Playlists, Lieblingssongs first.
    Playlists,
    /// Zufällige Alben.
    Random,
    /// Genres.
    Genres,
    /// Wiederentdecken: heard albums whose last play is [`REDISCOVER_DAYS`] or more ago, the most
    /// played first. Derived from the loaded albums; no request of its own.
    Rediscover,
    /// Lieblingsalben: the albums marked as favourite among the loaded ones.
    FavouriteAlbums,
    /// Noch nie gehört: albums with a play count of zero (only where the server counts plays at all).
    Unheard,
    /// Aus den <from>er Jahren: albums of one decade among the loaded ones (`from` is 1990 for the 90s).
    Decade {
        /// The first year of the decade.
        from: i32,
    },
    /// <name>-Alben: albums of one genre among the loaded ones.
    GenreAlbums {
        /// The genre as the server names it.
        name: String,
    },
    /// Mehr zum Entdecken: the second half of the random albums, only when the page would
    /// otherwise show fewer than [`MIN_RAILS`] rails.
    Discover,
    /// Deine Alben: every album of a library under [`SMALL_LIBRARY_ALBUMS`], newest first (the
    /// only album rail of such a page).
    AllAlbums,
}

/// What a tap on a tile opens or starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileTarget {
    /// An album, artist, playlist or audiobook.
    Collection(CollectionRef),
    /// The favourite songs.
    Favourites,
    /// A genre.
    Genre(String),
    /// An instant mix for an artist or a genre.
    Mix(MixSuggestionTarget),
    /// Something outside the library (a new release): the page of that key (`album:<mbid>`),
    /// or the library item when its state says so.
    Outside(String),
}

/// What a badge says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    /// Added within 14 days and never heard.
    New,
}

/// A badge on a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    /// What it means.
    pub kind: BadgeKind,
    /// The word on it, in the user's language.
    pub text: String,
}

/// What a grid item is (the host picks the placeholder and the corner of the picture by it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GridKind {
    /// An album.
    Album,
    /// An artist (also what an artist mix and "Mischen" on an artist page remember).
    Artist,
    /// A playlist of the server.
    Playlist,
    /// The favourite songs (Lieblingssongs); no picture, the host draws its own.
    Favourites,
    /// A genre mix (what a started genre or instant mix remembers).
    Mix,
}

/// One item of the grid on top of the start page: compact, a picture and one line.
#[derive(Debug, Clone, PartialEq)]
pub struct StartGridItem {
    /// Stable (`album:<id>`, `playlist:favourites` ...); the grid never holds an id twice.
    pub id: String,
    /// What a tap opens (the page of it, not "play").
    pub target: TileTarget,
    /// What it is.
    pub kind: GridKind,
    /// The title.
    pub title: String,
    /// The second line, for a page with room for one: the artists of an album, else what it is
    /// ("Künstler", "12 Songs", "Genre-Mix"). `None` when nothing is known.
    pub line: Option<String>,
    /// The picture at every tier; `None` without one (the host draws a placeholder by `kind`).
    pub image: Option<ImageUrls>,
    /// The key of the cover tint (see [`Tile::tint_key`]).
    pub tint_key: Option<String>,
    /// For an album: how many tracks it has, if known (the host plays a one-track album on a
    /// tap instead of opening its page). `None` on every other kind and when the server did not say.
    pub track_count: Option<u32>,
    /// For an album: its (first) artist, if known (the host's "Zum Künstler"); `None` on every
    /// other kind.
    pub artist_id: Option<String>,
    /// The album, playlist or artist has a heart. `None` where nothing said so yet, where the
    /// server knows no such hearts, and on the favourites, mixes and audiobooks.
    pub favourite: Option<bool>,
}

/// One tile of a rail.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// Stable within the page (`album:<id>`, `mix:k:<id>`, `favourites` ...); a rail never holds
    /// the same id twice.
    pub id: String,
    /// What a tap does.
    pub target: TileTarget,
    /// The first line.
    pub title: String,
    /// The second line (artist, number of songs ...), if there is one.
    pub line: Option<String>,
    /// The picture at every tier; `None` without a picture (the host draws a placeholder).
    pub images: Option<ImageUrls>,
    /// The four pictures of a mix card, row by row; empty on every other tile.
    pub mosaic: Vec<ImageUrls>,
    /// The badge, if any.
    pub badge: Option<Badge>,
    /// The key of the cover tint of this tile: the host feeds the decoded picture to
    /// [`MusicCore::cover_seen`] under it and reads [`MusicCore::tint`]. For a mix: its lead cover.
    pub tint_key: Option<String>,
    /// For an album: how many tracks it has, if known (a one-track album is a single the host
    /// plays on a tap). `None` on every other tile and when the server did not say.
    pub track_count: Option<u32>,
    /// The album or playlist is on this device whole (the small filled mark, like a library row);
    /// `false` on every other tile.
    pub downloaded: bool,
    /// For an album: its (first) artist, if the server says (the host's "Zum Künstler"); `None` on
    /// every other tile.
    pub artist_id: Option<String>,
    /// The album or playlist has a heart; `None` on every other tile and where the server knows no
    /// hearts for playlists.
    pub favourite: Option<bool>,
}

/// Marks the collection tiles whose key is in `complete` (the entries on the device whole).
pub(crate) fn mark_downloaded(tiles: &mut [Tile], complete: &std::collections::HashSet<String>) {
    for tile in tiles {
        if let TileTarget::Collection(reference) = &tile.target {
            tile.downloaded = complete.contains(&reference.key());
        }
    }
}

/// One rail.
#[derive(Debug, Clone, PartialEq)]
pub struct Rail {
    /// Which rail.
    pub kind: RailKind,
    /// The heading, in the user's language.
    pub title: String,
    /// At least one tile.
    pub tiles: Vec<Tile>,
}

/// The `rails` part.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RailsPart {
    /// The grid on top: up to eight items, newest first; empty when nothing was started yet and
    /// the server has no history.
    pub grid: Vec<StartGridItem>,
    /// In page order, without the rails that show nothing.
    pub rails: Vec<Rail>,
    /// Why the page shows only what was remembered, in words: the last refresh got no answer. `None`
    /// while the first refresh runs, with a refused sign-in, and as soon as the server answers or
    /// the network is back.
    pub outage: Option<String>,
}

/// The `status` part: the page as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartStatus {
    /// Nobody is signed in.
    SignedOut,
    /// Placeholders.
    Loading,
    /// At least one rail shows something.
    Content {
        /// A refresh is running.
        refreshing: bool,
        /// The last refreshes failed three times in a row: the page may hint that it is old.
        outdated: bool,
    },
    /// The server has nothing.
    Empty {
        /// "Hier ist noch nichts".
        title: String,
        /// The line under it.
        hint: String,
    },
    /// No network and nothing cached.
    Offline {
        /// "Kein Netz".
        title: String,
        /// The button.
        retry_label: String,
        /// "Geladene Musik": the second button, which opens the downloaded music; `None` when nothing is on the device.
        downloaded_label: Option<String>,
    },
    /// The server did not answer and nothing is cached.
    Failed {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// What the screen can ask of [`StartVm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartIntent {
    /// The page appears, or the account changed (the host sends it when
    /// [`core_part::ACCOUNTS`](crate::core_part::ACCOUNTS) rings): binds to the active account,
    /// paints from the device, then refreshes. A page that is bound to the active account only
    /// refreshes.
    Load,
    /// Pull to refresh, or the app came back to the foreground
    /// ([`FOREGROUND_REFRESH_SECS`](swiftly_music::home::FOREGROUND_REFRESH_SECS) later).
    Refresh,
    /// "Erneut versuchen": failures go back to placeholders and the server is asked again.
    Retry,
    /// The device's network state. Without network nothing is asked; coming back refreshes.
    SetOnline(bool),
    /// 12 s passed without an answer: placeholders become a failure, content stays.
    TimeoutPassed,
    /// Something was played: the recent rail follows the device list without a request.
    RecentChanged,
    /// The requests of a Swiftly Engine became available or went away, or something came into the
    /// library: the new releases are read again.
    OutsideChanged,
}

/// What the server said about an entry of the grid that no rail brings along.
#[derive(Clone)]
struct GridFacts {
    artist_id: Option<String>,
    favourite: Option<bool>,
}

/// What a grid entry's heart is about; `None` on what has none.
fn heart_target(entry: &CollectionRef) -> Option<FavouriteTarget> {
    let id = entry.id.clone();
    match entry.kind {
        CollectionKind::Album => Some(FavouriteTarget::Album(id)),
        CollectionKind::Artist => Some(FavouriteTarget::Artist(id)),
        CollectionKind::Playlist | CollectionKind::Audiobook => None,
    }
}

struct Live {
    home: Home,
    /// By [`CollectionRef::key`]; kept until another account is shown.
    facts: HashMap<String, GridFacts>,
    source: Option<Arc<dyn MusicSource>>,
    /// Moves with every bind; the result of a refresh carries the run it belongs to.
    run: u64,
    online: bool,
    refreshing: bool,
    rails: Arc<RailsPart>,
    status: Arc<StartStatus>,
    /// Where new releases of the library's artists come from; none = only from the library.
    releases_source: Option<Arc<dyn OutsideNewReleases>>,
    /// Their last read.
    outside_releases: Vec<OutsideItem>,
    /// What lay on the device whole when the marks were last read ([`Marks::loaded`]).
    loaded: Option<u64>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    locale: String,
    now: Now,
    live: Mutex<Live>,
    bell: Arc<Bell>,
}

/// The start page's view model: `send(intent)`, the parts `rails()` and `status()`, `version()` and
/// `changed(seen)`.
pub struct StartVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for StartVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> StartVm<T> {
    /// A page that has not loaded; texts in `locale`. Send [`StartIntent::Load`] when it appears.
    pub fn new(core: MusicCore<T>, locale: Locale, now: Now) -> Self {
        let live = Live {
            home: Home::new(Vec::new()),
            facts: HashMap::new(),
            source: None,
            run: 0,
            online: true,
            refreshing: false,
            releases_source: None,
            outside_releases: Vec::new(),
            loaded: None,
            rails: Arc::new(RailsPart::default()),
            status: Arc::new(if core.active_source().is_some() {
                StartStatus::Loading
            } else {
                StartStatus::SignedOut
            }),
        };
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                locale: locale.tag(),
                translator: Translator::new(locale),
                now,
                live: Mutex::new(live),
                bell: Bell::new(),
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
        vm.shell.core.listen_recent(move || {
            weak.upgrade().is_some_and(|shell| {
                let me = Self { shell };
                // The list is read from the disk: not inside the tap that plays.
                let spawner = Arc::clone(&me.shell.core.inner().host.spawner);
                spawner.spawn(Box::pin(async move { me.send(StartIntent::RecentChanged) }));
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
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.downloads_moved();
                true
            })
        });
        vm
    }

    /// A download moved: when something became whole or went, the marks of the tiles are read
    /// again. That reads the disk: not on the thread that reported it.
    fn downloads_moved(&self) {
        let loaded = Marks::of(&self.shell.core).loaded();
        {
            let mut live = self.live();
            if live.source.is_none() || live.loaded.replace(loaded) == Some(loaded) {
                return;
            }
        }
        let me = self.clone();
        let spawner = Arc::clone(&self.shell.core.inner().host.spawner);
        spawner.spawn(Box::pin(async move { me.publish() }));
    }

    /// The heart of an album, artist or playlist changed on some screen. The page is built off the
    /// thread that reported it: it reads the disk.
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        let changed = {
            let mut live = self.live();
            let rails = live
                .home
                .set_hearts(|other, shown| if other == target { on } else { shown });
            let key = match target {
                FavouriteTarget::Album(id) => format!("album:{id}"),
                FavouriteTarget::Artist(id) => format!("artist:{id}"),
                FavouriteTarget::Playlist(_) | FavouriteTarget::Track(_) => String::new(),
            };
            let grid = live
                .facts
                .get_mut(&key)
                .and_then(|facts| facts.favourite.as_mut())
                .is_some_and(|shown| std::mem::replace(shown, on) != on);
            rails || grid
        };
        if changed {
            let me = self.clone();
            let spawner = Arc::clone(&self.shell.core.inner().host.spawner);
            spawner.spawn(Box::pin(async move { me.publish() }));
        }
    }

    /// The remembered rails take the hearts chosen since the account became active.
    fn keep_hearts(&self, home: &mut Home, since: u64) {
        let hearts = self.shell.core.hearts_since(since);
        home.set_hearts(|target, shown| hearts.of(target, shown));
    }

    /// Another music library was chosen: its remembered rails (or placeholders) are on screen at
    /// once, then the server is asked. The answer of a running refresh is dropped.
    fn library_chosen(&self) {
        {
            let mut live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            live.run += 1;
            live.refreshing = false;
            live.home.restore(&self.shell.core.entity_cache(), &*source);
            self.keep_hearts(&mut live.home, 0);
        }
        self.publish();
        self.refresh();
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows, in page order.
    pub fn rails(&self) -> Arc<RailsPart> {
        Arc::clone(&self.live().rails)
    }

    /// The page as a whole.
    pub fn status(&self) -> Arc<StartStatus> {
        Arc::clone(&self.live().status)
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the view model is newer than `seen`; the answer names the parts
    /// ([`start_part`]) that changed.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.bell.changed(seen)
    }

    /// Plugs in the new releases of the library's artists; send [`StartIntent::OutsideChanged`] when
    /// they become available.
    pub fn set_outside_new_releases(&self, source: Arc<dyn OutsideNewReleases>) {
        self.live().releases_source = Some(source);
    }

    /// Reads the new releases again, then rebuilds the rails.
    fn refresh_outside(&self) {
        let (source, artists, run) = {
            let live = self.live();
            (
                live.releases_source.clone(),
                live.home.top_artists(RELEASE_ARTISTS),
                live.run,
            )
        };
        let Some(source) = source else { return };
        let since = year_of((self.shell.now)()) - 1;
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let releases = source.new_releases(artists, since).await;
                {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    live.outside_releases = releases;
                }
                me.publish();
            }));
    }

    /// An intent from the screen. Never blocks: requests run on the host's spawner.
    pub fn send(&self, intent: StartIntent) {
        match intent {
            StartIntent::OutsideChanged => self.refresh_outside(),
            StartIntent::Load | StartIntent::Refresh => {
                if !self.bind_if_needed() {
                    self.refresh();
                }
                self.check_library();
            }
            StartIntent::Retry => {
                self.check_library();
                if self.bind_if_needed() {
                    return;
                }
                self.live().home.retry();
                self.publish();
                self.refresh();
            }
            StartIntent::SetOnline(online) => {
                let came_back = {
                    let mut live = self.live();
                    let back = online && !live.online;
                    live.online = online;
                    if back {
                        live.home.reachable_again();
                    }
                    back
                };
                if came_back {
                    self.publish();
                    self.refresh();
                    self.check_library();
                }
                // The start page lives as long as the app: the open pages learn it from here.
                self.shell.core.network_seen(online);
            }
            StartIntent::TimeoutPassed => {
                self.live().home.timeout_passed();
                self.publish();
            }
            StartIntent::RecentChanged => {
                {
                    let mut live = self.live();
                    // Read under the lock: of two quick plays the later answer stays.
                    let own = self.own_list();
                    live.home.set_own(own);
                }
                self.publish();
            }
        }
    }

    /// The chosen music library may be gone on the server: this page would stay empty.
    fn check_library(&self) {
        if !self.live().online {
            return;
        }
        if let Some(source) = self.shell.core.active_source() {
            self.shell.core.check_library(&source);
        }
    }

    /// Whether a song is on this device (the offline start offers "Geladene Musik" then).
    fn has_downloads(&self) -> bool {
        self.shell
            .core
            .active_store()
            .is_some_and(|store| store.load_offline(None).files().next().is_some())
    }

    /// The keys of the albums and playlists on this device whole.
    fn complete_keys(&self) -> std::collections::HashSet<String> {
        self.shell
            .core
            .active_store()
            .map(|store| crate::library_page::downloaded_of(&store.load_offline(None)).complete)
            .unwrap_or_default()
    }

    /// The device's recent list of the active account.
    fn own_list(&self) -> Vec<CollectionRef> {
        self.shell
            .core
            .active_store()
            .map(|store| store.load_recent())
            .unwrap_or_default()
    }

    /// Binds to the active source when the page is not bound to it yet: paints the first frame
    /// from the device and starts the refresh. Returns whether it did.
    fn bind_if_needed(&self) -> bool {
        let active = self.shell.core.active_source();
        {
            let live = self.live();
            let same = match (&live.source, &active) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if same && live.source.is_some() {
                return false;
            }
        }
        let own = self.own_list();
        {
            let mut live = self.live();
            live.run += 1;
            live.refreshing = false;
            live.home = Home::new(own);
            if let Some(source) = &active {
                live.home
                    .restore(&self.shell.core.entity_cache(), &**source);
                self.keep_hearts(&mut live.home, 0);
            }
            live.facts.clear();
            live.source = active.clone();
            live.outside_releases = Vec::new();
        }
        self.publish();
        if active.is_some() {
            self.refresh();
        }
        true
    }

    /// Asks the server (once at a time).
    fn refresh(&self) {
        let (source, mut home, run, online) = {
            let mut live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            if live.refreshing {
                return;
            }
            live.refreshing = true;
            (source, live.home.clone(), live.run, live.online)
        };
        self.publish();
        let me = self.clone();
        let releases_source = self.live().releases_source.clone();
        let cache = self.shell.core.entity_cache();
        let since = year_of((self.shell.now)()) - 1;
        let asked_at = self.shell.core.heart_moment();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                home.refresh(&*source, &cache, online).await;
                if online {
                    me.shell
                        .core
                        .login_seen(&source, home.refused().or(home.unreached()));
                }
                // The main rails are on screen before the slow ones are asked.
                {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    home.set_own(me.own_list());
                    me.keep_hearts(&mut home, asked_at);
                    live.home = home.clone();
                }
                me.publish();
                home.refresh_discovery(&*source, &cache, online).await;
                let fresh = if online {
                    current_entries(&home, &*source).await
                } else {
                    Vec::new()
                };
                let releases = match releases_source {
                    Some(releases) if online => Some(
                        releases
                            .new_releases(home.top_artists(RELEASE_ARTISTS), since)
                            .await,
                    ),
                    _ => None,
                };
                // The account may have changed meanwhile, long before the page is bound to the new
                // one: its list must not get the pictures of this one. The store is read first, so
                // it is this account's when the source still is.
                if let Some(store) = me.shell.core.active_store()
                    && me
                        .shell
                        .core
                        .active_source()
                        .is_some_and(|active| Arc::ptr_eq(&active, &source))
                {
                    let entries: Vec<CollectionRef> =
                        fresh.iter().map(|(entry, _)| entry.clone()).collect();
                    store.refresh_recent(&entries);
                    if online {
                        store.refresh_recent(&page_entries(&home));
                    }
                }
                let own = me.own_list();
                {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    home.set_own(own);
                    me.keep_hearts(&mut home, asked_at);
                    live.home = home;
                    let hearts = me.shell.core.hearts_since(asked_at);
                    for (entry, mut facts) in fresh {
                        if let (Some(shown), Some(target)) =
                            (&mut facts.favourite, heart_target(&entry))
                        {
                            *shown = hearts.of(&target, *shown);
                        }
                        live.facts.insert(entry.key(), facts);
                    }
                    live.refreshing = false;
                    if let Some(releases) = releases {
                        live.outside_releases = releases;
                    }
                }
                me.publish();
            }));
    }

    /// Rebuilds both parts and rings the ones that changed. Building, comparing and storing happen
    /// under ONE lock, so two threads cannot store the older build last.
    fn publish(&self) {
        let rung = {
            let mut live = self.live();
            let parts = live.source.as_ref().map(|source| {
                (
                    rails_of(
                        &live.home,
                        &live.facts,
                        &live.outside_releases,
                        &**source,
                        &self.shell,
                        (self.shell.now)(),
                    ),
                    live.refreshing,
                )
            });
            let parts = parts.map(|(mut rails, refreshing)| {
                let complete = self.complete_keys();
                for rail in &mut rails.rails {
                    mark_downloaded(&mut rail.tiles, &complete);
                }
                let status = status_of(
                    &live.home,
                    refreshing,
                    &rails,
                    &self.shell.translator,
                    &|| self.has_downloads(),
                );
                if matches!(status, StartStatus::Content { .. }) {
                    rails.outage = live
                        .home
                        .unreached()
                        .map(|e| music_error_text(&self.shell.translator, e))
                        .filter(|text| !text.is_empty());
                }
                (rails, status)
            });
            let (rails, status) = parts.unwrap_or_else(signed_out_parts);
            Self::store_parts(&mut live, rails, status)
        };
        if !rung.is_empty() {
            self.shell.bell.bump(&rung);
        }
    }

    fn store_parts(live: &mut Live, rails: RailsPart, status: StartStatus) -> Vec<usize> {
        let mut rung = Vec::new();
        if *live.rails != rails {
            live.rails = Arc::new(rails);
            rung.push(RAILS_INDEX);
        }
        if *live.status != status {
            live.status = Arc::new(status);
            rung.push(STATUS_INDEX);
        }
        rung
    }
}

fn signed_out_parts() -> (RailsPart, StartStatus) {
    (RailsPart::default(), StartStatus::SignedOut)
}

// ------------------------------------------------------------------ view building

/// The page as a whole. `Content` needs something on the page after shaping (the grid or a rail):
/// a library whose rails all fall under [`RAIL_MIN_TILES`] is `Loading` while the refresh runs and
/// `Empty` after it, never a page with nothing under the title.
fn status_of(
    home: &Home,
    refreshing: bool,
    rails: &RailsPart,
    tr: &Translator,
    has_downloads: &dyn Fn() -> bool,
) -> StartStatus {
    let retry_label = tr.t("Erneut versuchen");
    let empty = || StartStatus::Empty {
        title: tr.t("Hier ist noch nichts"),
        hint: tr.t("Sobald der Server Titel hat, stehen sie hier."),
    };
    match home.page() {
        HomePage::Loading => StartStatus::Loading,
        HomePage::Content if rails.grid.is_empty() && rails.rails.is_empty() => {
            if refreshing {
                StartStatus::Loading
            } else {
                empty()
            }
        }
        HomePage::Content => StartStatus::Content {
            refreshing,
            outdated: home.is_outdated(),
        },
        HomePage::Empty => empty(),
        HomePage::Offline => StartStatus::Offline {
            title: tr.t("Kein Netz"),
            retry_label,
            downloaded_label: has_downloads().then(|| tr.t("Geladene Musik")),
        },
        HomePage::Failed(failure) => StartStatus::Failed {
            message: match failure {
                Failure::Error(error) => music_error_text(tr, &error),
                Failure::TimedOut => tr.t("Die Titel kommen gerade nicht an."),
            },
            retry_label,
        },
    }
}

/// One rail before shaping, in page order.
struct Candidate {
    kind: RailKind,
    title: String,
    tiles: Vec<Tile>,
    /// How many tiles the rail shows at most, counted after the album rule.
    max: usize,
    /// Derived from the loaded albums: the first to go when the page has more than [`MAX_RAILS`].
    filler: bool,
}

fn rails_of<T: HttpTransport + 'static>(
    home: &Home,
    facts: &HashMap<String, GridFacts>,
    outside: &[OutsideItem],
    source: &dyn MusicSource,
    shell: &Shell<T>,
    now: UnixMillis,
) -> RailsPart {
    let tr = &shell.translator;
    let locale = shell.locale.as_str();
    let album_tile =
        |album: &Album, badge: Option<Badge>| album_tile_of(source, locale, album, badge);
    let album_tiles =
        |albums: &[&Album]| -> Vec<Tile> { albums.iter().map(|a| album_tile(a, None)).collect() };
    let songs = |n: Option<usize>| {
        n.map(|n| tr.plural("%lld Songs", i64::try_from(n).unwrap_or(i64::MAX), &[]))
    };

    // Under SMALL_LIBRARY_ALBUMS albums (the recently added list is complete and short) the
    // album rails fold into one; `small_rails` builds that page.
    let small = home.added().is_loaded()
        && home.added().items().len() < SMALL_LIBRARY_ALBUMS
        && home.added().next().is_none();

    let mut candidates = Vec::new();
    let mut push = |kind: RailKind, title: String, tiles: Vec<Tile>, max: usize, filler: bool| {
        candidates.push(Candidate {
            kind,
            title,
            tiles,
            max,
            filler,
        });
    };
    let added_tiles = || -> Vec<Tile> {
        home.added()
            .items()
            .iter()
            .map(|a| {
                let badge = Home::is_new(a, now).then(|| Badge {
                    kind: BadgeKind::New,
                    text: tr.t("NEU"),
                });
                album_tile(a, badge)
            })
            .collect()
    };

    // Neu erschienen: what the Engine knows about the library's artists; else the library's
    // albums of the current and the last year, newest first.
    let outside_releases: Vec<Tile> = outside.iter().map(outside_tile).collect();
    let this_year = year_of(now);
    let new_releases = if outside_releases.is_empty() {
        home.releases()
            .iter()
            .filter(|a| a.year.is_some_and(|y| y >= this_year - 1 && y <= this_year))
            .take(RELEASES_SHOWN)
            .map(|a| album_tile(a, None))
            .collect()
    } else {
        outside_releases
    };
    if small {
        // The outside catalogue's releases are not library albums: they stay on a small page.
        if !outside.is_empty() {
            push(
                RailKind::NewReleases,
                tr.t("Neu erschienen"),
                new_releases,
                usize::MAX,
                false,
            );
        }
        push(
            RailKind::AllAlbums,
            tr.t("Deine Alben"),
            added_tiles(),
            usize::MAX,
            false,
        );
    } else {
        push(
            RailKind::NewReleases,
            tr.t("Neu erschienen"),
            new_releases,
            usize::MAX,
            false,
        );
    }
    if let Some(similar) = home.similar()
        && !small
    {
        push(
            RailKind::Similar,
            tr.t_args("Für Fans von %@", &[Arg::Str(similar.artist.name.clone())]),
            similar.albums.iter().map(|a| album_tile(a, None)).collect(),
            usize::MAX,
            false,
        );
    }
    if !small {
        push(
            RailKind::Added,
            tr.t("Zuletzt hinzugefügt"),
            added_tiles(),
            usize::MAX,
            false,
        );
        // Oft gehört: never an album the server counted as unplayed (a server that does not
        // count plays sorts everything in here).
        push(
            RailKind::Frequent,
            tr.t("Oft gehört"),
            home.most_played()
                .items()
                .iter()
                .filter(|a| a.play_count != Some(0))
                .map(|a| album_tile(a, None))
                .collect(),
            usize::MAX,
            false,
        );
    }
    // Deine Mixe: the heard albums' mixes; a library without that history (new account, server
    // without play counts) gets artist and genre mixes from whatever albums are loaded.
    let pool = loaded_albums(home);
    let mut mixes: Vec<MixSuggestion> = home.mixes().items().to_vec();
    if mixes.len() < RAIL_MIN_TILES {
        let albums: Vec<Album> = pool.iter().map(|a| (*a).clone()).collect();
        for mix in MixSuggestions::build(&albums, MIXES_PER_KIND, MIXES_PER_KIND) {
            if !mixes.iter().any(|m| m.id() == mix.id()) {
                mixes.push(mix);
            }
        }
    }
    push(
        RailKind::Mixes,
        tr.t("Deine Mixe"),
        mixes.iter().map(|m| mix_tile(m, source, tr)).collect(),
        MIXES_SHOWN,
        false,
    );
    push(
        RailKind::Playlists,
        tr.t("Playlists"),
        home.playlists()
            .items()
            .iter()
            .map(|tile| match tile {
                PlaylistTile::Favourites { count } => Tile {
                    id: "favourites".to_owned(),
                    target: TileTarget::Favourites,
                    title: tr.t("Lieblingssongs"),
                    line: songs(*count),
                    images: None,
                    mosaic: Vec::new(),
                    badge: None,
                    tint_key: None,
                    track_count: None,
                    downloaded: false,
                    artist_id: None,
                    favourite: None,
                },
                PlaylistTile::Playlist(p) => playlist_tile(p, source, &songs),
            })
            .collect(),
        usize::MAX,
        false,
    );

    if small {
        push(
            RailKind::Genres,
            tr.t("Genres"),
            home.genres()
                .items()
                .iter()
                .map(|g| genre_tile(g, source, tr))
                .collect(),
            usize::MAX,
            false,
        );
        return RailsPart {
            outage: None,
            grid: grid_of(home, facts, source, locale, tr),
            rails: candidates
                .into_iter()
                .filter(|c| !c.tiles.is_empty())
                .map(|c| Rail {
                    kind: c.kind,
                    title: c.title,
                    tiles: c.tiles,
                })
                .collect(),
        };
    }

    // The rails derived from what is loaded already: no request of their own.
    push(
        RailKind::Rediscover,
        tr.t("Wiederentdecken"),
        album_tiles(&rediscover(&pool, now)),
        DERIVED_SHOWN,
        true,
    );
    push(
        RailKind::FavouriteAlbums,
        tr.t("Lieblingsalben"),
        album_tiles(&favourites(&pool)),
        DERIVED_SHOWN,
        true,
    );
    push(
        RailKind::Unheard,
        tr.t("Noch nie gehört"),
        album_tiles(&unheard(&pool)),
        DERIVED_SHOWN,
        true,
    );
    for (from, albums) in decades(&pool) {
        // "Aus den 90er Jahren", but "Aus den 2010er Jahren": the century is said only outside the 1900s.
        let label = if (1900..2000).contains(&from) {
            from - 1900
        } else {
            from
        };
        push(
            RailKind::Decade { from },
            tr.t_args("Aus den %@er Jahren", &[Arg::Str(label.to_string())]),
            album_tiles(&albums),
            DERIVED_SHOWN,
            true,
        );
    }
    push(
        RailKind::Random,
        tr.t("Zufällige Alben"),
        home.random()
            .items()
            .iter()
            .map(|a| album_tile(a, None))
            .collect(),
        usize::MAX,
        false,
    );
    for (name, albums) in genre_groups(&pool) {
        push(
            RailKind::GenreAlbums { name: name.clone() },
            tr.t_args("%@-Alben", &[Arg::Str(name)]),
            album_tiles(&albums),
            DERIVED_SHOWN,
            true,
        );
    }
    push(
        RailKind::Genres,
        tr.t("Genres"),
        home.genres()
            .items()
            .iter()
            .map(|g| genre_tile(g, source, tr))
            .collect(),
        usize::MAX,
        false,
    );
    RailsPart {
        outage: None,
        grid: grid_of(home, facts, source, locale, tr),
        rails: shape_rails(candidates, tr),
    }
}

/// **Never empty, never cluttered.** In page order: an album stands in at most [`ALBUM_MAX_RAILS`]
/// rails (later rails skip it); a rail keeps its place only with [`RAIL_MIN_TILES`] tiles after
/// that (a dropped rail gives its albums back); more than [`MAX_RAILS`] rails lose the lowest
/// fillers first; fewer than [`MIN_RAILS`] rails split the random albums into "Zufällige Alben"
/// and "Mehr zum Entdecken" when there are enough for two rails.
fn shape_rails(candidates: Vec<Candidate>, tr: &Translator) -> Vec<Rail> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut rails: Vec<(Rail, bool)> = Vec::new();
    for candidate in candidates {
        let mut taken: Vec<String> = Vec::new();
        let max = candidate.max;
        let tiles: Vec<Tile> = candidate
            .tiles
            .into_iter()
            .filter(|tile| {
                if !tile.id.starts_with("album:") {
                    return true;
                }
                let count = used.entry(tile.id.clone()).or_insert(0);
                if *count >= ALBUM_MAX_RAILS {
                    return false;
                }
                *count += 1;
                taken.push(tile.id.clone());
                true
            })
            .take(max)
            .collect();
        if tiles.len() >= RAIL_MIN_TILES {
            rails.push((
                Rail {
                    kind: candidate.kind,
                    title: candidate.title,
                    tiles,
                },
                candidate.filler,
            ));
        } else {
            for id in taken {
                if let Some(count) = used.get_mut(&id) {
                    *count -= 1;
                }
            }
        }
    }
    while rails.len() > MAX_RAILS {
        let at = rails
            .iter()
            .rposition(|(_, filler)| *filler)
            .unwrap_or(rails.len() - 1);
        rails.remove(at);
    }
    let mut rails: Vec<Rail> = rails.into_iter().map(|(rail, _)| rail).collect();
    if rails.len() < MIN_RAILS
        && let Some(at) = rails.iter().position(|r| r.kind == RailKind::Random)
        && rails[at].tiles.len() >= 2 * RAIL_MIN_TILES
    {
        let half = rails[at].tiles.len() / 2;
        let rest = rails[at].tiles.split_off(half);
        rails.insert(
            at + 1,
            Rail {
                kind: RailKind::Discover,
                title: tr.t("Mehr zum Entdecken"),
                tiles: rest,
            },
        );
    }
    rails
}

/// Every album the page holds, once each (the most played first, as they carry the play counts).
fn loaded_albums(home: &Home) -> Vec<&Album> {
    let mut seen: Vec<&str> = Vec::new();
    home.most_played()
        .items()
        .iter()
        .chain(home.played_albums())
        .chain(home.added().items())
        .chain(home.random().items())
        .chain(home.releases())
        .filter(|a| {
            if seen.contains(&a.id.as_str()) {
                false
            } else {
                seen.push(&a.id);
                true
            }
        })
        .collect()
}

/// "Wiederentdecken": heard, last [`REDISCOVER_DAYS`] or more ago, the most played first.
/// The derived lists are not cut here: the album rule of [`shape_rails`] takes its share first,
/// then the rail is cut to [`DERIVED_SHOWN`].
fn rediscover<'a>(pool: &[&'a Album], now: UnixMillis) -> Vec<&'a Album> {
    let cutoff = now - REDISCOVER_DAYS * DAY_MILLIS;
    let mut albums: Vec<&Album> = pool
        .iter()
        .copied()
        .filter(|a| {
            a.play_count.is_some_and(|n| n > 0) && a.last_played.is_some_and(|t| t <= cutoff)
        })
        .collect();
    albums.sort_by_key(|a| std::cmp::Reverse(a.play_count.unwrap_or(0)));
    albums
}

/// "Lieblingsalben".
fn favourites<'a>(pool: &[&'a Album]) -> Vec<&'a Album> {
    pool.iter().copied().filter(|a| a.favourite).collect()
}

/// "Noch nie gehört": a play count of zero, only where some album was counted at all (a server
/// that does not count would call everything unheard).
fn unheard<'a>(pool: &[&'a Album]) -> Vec<&'a Album> {
    if !pool.iter().any(|a| a.play_count.is_some_and(|n| n > 0)) {
        return Vec::new();
    }
    pool.iter()
        .copied()
        .filter(|a| a.play_count == Some(0))
        .collect()
}

/// The groups of `key` with at least [`RAIL_MIN_TILES`] albums, the largest first (ties: the
/// first seen), at most [`DERIVED_GROUP_RAILS`].
fn largest_groups<'a, K: PartialEq + Clone>(
    pool: &[&'a Album],
    key: impl Fn(&Album) -> Vec<K>,
) -> Vec<(K, Vec<&'a Album>)> {
    let mut groups: Vec<(K, Vec<&'a Album>)> = Vec::new();
    for album in pool {
        for k in key(album) {
            match groups.iter_mut().find(|(g, _)| *g == k) {
                Some((_, albums)) => albums.push(album),
                None => groups.push((k, vec![album])),
            }
        }
    }
    groups.retain(|(_, albums)| albums.len() >= RAIL_MIN_TILES);
    groups.sort_by_key(|(_, albums)| std::cmp::Reverse(albums.len()));
    groups.truncate(DERIVED_GROUP_RAILS);
    groups
}

/// "Aus den <Jahrzehnt>er Jahren": the decades with the most albums.
fn decades<'a>(pool: &[&'a Album]) -> Vec<(i32, Vec<&'a Album>)> {
    largest_groups(pool, |a| {
        a.year
            .filter(|y| *y > 0)
            .map(|y| y - y.rem_euclid(10))
            .into_iter()
            .collect()
    })
}

/// "<Genre>-Alben": the genres with the most albums.
fn genre_groups<'a>(pool: &[&'a Album]) -> Vec<(String, Vec<&'a Album>)> {
    largest_groups(pool, |a| {
        a.genres
            .iter()
            .filter(|g| !g.trim().is_empty())
            .cloned()
            .collect()
    })
}

/// The artists and albums of the grid that no rail of the page brings along, as the server has them
/// now. The device's list keeps the picture of the last play, which the server may have replaced
/// since. An entry without an answer is left out.
async fn current_entries(home: &Home, source: &dyn MusicSource) -> Vec<(CollectionRef, GridFacts)> {
    let on_page = PagePictures::of(home).pictures;
    let artist_hearts = source.capabilities().artist_favourites;
    let asked = home
        .recent()
        .items()
        .iter()
        .filter(|r| !on_page.contains_key(&r.key()))
        .map(|r| async move {
            match r.kind {
                CollectionKind::Artist => {
                    let detail = source.artist(&r.id).await.ok()?;
                    let facts = GridFacts {
                        artist_id: None,
                        favourite: artist_hearts.then_some(detail.artist.favourite),
                    };
                    Some((CollectionRef::from_artist(&detail.artist, None), facts))
                }
                CollectionKind::Album => {
                    let detail = source.album(&r.id).await.ok()?;
                    let facts = GridFacts {
                        artist_id: detail.album.artist_id.clone(),
                        favourite: Some(detail.album.favourite),
                    };
                    Some((CollectionRef::from_album(&detail.album, None), facts))
                }
                CollectionKind::Playlist | CollectionKind::Audiobook => None,
            }
        });
    futures_util::future::join_all(asked)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// The entries of the grid whose picture a rail of the page brings along, with that picture: the
/// device's list is also read where no page is open (the car).
fn page_entries(home: &Home) -> Vec<CollectionRef> {
    let page = PagePictures::of(home);
    home.recent()
        .items()
        .iter()
        .filter_map(|r| {
            let key = r.key();
            let image = page.pictures.get(&key).copied()?.clone();
            let artists = page.artists.get(&key).filter(|names| !names.is_empty());
            Some(CollectionRef {
                image: Some(image),
                artists: artists.unwrap_or(&r.artists).clone(),
                ..r.clone()
            })
        })
        .collect()
}

/// What the rails of the page know about albums and playlists, by [`CollectionRef::key`].
struct PagePictures<'a> {
    pictures: HashMap<String, &'a ImageRef>,
    track_counts: HashMap<String, u32>,
    artists: HashMap<String, Vec<String>>,
    /// How many songs a playlist has.
    songs: HashMap<String, usize>,
}

impl<'a> PagePictures<'a> {
    fn of(home: &'a Home) -> Self {
        let mut pictures: HashMap<String, &ImageRef> = HashMap::new();
        let mut track_counts: HashMap<String, u32> = HashMap::new();
        let mut artists: HashMap<String, Vec<String>> = HashMap::new();
        let mut songs: HashMap<String, usize> = HashMap::new();
        for album in home
            .played_albums()
            .iter()
            .chain(home.added().items())
            .chain(home.most_played().items())
            .chain(home.random().items())
        {
            if let Some(image) = &album.image {
                pictures
                    .entry(format!("album:{}", album.id))
                    .or_insert(image);
            }
            if let Some(count) = album.track_count {
                track_counts
                    .entry(format!("album:{}", album.id))
                    .or_insert(count);
            }
            artists
                .entry(format!("album:{}", album.id))
                .or_insert_with(|| album.artist_names());
        }
        for tile in home.playlists().items() {
            let (id, count) = match tile {
                PlaylistTile::Favourites { count } => (FAVOURITES_ID, *count),
                PlaylistTile::Playlist(p) => (
                    p.id.as_str(),
                    p.track_count.and_then(|n| usize::try_from(n).ok()),
                ),
            };
            let key = format!("playlist:{id}");
            if let PlaylistTile::Playlist(p) = tile
                && let Some(image) = &p.image
            {
                pictures.entry(key.clone()).or_insert(image);
            }
            if let Some(count) = count {
                songs.entry(key).or_insert(count);
            }
        }
        Self {
            pictures,
            track_counts,
            artists,
            songs,
        }
    }
}

/// The grid: what `home.recent()` holds (the device's list, the server's recently played albums
/// filling up), one compact item each. A picture the page holds wins over the one a stored entry
/// kept from its last play.
fn grid_of(
    home: &Home,
    facts: &HashMap<String, GridFacts>,
    source: &dyn MusicSource,
    locale: &str,
    tr: &Translator,
) -> Vec<StartGridItem> {
    let PagePictures {
        pictures,
        track_counts,
        artists,
        songs,
    } = PagePictures::of(home);
    let mut albums: HashMap<&str, &Album> = HashMap::new();
    for album in home.albums() {
        albums.entry(album.id.as_str()).or_insert(album);
    }
    let playlist_heart = |id: &str| {
        let playlists = home.playlists().items().iter();
        playlists
            .filter(|_| source.capabilities().playlist_favourites)
            .find_map(|tile| match tile {
                PlaylistTile::Playlist(p) if p.id == id => Some(p.favourite),
                _ => None,
            })
    };
    let mut seen: Vec<String> = Vec::new();
    home.recent()
        .items()
        .iter()
        .filter_map(|r| {
            let key = r.key();
            // Such a mix has no page to open (older lists still hold some).
            if seen.contains(&key) || is_passing_mix(&r.id) {
                return None;
            }
            seen.push(key.clone());
            let image = pictures.get(&key).copied().or(r.image.as_ref());
            let (kind, target, title, image) = match (r.kind, r.id.as_str()) {
                (CollectionKind::Playlist, FAVOURITES_ID) => (
                    GridKind::Favourites,
                    TileTarget::Favourites,
                    tr.t("Lieblingssongs"),
                    None,
                ),
                (CollectionKind::Playlist, id) if id.starts_with(GENRE_MIX_PREFIX) => (
                    GridKind::Mix,
                    TileTarget::Mix(MixSuggestionTarget::Genre(r.title.clone())),
                    r.title.clone(),
                    image,
                ),
                (CollectionKind::Playlist, _) => (
                    GridKind::Playlist,
                    TileTarget::Collection(r.clone()),
                    r.title.clone(),
                    image,
                ),
                (CollectionKind::Artist, _) => (
                    GridKind::Artist,
                    TileTarget::Collection(r.clone()),
                    r.title.clone(),
                    image,
                ),
                (CollectionKind::Album | CollectionKind::Audiobook, _) => (
                    GridKind::Album,
                    TileTarget::Collection(r.clone()),
                    r.title.clone(),
                    image,
                ),
            };
            let track_count = match kind {
                GridKind::Album => track_counts.get(&key).copied(),
                _ => None,
            };
            let line = match (kind, r.kind) {
                (_, CollectionKind::Audiobook) => Some(tr.t("Hörbuch")),
                (GridKind::Album, _) => {
                    let names = artists.get(&key).filter(|names| !names.is_empty());
                    artist_names::line(names.unwrap_or(&r.artists), locale)
                }
                (GridKind::Artist, _) => Some(tr.t("Künstler")),
                (GridKind::Mix, _) => Some(tr.t("Genre-Mix")),
                (GridKind::Playlist | GridKind::Favourites, _) => {
                    let count = songs.get(&key).copied();
                    Some(count.map_or_else(|| tr.t("Playlist"), |n| songs_text(tr, n)))
                }
            };
            // A rail of the page knows more than the last look at the entry itself.
            let (artist_id, favourite) = match r.kind {
                CollectionKind::Album => match (albums.get(r.id.as_str()), facts.get(&key)) {
                    (Some(album), _) => (album.artist_id.clone(), Some(album.favourite)),
                    (None, Some(facts)) => (facts.artist_id.clone(), facts.favourite),
                    (None, None) => (None, None),
                },
                CollectionKind::Artist => (None, facts.get(&key).and_then(|f| f.favourite)),
                CollectionKind::Playlist => (None, playlist_heart(&r.id)),
                CollectionKind::Audiobook => (None, None),
            };
            Some(StartGridItem {
                id: key,
                target,
                kind,
                title,
                line,
                tint_key: image.and_then(|i| tint_key(source, i)),
                image: image.map(|i| ImageUrls::of(source, i)),
                track_count,
                artist_id,
                favourite,
            })
        })
        .collect()
}

/// The id prefix of a genre mix in the recent list (`mix:g:<genre, lower case>`).
pub(crate) const GENRE_MIX_PREFIX: &str = "mix:g:";

/// The calendar year (UTC) of a moment.
pub(crate) fn year_of(millis: UnixMillis) -> i32 {
    // Howard Hinnant's civil-from-days.
    let days = millis.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    i32::try_from(year).unwrap_or(i32::MAX)
}

/// The tile of something outside the library: it opens the page of the release.
fn outside_tile(item: &OutsideItem) -> Tile {
    let picture = |url: &Option<String>| {
        url.as_ref().map(|u| ImageUrls {
            px120: Some(u.clone()),
            px300: Some(u.clone()),
            px600: Some(u.clone()),
            px1000: Some(u.clone()),
            px1200: Some(u.clone()),
        })
    };
    Tile {
        id: format!("outside:{}", item.key),
        target: TileTarget::Outside(item.key.clone()),
        title: item.title.clone(),
        line: item.line.clone(),
        images: picture(&item.image_url),
        mosaic: Vec::new(),
        badge: None,
        tint_key: None,
        track_count: None,
        downloaded: false,
        artist_id: None,
        favourite: None,
    }
}

fn image_of(source: &dyn MusicSource, image: Option<&ImageRef>) -> Option<ImageUrls> {
    image.map(|i| ImageUrls::of(source, i))
}

/// The tile of an album: title, artists, cover.
pub(crate) fn album_tile_of(
    source: &dyn MusicSource,
    locale: &str,
    album: &Album,
    badge: Option<Badge>,
) -> Tile {
    Tile {
        id: format!("album:{}", album.id),
        target: TileTarget::Collection(CollectionRef::from_album(album, None)),
        title: album.title.clone(),
        line: artist_names::line(&album.artist_names(), locale),
        images: album.image.as_ref().map(|i| ImageUrls::of(source, i)),
        mosaic: Vec::new(),
        badge,
        tint_key: album.image.as_ref().and_then(|i| tint_key(source, i)),
        track_count: album.track_count,
        downloaded: false,
        artist_id: album.artist_id.clone(),
        favourite: Some(album.favourite),
    }
}

/// The caption under a mix card: which kind of mix it is.
pub(crate) fn mix_caption(target: &MixSuggestionTarget, tr: &Translator) -> String {
    match target {
        MixSuggestionTarget::Artist { .. } => tr.t("Künstler-Mix"),
        MixSuggestionTarget::Genre(_) => tr.t("Genre-Mix"),
    }
}

pub(crate) fn mix_tile(mix: &MixSuggestion, source: &dyn MusicSource, tr: &Translator) -> Tile {
    Tile {
        id: format!("mix:{}", mix.id()),
        target: TileTarget::Mix(mix.target.clone()),
        title: mix.name().to_owned(),
        line: Some(mix_caption(&mix.target, tr)),
        images: None,
        mosaic: mix
            .covers
            .iter()
            .map(|c| ImageUrls::of(source, c))
            .collect(),
        badge: None,
        tint_key: mix.covers.first().and_then(|c| tint_key(source, c)),
        track_count: None,
        downloaded: false,
        artist_id: None,
        favourite: None,
    }
}

pub(crate) fn playlist_tile(
    playlist: &Playlist,
    source: &dyn MusicSource,
    songs: &dyn Fn(Option<usize>) -> Option<String>,
) -> Tile {
    Tile {
        id: format!("playlist:{}", playlist.id),
        target: TileTarget::Collection(CollectionRef::from_playlist(playlist, None)),
        title: playlist.name.clone(),
        line: songs(playlist.track_count.map(|n| n as usize)),
        images: image_of(source, playlist.image.as_ref()),
        mosaic: Vec::new(),
        badge: None,
        tint_key: playlist.image.as_ref().and_then(|i| tint_key(source, i)),
        track_count: None,
        downloaded: false,
        artist_id: None,
        favourite: source
            .capabilities()
            .playlist_favourites
            .then_some(playlist.favourite),
    }
}

pub(crate) fn genre_tile(genre: &Genre, source: &dyn MusicSource, tr: &Translator) -> Tile {
    Tile {
        id: format!("genre:{}", genre.name.to_lowercase()),
        target: TileTarget::Genre(genre.name.clone()),
        title: genre.name.clone(),
        line: genre
            .album_count
            .map(|n| tr.plural("%lld Alben", i64::from(n), &[])),
        images: image_of(source, genre.image.as_ref()),
        mosaic: Vec::new(),
        badge: None,
        tint_key: genre.image.as_ref().and_then(|i| tint_key(source, i)),
        track_count: None,
        downloaded: false,
        artist_id: None,
        favourite: None,
    }
}
