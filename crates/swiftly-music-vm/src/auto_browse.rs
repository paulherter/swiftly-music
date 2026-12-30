//! **`AutoBrowseVm`: the browse tree of the car** (CarPlay audio on iOS, Android Auto later), one
//! model for both. The core owns the tree, its texts, its paging and the play actions; the car
//! screen only draws what it is given and sends [`AutoIntent`]s.
//!
//! **Tabs** ([`AutoRoot::tabs`]): *Start* (Zuletzt gehört, then the instant mixes), *Bibliothek*
//! (Playlists, Alben, Künstler, Lieblingssongs and, when the account has them, Hörbücher) and
//! *Geladen* (what lies on the device). Without network *Geladen* comes first and every list shows
//! only what is downloaded ([`DownloadedVm`] is the one reader of the download directory).
//! There is no search tab: in the car it is voice or nothing.
//!
//! **Nodes** are addressed by a string id the host never builds itself: it takes them from the
//! lists ([`AutoNode::id`]) and hands them back. A list ([`AutoBrowseVm::list`]) is one enum
//! ([`AutoListState`]): loading, ready, empty, offline, error, each with its texts. Children are
//! loaded lazily on [`AutoIntent::Open`], and long lists page: the host gives the limits of the
//! car ([`AutoLimits`], from `CPListTemplate.maximumItemCount`, `CPTabBarTemplate.maximumTabCount`
//! and `CPListItem.maximumImageSize` on CarPlay), the list shows at most `max_items` rows and
//! its last row is a [`AutoNodeKind::PageNext`] node (the first one a [`AutoNodeKind::PageBack`]
//! node) that is opened like any folder.
//!
//! **Play** ([`AutoIntent::Play`]) takes any node that can be played (a song, an album, a
//! playlist, a mix, an artist, Lieblingssongs, the "Zufällig" row) and sends a [`PlayRequest`] to
//! the [`PlaySink`], the same request the pages of the app send: the player puts the collection
//! in the recent list itself. A song starts its list from that song.
// l10n:key-fns tab* plain* paging_node*

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Locale, Translator};
use swiftly_music::artist_mix::artist_mix;
use swiftly_music::artist_names;
use swiftly_music::home::{Home, PLAYED_COUNT};
use swiftly_music::library::{ALBUM_PAGE, ARTIST_PAGE};
use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{
    Album, Artist, Audiobook, CollectionKind, CollectionRef, ImageRef, Page, Playlist, Track,
};
use swiftly_music::offline::{FAVOURITES_ID, Progress};
use swiftly_music::source::{AlbumSort, ArtistSort, ListQuery};
use swiftly_music::start_rules::{MixSuggestion, MixSuggestionTarget, MixSuggestions};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::{Bell, Changed};

use crate::collection_play::{collection_tracks, first_track, loaded_tracks};
use crate::core::MusicCore;
use crate::downloaded::{DownloadedIntent, DownloadedScreen, DownloadedVm, titled};
use crate::play::{PlayRequest, PlaySink};
use crate::rows::{EntityKind, albums_text, songs_text};
use crate::sign_in_text::music_error_text;
use crate::start::mix_caption;
use crate::tracklist::MIX_SONGS;
use crate::view::ImageUrls;

/// How many tabs the tree offers when the host names no limit (the CarPlay tab bar of an audio
/// app shows four).
pub const DEFAULT_MAX_TABS: u32 = 4;
/// How many rows a list has when the host names no limit.
pub const DEFAULT_MAX_ITEMS: u32 = 12;
/// The edge in pixels of the covers when the host names none.
pub const DEFAULT_ARTWORK_PX: u32 = 200;

/// What the car screen can show. The host reads the real values at run time from the car
/// (`maximumTabCount`, `maximumItemCount`, `maximumImageSize` times the scale) and sends them with
/// [`AutoIntent::SetLimits`]; a limit of 0 counts as 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoLimits {
    /// Tabs at most.
    pub max_tabs: u32,
    /// Rows of one list at most, the paging rows and "Zufällig" included.
    pub max_items: u32,
    /// The edge of a cover in pixels (the longer side the car draws).
    pub artwork_px: u32,
}

impl Default for AutoLimits {
    fn default() -> Self {
        Self {
            max_tabs: DEFAULT_MAX_TABS,
            max_items: DEFAULT_MAX_ITEMS,
            artwork_px: DEFAULT_ARTWORK_PX,
        }
    }
}

impl AutoLimits {
    fn rows(self) -> usize {
        usize::try_from(self.max_items.max(1)).unwrap_or(usize::MAX)
    }

    /// Whether a list has room for paging rows (two of the rows are theirs then).
    fn paged(self) -> bool {
        self.rows() >= 4
    }

    /// The content rows of one page.
    fn per_page(self) -> usize {
        if self.paged() {
            self.rows() - 2
        } else {
            self.rows()
        }
    }
}

/// Which symbol the host draws on a tab (it maps these to the system's own, never a drawing of ours).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoTabIcon {
    /// Start.
    Start,
    /// Bibliothek.
    Library,
    /// Geladen.
    Downloaded,
}

/// One tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoTab {
    /// The node of the tab: open it like a folder.
    pub id: String,
    /// "Start", "Bibliothek", "Geladen".
    pub title: String,
    /// The symbol.
    pub icon: AutoTabIcon,
}

/// The top of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoRoot {
    /// The tabs in the order of the car (at most [`AutoLimits::max_tabs`]); none while signed out.
    pub tabs: Vec<AutoTab>,
    /// There is a network: `false` puts Geladen first and every list on the device.
    pub online: bool,
    /// Signed out: "Melde dich in der App an."; `None` otherwise.
    pub notice: Option<String>,
}

/// What a row is and what a tap on it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoNodeKind {
    /// Opens a list ([`AutoIntent::Open`]); when [`AutoNode::playable`] it can also be played.
    Folder,
    /// A song: [`AutoIntent::Play`] starts its list from there.
    Song,
    /// The "Zufällig" row of an album, a playlist, Lieblingssongs or an artist: [`AutoIntent::Play`].
    Shuffle,
    /// The row before the first one of the page that is gone: [`AutoIntent::Open`].
    PageBack,
    /// The row after the last one: [`AutoIntent::Open`] shows the next rows.
    PageNext,
}

/// What a row of an audiobook adds (whole seconds, so the row stays comparable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoBook {
    /// Length of all parts together; 0 when the server does not say.
    pub duration_secs: u64,
    /// Year of the book.
    pub year: Option<i32>,
    /// How many parts (files) it has.
    pub parts: u32,
    /// Heard so far in all parts; 0 when nothing.
    pub progress_secs: u64,
    /// Every part played to the end.
    pub finished: bool,
    /// The part "Weiterhören" resumes in; `None` when no part has a saved place (then play starts
    /// at the first part).
    pub resume_part: Option<u32>,
}

/// One row of a list, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoNode {
    /// For an audiobook: its length, parts and progress.
    pub book: Option<AutoBook>,
    /// What [`AutoIntent::Open`] and [`AutoIntent::Play`] take.
    pub id: String,
    /// What it is.
    pub kind: AutoNodeKind,
    /// The first line.
    pub title: String,
    /// The second line.
    pub subtitle: Option<String>,
    /// The cover, at the size [`AutoLimits::artwork_px`] asks for; `None` without one.
    pub artwork_url: Option<String>,
    /// This row plays now (the song, or the album/playlist it was started from).
    pub playing: bool,
    /// Marked explicit. No source reports it yet, so it is `false` for now; the field is here so
    /// the car screens do not change when one does.
    pub explicit: bool,
    /// [`AutoIntent::Play`] works on it.
    pub playable: bool,
}

/// One list of the tree: one enum, with its texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoListState {
    /// Not there yet.
    Loading,
    /// The rows of this page.
    Ready {
        /// At most [`AutoLimits::max_items`].
        nodes: Vec<AutoNode>,
        /// The page, counted from 0.
        page: u32,
        /// The rows come from the device only (no network, or the Geladen tab).
        device_only: bool,
    },
    /// Nothing in it.
    Empty {
        /// "Hier ist noch nichts".
        title: String,
        /// The line under it; may be empty.
        text: String,
    },
    /// No network, and nothing on the device for this list.
    Offline {
        /// "Kein Netz".
        title: String,
        /// "Ohne Netz gibt es hier nur geladene Musik."
        text: String,
        /// The button.
        retry_label: String,
    },
    /// The server did not answer as wanted.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// A list with its heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoListView {
    /// The node that was asked for.
    pub node: String,
    /// The heading ("Alben", an album's title ...); may be empty while loading.
    pub title: String,
    /// The list.
    pub state: AutoListState,
}

/// What the car screen can ask of [`AutoBrowseVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoIntent {
    /// A list is about to show (a tab, a folder, a page): loads it once.
    Open {
        /// The node.
        node: String,
    },
    /// "Erneut versuchen": loads a list that failed again.
    Retry {
        /// The node.
        node: String,
    },
    /// Plays a node ([`AutoNode::playable`]).
    Play {
        /// The node.
        node: String,
    },
    /// What the car can show.
    SetLimits {
        /// The limits.
        limits: AutoLimits,
    },
    /// The device's network state. A change forgets every loaded list.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
    /// What plays now, for the playing marker.
    SetPlaying {
        /// The id of the song.
        track_id: Option<String>,
        /// The key of the collection it plays from (`album:<id>`, `playlist:<id>`).
        collection: Option<String>,
    },
    /// The account changed: forgets every loaded list.
    Reset,
}

// ---- node ids

/// What a list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Base {
    Start,
    Library,
    Downloaded,
    Playlists,
    Albums,
    Artists,
    Audiobooks,
    Favourites,
    Album(String),
    Playlist(String),
    Artist(String),
    Audiobook(String),
    MixArtist(String),
    MixGenre(String),
}

impl Base {
    fn holds_songs(&self) -> bool {
        !matches!(
            self,
            Self::Start
                | Self::Library
                | Self::Downloaded
                | Self::Playlists
                | Self::Albums
                | Self::Artists
                | Self::Audiobooks
        )
    }

    fn id(&self) -> String {
        match self {
            Self::Start => "tab:start".to_owned(),
            Self::Library => "tab:library".to_owned(),
            Self::Downloaded => "tab:downloaded".to_owned(),
            Self::Playlists => "lib:playlists".to_owned(),
            Self::Albums => "lib:albums".to_owned(),
            Self::Artists => "lib:artists".to_owned(),
            Self::Audiobooks => "lib:audiobooks".to_owned(),
            Self::Favourites => "favourites".to_owned(),
            Self::Album(id) => format!("album:{id}"),
            Self::Playlist(id) => format!("playlist:{id}"),
            Self::Artist(id) => format!("artist:{id}"),
            Self::Audiobook(id) => format!("audiobook:{id}"),
            Self::MixArtist(id) => format!("mix:k:{id}"),
            Self::MixGenre(name) => format!("mix:g:{name}"),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let rest = |p: &str| {
            s.strip_prefix(p)
                .filter(|r| !r.is_empty())
                .map(str::to_owned)
        };
        Some(match s {
            "tab:start" => Self::Start,
            "tab:library" => Self::Library,
            "tab:downloaded" => Self::Downloaded,
            "lib:playlists" => Self::Playlists,
            "lib:albums" => Self::Albums,
            "lib:artists" => Self::Artists,
            "lib:audiobooks" => Self::Audiobooks,
            "favourites" => Self::Favourites,
            _ => {
                if let Some(id) = rest("album:") {
                    Self::Album(id)
                } else if let Some(id) = rest("playlist:") {
                    Self::Playlist(id)
                } else if let Some(id) = rest("artist:") {
                    Self::Artist(id)
                } else if let Some(id) = rest("audiobook:") {
                    Self::Audiobook(id)
                } else if let Some(id) = rest("mix:k:") {
                    Self::MixArtist(id)
                } else {
                    Self::MixGenre(rest("mix:g:")?)
                }
            }
        })
    }
}

/// A list's address: `dl/` marks the copy that lies on the device, `@<n>` a page after the first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Addr {
    device: bool,
    base: Base,
    page: usize,
}

impl Addr {
    /// The key of the list without its page.
    fn key(&self) -> String {
        let prefix = if self.device { "dl/" } else { "" };
        format!("{prefix}{}", self.base.id())
    }

    fn id(&self) -> String {
        match self.page {
            0 => self.key(),
            n => format!("{}@{n}", self.key()),
        }
    }

    fn at(&self, page: usize) -> String {
        Self {
            page,
            ..self.clone()
        }
        .id()
    }
}

enum Target {
    List(Addr),
    Shuffle(Addr),
    /// The list and the place of the song in it.
    Song(Addr, usize),
}

fn parse_addr(s: &str) -> Option<Addr> {
    let (s, device) = s.strip_prefix("dl/").map_or((s, false), |r| (r, true));
    let (s, page) = match s.rsplit_once('@') {
        Some((base, n)) => match n.parse::<usize>() {
            Ok(page) => (base, page),
            Err(_) => (s, 0),
        },
        None => (s, 0),
    };
    Some(Addr {
        device,
        base: Base::parse(s)?,
        page,
    })
}

fn parse(id: &str) -> Option<Target> {
    if let Some((list, place)) = id.rsplit_once("/t:") {
        return Some(Target::Song(parse_addr(list)?, place.parse().ok()?));
    }
    if let Some(list) = id.strip_suffix("/shuffle") {
        return Some(Target::Shuffle(parse_addr(list)?));
    }
    parse_addr(id).map(Target::List)
}

// ---- data

/// One row before the view dresses it (the cover size and the playing marker come later).
#[derive(Debug, Clone)]
struct Entry {
    id: String,
    kind: AutoNodeKind,
    title: String,
    subtitle: Option<String>,
    art: Option<ImageUrls>,
    playable: bool,
    /// For the playing marker of a song.
    track_id: Option<String>,
    /// For the playing marker of a folder (`album:<id>`).
    collection_key: Option<String>,
    /// An audiobook's length, parts and progress.
    book: Option<AutoBook>,
}

/// What one list holds, as far as it is loaded.
#[derive(Debug, Clone, Default)]
struct Fetched {
    title: String,
    entries: Vec<Entry>,
    /// Where the server's next page starts; `None`: that was all.
    next: Option<usize>,
    /// A page is on its way.
    fetching: bool,
    /// A song list: what it plays from, and its songs (the entries are theirs one by one).
    collection: Option<CollectionRef>,
    tracks: Vec<Track>,
    /// The "Zufällig" row on top of the first page.
    shuffle_row: bool,
}

enum Data {
    Loading,
    Ready(Box<Fetched>),
    Failed(MusicError),
}

struct Live {
    online: bool,
    limits: AutoLimits,
    playing_track: Option<String>,
    playing_collection: Option<String>,
    lists: HashMap<String, Data>,
    /// The names of the artist mixes by artist id (the mix needs the name).
    mix_names: HashMap<String, String>,
    /// Moves with every reset; a late answer carries the run it was asked in.
    run: u64,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    locale: Locale,
    translator: Translator,
    sink: Arc<dyn PlaySink>,
    /// Whether the library offers the server's audiobooks.
    audiobooks: bool,
    live: Mutex<Live>,
    bell: Arc<Bell>,
}

/// The car's browse tree.
pub struct AutoBrowseVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for AutoBrowseVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

/// What the server answered, before it becomes rows.
enum Raw {
    Start {
        recents: Vec<CollectionRef>,
        mixes: Vec<MixSuggestion>,
    },
    Library {
        audiobooks: bool,
    },
    Playlists(Vec<Playlist>),
    Albums(Page<Album>),
    Artists(Page<Artist>),
    Audiobooks(Vec<Audiobook>),
    ArtistAlbums {
        artist: Artist,
        albums: Vec<Album>,
    },
    Tracks {
        collection: CollectionRef,
        tracks: Vec<Track>,
        shuffle_row: bool,
    },
}

/// What a fetch needs besides the source.
struct Ask {
    base: Base,
    offset: usize,
    /// The device's own recent list.
    own: Vec<CollectionRef>,
    /// The name of an artist mix.
    mix_name: Option<String>,
    /// The heading of Lieblingssongs (it is no server object).
    favourites_title: String,
}

fn pick_art(images: &ImageUrls, px: u32) -> Option<String> {
    let tiers = [
        (120, &images.px120),
        (300, &images.px300),
        (600, &images.px600),
        (1000, &images.px1000),
        (1200, &images.px1200),
    ];
    tiers
        .iter()
        .find(|(edge, url)| *edge >= px && url.is_some())
        .or_else(|| tiers.iter().rev().find(|(_, url)| url.is_some()))
        .and_then(|(_, url)| (*url).clone())
}

fn lock_live(m: &Mutex<Live>) -> MutexGuard<'_, Live> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T: HttpTransport + 'static> AutoBrowseVm<T> {
    /// The tree on the core's active account; `sink` is the player. Send
    /// [`AutoIntent::SetLimits`] and [`AutoIntent::SetOnline`] first, then [`AutoIntent::Open`]
    /// for the tab that shows.
    ///
    /// Audiobooks stay hidden: the app has no finished page for them yet ([`Self::with_audiobooks`] shows them).
    pub fn new(core: MusicCore<T>, locale: Locale, sink: Arc<dyn PlaySink>) -> Self {
        Self::build(core, locale, sink, false)
    }

    /// Like [`Self::new`], with "Hörbücher" in the library of an account that has some.
    pub fn with_audiobooks(core: MusicCore<T>, locale: Locale, sink: Arc<dyn PlaySink>) -> Self {
        Self::build(core, locale, sink, true)
    }

    fn build(
        core: MusicCore<T>,
        locale: Locale,
        sink: Arc<dyn PlaySink>,
        audiobooks: bool,
    ) -> Self {
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                translator: Translator::new(locale.clone()),
                locale,
                sink,
                audiobooks,
                live: Mutex::new(Live {
                    online: true,
                    limits: AutoLimits::default(),
                    playing_track: None,
                    playing_collection: None,
                    lists: HashMap::new(),
                    mix_names: HashMap::new(),
                    run: 0,
                }),
                bell: Bell::new(),
            }),
        };
        // Another music library was chosen: every list is asked for again.
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_library(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.send(AutoIntent::Reset);
                true
            })
        });
        vm
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        lock_live(&self.shell.live)
    }

    fn ring(&self) {
        self.shell.bell.bump(&[0]);
    }

    /// The version of the tree; every change of any list moves it.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the tree is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.bell.changed(seen)
    }

    /// An intent from the car screen. Never blocks.
    pub fn send(&self, intent: AutoIntent) {
        match intent {
            AutoIntent::Open { node } => self.open(&node),
            AutoIntent::Retry { node } => {
                if let Some(Target::List(addr)) = parse(&node) {
                    let mut live = self.live();
                    if matches!(live.lists.get(&addr.key()), Some(Data::Failed(_))) {
                        live.lists.remove(&addr.key());
                    }
                    drop(live);
                }
                self.open(&node);
            }
            AutoIntent::Play { node } => self.play(&node),
            AutoIntent::SetLimits { limits } => {
                let mut live = self.live();
                if live.limits != limits {
                    live.limits = limits;
                    drop(live);
                    self.ring();
                }
            }
            AutoIntent::SetOnline { online } => {
                let mut live = self.live();
                if live.online != online {
                    live.online = online;
                    live.lists.clear();
                    live.run += 1;
                    drop(live);
                    self.ring();
                }
            }
            AutoIntent::SetPlaying {
                track_id,
                collection,
            } => {
                let mut live = self.live();
                if live.playing_track != track_id || live.playing_collection != collection {
                    live.playing_track = track_id;
                    live.playing_collection = collection;
                    drop(live);
                    self.ring();
                }
            }
            AutoIntent::Reset => {
                let mut live = self.live();
                live.lists.clear();
                live.mix_names.clear();
                live.run += 1;
                drop(live);
                self.ring();
            }
        }
    }

    // ---- reading

    /// The top of the tree.
    pub fn root(&self) -> AutoRoot {
        let tr = &self.shell.translator;
        let (online, limits) = {
            let live = self.live();
            (live.online, live.limits)
        };
        if self.shell.core.active_source().is_none() {
            return AutoRoot {
                tabs: Vec::new(),
                online,
                notice: Some(tr.t("Melde dich in der App an.")),
            };
        }
        let tab = |base: Base, title: &str, icon| AutoTab {
            id: base.id(),
            title: tr.t(title),
            icon,
        };
        let start = tab(Base::Start, "Start", AutoTabIcon::Start);
        let library = tab(Base::Library, "Bibliothek", AutoTabIcon::Library);
        let downloaded = tab(Base::Downloaded, "Geladen", AutoTabIcon::Downloaded);
        let mut tabs = if online {
            vec![start, library, downloaded]
        } else {
            vec![downloaded, start, library]
        };
        tabs.truncate(usize::try_from(limits.max_tabs.max(1)).unwrap_or(usize::MAX));
        AutoRoot {
            tabs,
            online,
            notice: None,
        }
    }

    /// One list as it shows now; a node nobody opened yet is loading.
    pub fn list(&self, node: &str) -> AutoListView {
        let tr = &self.shell.translator;
        let Some(Target::List(addr)) = parse(node) else {
            return AutoListView {
                node: node.to_owned(),
                title: String::new(),
                state: AutoListState::Empty {
                    title: tr.t("Hier ist noch nichts"),
                    text: String::new(),
                },
            };
        };
        let live = self.live();
        let device = device_of(&addr, live.online);
        let (title, state) = match live.lists.get(&addr.key()) {
            None | Some(Data::Loading) => (self.title_of(&addr.base, None), AutoListState::Loading),
            Some(Data::Failed(error)) => (
                self.title_of(&addr.base, None),
                if is_connectivity(error) {
                    self.offline_state()
                } else {
                    AutoListState::Error {
                        message: music_error_text(tr, error),
                        retry_label: tr.t("Erneut versuchen"),
                    }
                },
            ),
            Some(Data::Ready(fetched)) => (
                self.title_of(&addr.base, Some(fetched)),
                self.ready_state(&live, &addr, device, fetched),
            ),
        };
        AutoListView {
            node: node.to_owned(),
            title,
            state,
        }
    }

    fn title_of(&self, base: &Base, fetched: Option<&Fetched>) -> String {
        let tr = &self.shell.translator;
        match base {
            Base::Start => tr.t("Start"),
            Base::Library => tr.t("Bibliothek"),
            Base::Downloaded => tr.t("Geladen"),
            Base::Playlists => tr.t("Playlists"),
            Base::Albums => tr.t("Alben"),
            Base::Artists => tr.t("Künstler"),
            Base::Audiobooks => tr.t("Hörbücher"),
            Base::Favourites => tr.t("Lieblingssongs"),
            _ => fetched.map(|f| f.title.clone()).unwrap_or_default(),
        }
    }

    fn offline_state(&self) -> AutoListState {
        let tr = &self.shell.translator;
        AutoListState::Offline {
            title: tr.t("Kein Netz"),
            text: tr.t("Ohne Netz gibt es hier nur geladene Musik."),
            retry_label: tr.t("Erneut versuchen"),
        }
    }

    fn ready_state(&self, live: &Live, addr: &Addr, device: bool, f: &Fetched) -> AutoListState {
        let tr = &self.shell.translator;
        let limits = live.limits;
        let per_page = limits.per_page();
        let start = if limits.paged() {
            addr.page.saturating_mul(per_page)
        } else {
            0
        };
        let end = f.entries.len().min(start.saturating_add(per_page));
        if f.entries.is_empty() && f.next.is_none() && !f.fetching {
            return if addr.base == Base::Downloaded {
                AutoListState::Empty {
                    title: tr.t("Noch nichts geladen"),
                    text: tr.t("Tipp auf einem Album auf Laden. Dann läuft es auch ohne Netz."),
                }
            } else if !live.online {
                self.offline_state()
            } else {
                AutoListState::Empty {
                    title: tr.t("Hier ist noch nichts"),
                    text: String::new(),
                }
            };
        }
        if start >= end {
            return if f.next.is_some() || f.fetching {
                AutoListState::Loading
            } else {
                AutoListState::Empty {
                    title: tr.t("Hier ist noch nichts"),
                    text: String::new(),
                }
            };
        }
        let mut nodes = Vec::new();
        if limits.paged() && addr.page > 0 {
            nodes.push(self.paging_node(addr.at(addr.page - 1), "Zurück", AutoNodeKind::PageBack));
        }
        if f.shuffle_row && addr.page == 0 {
            nodes.push(AutoNode {
                id: format!("{}/shuffle", addr.key()),
                kind: AutoNodeKind::Shuffle,
                title: tr.t("Zufällig"),
                subtitle: None,
                artwork_url: None,
                playing: false,
                explicit: false,
                playable: true,
                book: None,
            });
        }
        nodes.extend(
            f.entries
                .get(start..end)
                .unwrap_or_default()
                .iter()
                .map(|e| self.node_of(live, e)),
        );
        if limits.paged() && (f.entries.len() > end || f.next.is_some()) {
            nodes.push(self.paging_node(addr.at(addr.page + 1), "Mehr", AutoNodeKind::PageNext));
        }
        nodes.truncate(limits.rows());
        AutoListState::Ready {
            nodes,
            page: u32::try_from(addr.page).unwrap_or(u32::MAX),
            device_only: device,
        }
    }

    fn paging_node(&self, id: String, title: &str, kind: AutoNodeKind) -> AutoNode {
        AutoNode {
            id,
            kind,
            title: self.shell.translator.t(title),
            subtitle: None,
            artwork_url: None,
            playing: false,
            explicit: false,
            playable: false,
            book: None,
        }
    }

    fn node_of(&self, live: &Live, e: &Entry) -> AutoNode {
        let playing = match (&e.track_id, &e.collection_key) {
            (Some(track), _) => live.playing_track.as_deref() == Some(track.as_str()),
            (None, Some(key)) => live.playing_collection.as_deref() == Some(key.as_str()),
            (None, None) => false,
        };
        AutoNode {
            id: e.id.clone(),
            kind: e.kind,
            title: e.title.clone(),
            subtitle: e.subtitle.clone(),
            artwork_url: e
                .art
                .as_ref()
                .and_then(|a| pick_art(a, live.limits.artwork_px)),
            playing,
            explicit: false,
            playable: e.playable,
            book: e.book.clone(),
        }
    }

    // ---- loading

    fn open(&self, node: &str) {
        let Some(Target::List(addr)) = parse(node) else {
            return;
        };
        let (device, run, offset, own, mix_name) = {
            let mut live = self.live();
            let device = device_of(&addr, live.online);
            let need = addr
                .page
                .saturating_add(1)
                .saturating_mul(live.limits.per_page())
                .saturating_add(1);
            let offset = match live.lists.get_mut(&addr.key()) {
                Some(Data::Ready(f)) => {
                    let Some(next) = f.next else {
                        return;
                    };
                    if f.entries.len() >= need || f.fetching {
                        return;
                    }
                    f.fetching = true;
                    next
                }
                Some(_) => return,
                None => {
                    live.lists.insert(addr.key(), Data::Loading);
                    0
                }
            };
            let mix_name = match &addr.base {
                Base::MixArtist(id) => live.mix_names.get(id).cloned(),
                _ => None,
            };
            let own = self
                .shell
                .core
                .active_store()
                .map(|s| s.load_recent())
                .unwrap_or_default();
            (device, live.run, offset, own, mix_name)
        };
        self.ring();
        if device {
            self.open_device(&addr, own);
            return;
        }
        let Some(source) = self.shell.core.active_source() else {
            self.live()
                .lists
                .insert(addr.key(), Data::Failed(MusicError::NotSignedIn));
            self.ring();
            return;
        };
        let ask = Ask {
            base: addr.base.clone(),
            offset,
            own,
            mix_name,
            favourites_title: self.shell.translator.t("Lieblingssongs"),
        };
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = fetch(&*source, &ask).await;
                me.arrived(run, &addr, offset > 0, &*source, result);
                // A page far down was asked for: go on until it is there (not after a reset).
                if me.live().run == run {
                    me.open(&addr.id());
                }
            }));
    }

    /// What the server answered.
    fn arrived(
        &self,
        run: u64,
        addr: &Addr,
        more: bool,
        source: &dyn MusicSource,
        result: Result<Raw, MusicError>,
    ) {
        {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            let key = addr.key();
            match result {
                Ok(raw) => {
                    let fetched = self.fetched_of(&mut live, source, addr, raw);
                    match live.lists.get_mut(&key) {
                        Some(Data::Ready(have)) if more => {
                            have.entries.extend(fetched.entries);
                            have.next = fetched.next;
                            have.fetching = false;
                        }
                        _ => {
                            live.lists.insert(key, Data::Ready(Box::new(fetched)));
                        }
                    }
                }
                // A failed page stops paging; the list keeps what it has.
                Err(_) if more => {
                    if let Some(Data::Ready(have)) = live.lists.get_mut(&key) {
                        have.next = None;
                        have.fetching = false;
                    }
                }
                Err(error) => {
                    live.lists.insert(key, Data::Failed(error));
                }
            }
        }
        self.ring();
    }

    // ---- rows

    fn fetched_of(
        &self,
        live: &mut Live,
        source: &dyn MusicSource,
        addr: &Addr,
        raw: Raw,
    ) -> Fetched {
        let tr = &self.shell.translator;
        let locale = self.shell.locale.tag();
        let mut f = Fetched::default();
        match raw {
            Raw::Start { recents, mixes } => {
                f.entries = recents
                    .iter()
                    .filter_map(|r| self.recent_entry(source, r, false))
                    .collect();
                for mix in &mixes {
                    let (id, title) = match &mix.target {
                        MixSuggestionTarget::Artist { id, name } => {
                            live.mix_names.insert(id.clone(), name.clone());
                            (Base::MixArtist(id.clone()).id(), name.clone())
                        }
                        MixSuggestionTarget::Genre(name) => {
                            (Base::MixGenre(name.clone()).id(), name.clone())
                        }
                    };
                    f.entries.push(Entry {
                        id,
                        kind: AutoNodeKind::Folder,
                        title,
                        subtitle: Some(mix_caption(&mix.target, tr)),
                        art: mix.covers.first().map(|c| ImageUrls::of(source, c)),
                        playable: true,
                        track_id: None,
                        collection_key: None,
                        book: None,
                    });
                }
            }
            Raw::Library { audiobooks } => {
                let plain = |id: Base, title: &str, playable: bool| Entry {
                    id: id.id(),
                    kind: AutoNodeKind::Folder,
                    title: tr.t(title),
                    subtitle: None,
                    art: None,
                    playable,
                    track_id: None,
                    collection_key: None,
                    book: None,
                };
                f.entries = vec![
                    plain(Base::Playlists, "Playlists", false),
                    plain(Base::Albums, "Alben", false),
                    plain(Base::Artists, "Künstler", false),
                    plain(Base::Favourites, "Lieblingssongs", true),
                ];
                if audiobooks && self.shell.audiobooks {
                    f.entries.push(plain(Base::Audiobooks, "Hörbücher", false));
                }
            }
            Raw::Playlists(playlists) => {
                f.entries = playlists
                    .iter()
                    .map(|p| {
                        let songs = p.track_count.map(|n| songs_text(tr, n as usize));
                        folder(
                            source,
                            Base::Playlist(p.id.clone()),
                            &p.name,
                            songs,
                            p.image.as_ref(),
                        )
                    })
                    .collect();
            }
            Raw::Albums(page) => {
                f.next = page.next_offset;
                f.entries = page
                    .items
                    .iter()
                    .filter(|a| !swiftly_music::release_kind::is_single(a))
                    .map(|a| album_entry(source, &locale, a))
                    .collect();
            }
            Raw::Artists(page) => {
                f.next = page.next_offset;
                f.entries = page
                    .items
                    .iter()
                    .map(|k| artist_entry(source, tr, k))
                    .collect();
            }
            Raw::Audiobooks(books) => {
                f.entries = books
                    .iter()
                    .map(|b| {
                        let subtitle = b.author.clone().or_else(|| Some(tr.t("Hörbuch")));
                        let mut e = folder(
                            source,
                            Base::Audiobook(b.id.clone()),
                            &b.title,
                            subtitle,
                            b.image.as_ref(),
                        );
                        e.book = Some(AutoBook {
                            duration_secs: whole(b.duration_secs),
                            year: b.year.filter(|y| *y > 0),
                            parts: b.part_count.unwrap_or(1),
                            progress_secs: whole(b.progress_secs),
                            finished: b.finished,
                            resume_part: b.resume_part,
                        });
                        e
                    })
                    .collect();
            }
            Raw::ArtistAlbums { artist, mut albums } => {
                albums.sort_by_key(|a| std::cmp::Reverse(a.year.unwrap_or(i32::MIN)));
                f.title = artist.name.clone();
                f.collection = Some(CollectionRef::from_artist(&artist, None));
                f.shuffle_row = true;
                f.entries = albums
                    .iter()
                    .map(|a| {
                        let mut e = album_entry(source, &locale, a);
                        e.subtitle = a.year.filter(|y| *y > 0).map(|y| y.to_string());
                        e
                    })
                    .collect();
            }
            Raw::Tracks {
                collection,
                tracks,
                shuffle_row,
            } => {
                f.title = collection.title.clone();
                f.entries = song_entries(source, &locale, &addr.key(), &tracks);
                f.collection = Some(collection);
                f.tracks = tracks;
                f.shuffle_row = shuffle_row;
            }
        }
        f
    }

    /// The row of a collection of the recent list; `None` for one the tree cannot open again.
    fn recent_entry(
        &self,
        source: &dyn MusicSource,
        r: &CollectionRef,
        device: bool,
    ) -> Option<Entry> {
        let tr = &self.shell.translator;
        let prefix = if device { "dl/" } else { "" };
        let (base, subtitle) = match (r.kind, r.id.as_str()) {
            (CollectionKind::Playlist, "favourites") => (Base::Favourites, None),
            (CollectionKind::Playlist, id) if id.starts_with("mix:g:") => {
                (Base::MixGenre(r.title.clone()), Some(tr.t("Genre-Mix")))
            }
            (CollectionKind::Playlist, id) if id.starts_with("mix:") => return None,
            (CollectionKind::Playlist, id) => {
                (Base::Playlist(id.to_owned()), Some(tr.t("Playlist")))
            }
            (CollectionKind::Album, id) => (Base::Album(id.to_owned()), Some(tr.t("Album"))),
            (CollectionKind::Artist, id) => (Base::Artist(id.to_owned()), Some(tr.t("Künstler"))),
            (CollectionKind::Audiobook, id) => {
                (Base::Audiobook(id.to_owned()), Some(tr.t("Hörbuch")))
            }
        };
        let title = if base == Base::Favourites {
            tr.t("Lieblingssongs")
        } else {
            r.title.clone()
        };
        Some(Entry {
            id: format!("{prefix}{}", base.id()),
            kind: AutoNodeKind::Folder,
            title,
            subtitle,
            art: r.image.as_ref().map(|i| ImageUrls::of(source, i)),
            playable: true,
            track_id: None,
            collection_key: Some(r.key()),
            book: None,
        })
    }

    // ---- the device

    /// The lists that need no network, read from the download directory.
    fn open_device(&self, addr: &Addr, own: Vec<CollectionRef>) {
        let tr = &self.shell.translator;
        let source = self.shell.core.active_source();
        let directory = self
            .shell
            .core
            .active_store()
            .map(|s| s.load_offline(None))
            .unwrap_or_default();
        let rows = |kind: Option<EntityKind>| -> Vec<Entry> {
            let vm = DownloadedVm::new(self.shell.core.clone(), self.shell.locale.clone());
            vm.send(DownloadedIntent::Load);
            let view = vm.view();
            let DownloadedScreen::Loaded { rows } = &view.screen else {
                return Vec::new();
            };
            rows.iter()
                .filter(|r| kind.is_none_or(|k| r.kind == k))
                .map(|r| {
                    let base = if r.kind == EntityKind::Album {
                        Base::Album(r.id.clone())
                    } else {
                        Base::Playlist(r.id.clone())
                    };
                    Entry {
                        id: format!("dl/{}", base.id()),
                        kind: AutoNodeKind::Folder,
                        title: r.title.clone(),
                        subtitle: r.line.clone(),
                        art: r.images.clone(),
                        playable: true,
                        track_id: None,
                        collection_key: Some(base.id()),
                        book: None,
                    }
                })
                .collect()
        };
        let mut f = Fetched::default();
        match &addr.base {
            Base::Downloaded => f.entries = rows(None),
            Base::Playlists => f.entries = rows(Some(EntityKind::Playlist)),
            Base::Albums => f.entries = rows(Some(EntityKind::Album)),
            Base::Library => {
                let plain = |id: Base, title: &str| Entry {
                    id: id.id(),
                    kind: AutoNodeKind::Folder,
                    title: tr.t(title),
                    subtitle: None,
                    art: None,
                    playable: false,
                    track_id: None,
                    collection_key: None,
                    book: None,
                };
                f.entries = vec![
                    plain(Base::Playlists, "Playlists"),
                    plain(Base::Albums, "Alben"),
                ];
            }
            Base::Start => {
                if let Some(source) = &source {
                    f.entries = own
                        .iter()
                        .filter(|r| {
                            matches!(r.kind, CollectionKind::Album | CollectionKind::Playlist)
                                && directory.progress(&r.key()) != Progress::NotLoaded
                        })
                        .take(swiftly_music::start_rules::RecentlyHeard::COUNT)
                        .filter_map(|r| self.recent_entry(&**source, r, true))
                        .collect();
                }
            }
            Base::Album(_) | Base::Playlist(_) | Base::Audiobook(_) => {
                if let Some((collection, tracks)) = device_tracks(&directory, &addr.base) {
                    let locale = self.shell.locale.tag();
                    let collection = titled(tr, &collection);
                    f.title = collection.title.clone();
                    f.entries = match &source {
                        Some(source) => song_entries(&**source, &locale, &addr.key(), &tracks),
                        None => Vec::new(),
                    };
                    f.collection = Some(collection);
                    f.tracks = tracks;
                    f.shuffle_row = matches!(addr.base, Base::Album(_) | Base::Playlist(_));
                }
            }
            // The server alone has these.
            Base::Artists
            | Base::Audiobooks
            | Base::Favourites
            | Base::Artist(_)
            | Base::MixArtist(_)
            | Base::MixGenre(_) => {}
        }
        self.live()
            .lists
            .insert(addr.key(), Data::Ready(Box::new(f)));
        self.ring();
    }

    // ---- playing

    fn play(&self, node: &str) {
        let (addr, shuffle, start) = match parse(node) {
            Some(Target::List(addr)) => (addr, false, 0),
            Some(Target::Shuffle(addr)) => (addr, true, 0),
            Some(Target::Song(addr, place)) => (addr, false, place),
            None => return,
        };
        let (cached, device, run, mix_name) = {
            let live = self.live();
            let cached = match live.lists.get(&addr.key()) {
                Some(Data::Ready(f)) if !f.tracks.is_empty() => {
                    f.collection.clone().map(|c| (c, f.tracks.clone()))
                }
                _ => None,
            };
            let mix_name = match &addr.base {
                Base::MixArtist(id) => live.mix_names.get(id).cloned(),
                _ => None,
            };
            (cached, device_of(&addr, live.online), live.run, mix_name)
        };
        if let Some((collection, tracks)) = cached {
            self.start(collection, tracks, start, shuffle);
            return;
        }
        if device {
            let directory = self
                .shell
                .core
                .active_store()
                .map(|s| s.load_offline(None))
                .unwrap_or_default();
            if let Some((collection, tracks)) = device_tracks(&directory, &addr.base) {
                let collection = titled(&self.shell.translator, &collection);
                self.start(collection, tracks, start, shuffle);
            }
            return;
        }
        // A folder of folders has no songs: it does not end a wish that still waits.
        if !addr.base.holds_songs() {
            return;
        }
        let Some(source) = self.shell.core.active_source() else {
            return;
        };
        let ask = Ask {
            base: addr.base,
            offset: 0,
            own: Vec::new(),
            mix_name,
            favourites_title: self.shell.translator.t("Lieblingssongs"),
        };
        let me = self.clone();
        let wish = self.shell.core.wish_play();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                if let Ok((collection, tracks)) = resolve(&*source, &ask, shuffle).await
                    && me.live().run == run
                    && me.shell.core.still_wished(&wish)
                {
                    me.start(collection, tracks, start, shuffle);
                }
            }));
    }

    fn start(&self, collection: CollectionRef, tracks: Vec<Track>, start: usize, shuffle: bool) {
        let start = if start == 0 {
            first_track(&collection, &tracks, shuffle)
        } else {
            start
        };
        if start >= tracks.len() {
            return;
        }
        self.shell.sink.play(PlayRequest {
            collection,
            tracks,
            start,
            shuffle,
        });
    }
}

/// Whether a list is read from the device.
fn device_of(addr: &Addr, online: bool) -> bool {
    addr.device || !online || addr.base == Base::Downloaded
}

/// The loaded tracks of a downloaded collection, in order.
fn device_tracks(
    directory: &swiftly_music::offline::Directory,
    base: &Base,
) -> Option<(CollectionRef, Vec<Track>)> {
    let key = match base {
        Base::Album(id) => format!("album:{id}"),
        Base::Playlist(id) => format!("playlist:{id}"),
        Base::Audiobook(id) => format!("audiobook:{id}"),
        _ => return None,
    };
    loaded_tracks(directory, &key).map(|(reference, tracks, _)| (reference, tracks))
}

/// A folder that opens `base` and can be played; the collection key is the id of the base.
/// Whole seconds of an optional length.
fn whole(secs: Option<f64>) -> u64 {
    secs.filter(|s| s.is_finite() && *s > 0.0)
        .map_or(0, |s| s.round() as u64)
}

fn folder(
    source: &dyn MusicSource,
    base: Base,
    title: &str,
    subtitle: Option<String>,
    image: Option<&ImageRef>,
) -> Entry {
    Entry {
        id: base.id(),
        kind: AutoNodeKind::Folder,
        title: title.to_owned(),
        subtitle,
        art: image.map(|i| ImageUrls::of(source, i)),
        playable: true,
        track_id: None,
        collection_key: Some(base.id()),
        book: None,
    }
}

fn album_entry(source: &dyn MusicSource, locale: &str, a: &Album) -> Entry {
    let subtitle = artist_names::line(&a.artist_names(), locale);
    folder(
        source,
        Base::Album(a.id.clone()),
        &a.title,
        subtitle,
        a.image.as_ref(),
    )
}

fn artist_entry(source: &dyn MusicSource, tr: &Translator, k: &Artist) -> Entry {
    let subtitle = k
        .album_count
        .filter(|n| *n > 0)
        .map(|n| albums_text(tr, n as usize));
    folder(
        source,
        Base::Artist(k.id.clone()),
        &k.name,
        subtitle,
        k.image.as_ref(),
    )
}

/// One row per song; a row names its song by its place in `tracks`, which is what a play request
/// starts from (a song may stand twice in a playlist).
fn song_entries(
    source: &dyn MusicSource,
    locale: &str,
    list_key: &str,
    tracks: &[Track],
) -> Vec<Entry> {
    tracks
        .iter()
        .enumerate()
        .map(|(place, t)| Entry {
            id: format!("{list_key}/t:{place}"),
            kind: AutoNodeKind::Song,
            title: t.title.clone(),
            subtitle: artist_names::line(&t.artist_names(), locale),
            art: t.image.as_ref().map(|i| ImageUrls::of(source, i)),
            playable: true,
            track_id: Some(t.id.clone()),
            collection_key: None,
            book: None,
        })
        .collect()
}

// ---- the server

/// The tracks a list plays, with what they are played from.
async fn resolve(
    source: &dyn MusicSource,
    ask: &Ask,
    shuffle: bool,
) -> Result<(CollectionRef, Vec<Track>), MusicError> {
    let reference = match &ask.base {
        Base::Album(id) => CollectionRef::new(CollectionKind::Album, id, ""),
        Base::Playlist(id) => CollectionRef::new(CollectionKind::Playlist, id, ""),
        Base::Favourites => CollectionRef::new(CollectionKind::Playlist, FAVOURITES_ID, ""),
        Base::Audiobook(id) => CollectionRef::new(CollectionKind::Audiobook, id, ""),
        Base::Artist(id) => CollectionRef::new(CollectionKind::Artist, id, ""),
        Base::MixArtist(id) => {
            let name = ask.mix_name.clone().unwrap_or_else(|| id.clone());
            let mix = artist_mix(source, id, &name, MIX_SONGS).await?;
            return Ok((
                CollectionRef::new(CollectionKind::Artist, id.clone(), name),
                mix,
            ));
        }
        Base::MixGenre(name) => CollectionRef::new(
            CollectionKind::Playlist,
            format!("mix:g:{}", name.to_lowercase()),
            name,
        ),
        Base::Start
        | Base::Library
        | Base::Downloaded
        | Base::Playlists
        | Base::Albums
        | Base::Artists
        | Base::Audiobooks => return Err(MusicError::Unsupported),
    };
    collection_tracks(source, &reference, shuffle, &ask.favourites_title).await
}

/// One request of the tree, from `ask.offset`.
async fn fetch(source: &dyn MusicSource, ask: &Ask) -> Result<Raw, MusicError> {
    match &ask.base {
        Base::Start => {
            let played = source.recently_heard_albums(PLAYED_COUNT).await?;
            Ok(Raw::Start {
                recents: Home::recent_of(&ask.own, &played),
                mixes: MixSuggestions::standard(&played),
            })
        }
        Base::Library => Ok(Raw::Library {
            audiobooks: source.has_audiobooks().await,
        }),
        Base::Playlists => Ok(Raw::Playlists(source.playlists().await?)),
        Base::Albums => Ok(Raw::Albums(
            source
                .albums(ListQuery {
                    offset: ask.offset,
                    count: ALBUM_PAGE,
                    ..ListQuery::new(AlbumSort::Name)
                })
                .await?,
        )),
        Base::Artists => Ok(Raw::Artists(
            source
                .artists(ListQuery {
                    offset: ask.offset,
                    count: ARTIST_PAGE,
                    ..ListQuery::new(ArtistSort::Name)
                })
                .await?,
        )),
        Base::Audiobooks => Ok(Raw::Audiobooks(source.audiobooks().await?)),
        Base::Artist(id) => {
            let detail = source.artist(id).await?;
            Ok(Raw::ArtistAlbums {
                artist: detail.artist,
                albums: detail.albums,
            })
        }
        Base::Downloaded => Err(MusicError::Unsupported),
        base => {
            let (collection, tracks) = resolve(source, ask, false).await?;
            Ok(Raw::Tracks {
                collection,
                tracks,
                shuffle_row: matches!(base, Base::Album(_) | Base::Playlist(_) | Base::Favourites),
            })
        }
    }
}
