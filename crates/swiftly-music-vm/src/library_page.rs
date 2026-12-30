//! **`LibraryVm`: the library tab.** Capsules (Playlists, Alben, Künstler, Songs; none selected =
//! everything mixed), the pinned rows (Lieblingssongs, Geladen), the sort and paging, over
//! [`swiftly_music::library::Library`].
//!
//! The first frame is what the device remembers (the entity cache, the recent list and the
//! download directory), then the server is asked; a refresh that fails keeps what is shown. One
//! request runs at a time; a change of the sort that arrives meanwhile drops the answer and starts
//! over. Without network the lists show what lies on the device ([`Mode::DeviceOnly`]).
//!
//! The screen is one enum ([`LibraryScreen`]); the capsules, the sort and the pinned rows are the
//! page's other parts and travel in the same view.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Locale, Translator};
use swiftly_music::library::{Capsule, Downloaded, Library, Mode, PinnedRow};
use swiftly_music::library_order::{LibraryEntry, LibrarySort};
use swiftly_music::list_state::{Failure, ListState, Paging};
use swiftly_music::model::{Album, CollectionKind, CollectionRef, Playlist, Track};
use swiftly_music::offline::{Directory, FAVOURITES_KEY};
use swiftly_music::source::{AlbumSort, ListQuery, TrackSort};
use swiftly_music::{MusicLibrary, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_rules::natural_order::StandardCollator;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::list_end::ListEnd;
use crate::play::{
    PlayRequest, PlaySink, enqueue_by_id, request_song_download, start_song_mix, track_by_id,
};
use crate::playlist_edit::is_offline;
use crate::rows::{EntityRow, Marks, entity_row, songs_text};
use crate::sign_in_text::music_error_text;

/// Bits of the parts of [`LibraryVm`].
pub mod library_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The capsules under the title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryCapsule {
    /// Playlists.
    Playlists,
    /// Albums.
    Albums,
    /// Artists.
    Artists,
    /// Songs.
    Songs,
}

impl LibraryCapsule {
    const ALL: [Self; 4] = [Self::Playlists, Self::Albums, Self::Artists, Self::Songs];

    fn core(self) -> Capsule {
        match self {
            Self::Playlists => Capsule::Playlists,
            Self::Albums => Capsule::Albums,
            Self::Artists => Capsule::Artists,
            Self::Songs => Capsule::Songs,
        }
    }

    fn label(self, tr: &Translator) -> String {
        tr.t(match self {
            Self::Playlists => "Playlists",
            Self::Albums => "Alben",
            Self::Artists => "Künstler",
            Self::Songs => "Songs",
        })
    }
}

/// One capsule.
#[derive(Debug, Clone, PartialEq)]
pub struct CapsuleChip {
    /// Which.
    pub capsule: LibraryCapsule,
    /// Its label.
    pub label: String,
    /// It is the selected one.
    pub selected: bool,
}

/// One entry of the sort menu.
#[derive(Debug, Clone, PartialEq)]
pub struct SortChoice {
    /// The sort.
    pub sort: LibrarySort,
    /// Its label.
    pub label: String,
    /// It is the one in use.
    pub selected: bool,
}

/// One entry of the picker of the server's music libraries.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryChoice {
    /// What `SelectLibrary` takes; `None` is "Alle".
    pub id: Option<String>,
    /// "Alle", or the library's name on the server.
    pub name: String,
    /// It is the one in use.
    pub selected: bool,
}

/// What a pinned row opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedKind {
    /// Lieblingssongs.
    Favourites,
    /// Geladen: what lies on the device.
    Downloaded,
}

/// A row pinned above the list.
#[derive(Debug, Clone, PartialEq)]
pub struct PinnedView {
    /// What it opens.
    pub kind: PinnedKind,
    /// "Lieblingssongs" / "Geladen".
    pub title: String,
    /// "12 Songs" once the number is known.
    pub line: Option<String>,
}

/// The list under the capsules, as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryScreen {
    /// Placeholders.
    Loading,
    /// Rows.
    Loaded {
        /// In the order of the sort.
        rows: Vec<EntityRow>,
        /// The end of the list: complete, more, a page on its way, or a page that failed.
        end: ListEnd,
        /// The rows come from the device's memory and the server was not asked yet or is being asked.
        refreshing: bool,
    },
    /// Nothing here (the pinned rows may still show).
    Empty {
        /// "Hier ist noch nichts".
        title: String,
    },
    /// No network and nothing on the device.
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

/// The one part of [`LibraryVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryView {
    /// The four capsules.
    pub capsules: Vec<CapsuleChip>,
    /// The selected capsule; `None` = everything mixed.
    pub selected: Option<LibraryCapsule>,
    /// The sort in use.
    pub sort: LibrarySort,
    /// Its label (the sort bar shows it).
    pub sort_label: String,
    /// The sort menu; empty where there is only one order (the songs of a Subsonic server).
    pub sort_choices: Vec<SortChoice>,
    /// The pinned rows under this capsule.
    pub pinned: Vec<PinnedView>,
    /// The lists show what lies on the device (no network).
    pub device_only: bool,
    /// The quiet line above the list when it shows only what is on the device: "Kein Netz – du siehst nur Geladenes", or
    /// "Du siehst nur Geladenes" when the setting "Nur Heruntergeladenes" is on. `None` otherwise.
    pub note: Option<String>,
    /// How many items the selected capsule holds, from the server's answer; `None` while loading,
    /// on error, offline, with no capsule selected or when the server gave no total.
    pub count: Option<u32>,
    /// The list.
    pub screen: LibraryScreen,
    /// The picker of the server's music libraries, "Alle" first. Empty when there is nothing to
    /// pick: the server has only one, or the lists show only what is on the device.
    pub libraries: Vec<LibraryChoice>,
    /// The button of [`LibraryIntent::ShuffleAll`]: "Zufällig abspielen".
    pub shuffle_label: String,
    /// The songs for it are on their way.
    pub shuffling: bool,
    /// Why nothing plays after [`LibraryIntent::ShuffleAll`]; ends with
    /// [`LibraryIntent::DismissNotice`] or the next try.
    pub notice: Option<String>,
    /// Why the list shows only what was remembered, in words: the last refresh got no answer. `None`
    /// while the first refresh runs, with a refused sign-in, with [`Self::device_only`], and as soon
    /// as the server answers or the network is back.
    pub outage: Option<String>,
}

/// What the screen can ask of [`LibraryVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryIntent {
    /// The tab appears, or the account changed: binds to the active account, paints from the
    /// device, then refreshes. Already bound: refreshes.
    Load,
    /// Pull to refresh.
    Refresh,
    /// "Erneut versuchen".
    Retry,
    /// The setting "Nur Heruntergeladenes" changed: the library shows the device's own, or the server's, at once.
    DownloadedOnlyChanged,
    /// The device's network state; coming back refreshes.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
    /// A tap on a capsule; a second tap on the selected one clears it.
    ToggleCapsule {
        /// Which capsule.
        capsule: LibraryCapsule,
    },
    /// A choice in the sort menu.
    SetSort {
        /// The sort.
        sort: LibrarySort,
    },
    /// A choice in the picker of the music libraries: start page, library and search show only this
    /// one from now on. Remembered for the account.
    SelectLibrary {
        /// [`LibraryChoice::id`]; `None` for all.
        id: Option<String>,
    },
    /// **Everything in random order**: a fresh draw of songs from the whole library (the chosen
    /// music library), however big it is; only what is on the device while the lists show only that,
    /// or when the server cannot be reached.
    ShuffleAll,
    /// [`LibraryView::notice`] was read.
    DismissNotice,
    /// The list reached its end.
    LoadMore,
    /// "Erneut versuchen" at the list end: the page that failed, again.
    RetryMore,
    /// A tap on a song row: plays the songs list from there.
    PlaySong {
        /// The song's id.
        id: String,
    },
    /// **Play next** on a row of the songs list: the song goes right behind the running one.
    SongPlayNext {
        /// The song's id.
        id: String,
    },
    /// **Add to queue** on a row of the songs list: the song goes to the end of the queue.
    SongAddToQueue {
        /// The song's id.
        id: String,
    },
    /// **"Mix zu diesem Song"** on a row of the songs list: a mix of songs like that one.
    SongMix {
        /// The song's id.
        id: String,
    },
    /// **The heart** on a row of the songs list: flips it everywhere (the shared favourite store of
    /// the core, like the album page) and asks the server. A refused heart flips back.
    ToggleFavourite {
        /// The song's id.
        id: String,
    },
    /// **"Laden"** on a row of the songs list: only that song.
    DownloadSong {
        /// The song's id.
        id: String,
    },
    /// **"Download entfernen"** on a row of the songs list.
    RemoveSongDownload {
        /// The song's id.
        id: String,
    },
    /// Something was played: the order by "recently played on this device" follows.
    RecentChanged,
    /// A download finished or was removed: Geladen and the offline lists follow.
    DownloadsChanged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Refresh,
    Songs,
    /// The next page under this capsule; `None` is the mixed list (albums, then artists).
    More(Option<Capsule>),
}

struct Live {
    library: Library,
    source: Option<Arc<dyn MusicSource>>,
    run: u64,
    /// Moves with every change made on the live library; an answer built on an older one is dropped.
    epoch: u64,
    /// Moves with every heart of a song, for the number on the row of the Lieblingssongs.
    heart_flips: u64,
    online: bool,
    busy: Option<Op>,
    /// The end of the list appeared while something else ran, or its page was dropped: it is asked for right after.
    more_waiting: bool,
    refreshed: bool,
    capsule: Option<LibraryCapsule>,
    /// The music libraries of the server, as it last named them.
    libraries: Vec<MusicLibrary>,
    shuffling: bool,
    /// Counts the starts of "shuffle all" and what ends one early: an older answer plays nothing.
    shuffle_run: u64,
    /// [`Marks::loaded`] when the lists of the device were read last.
    loaded: Option<u64>,
    notice: Option<String>,
}

/// How many songs "Zufällig abspielen" draws: many hours of music in one short answer.
pub(crate) const SHUFFLE_SONGS: usize = 200;
/// The id of the queue it starts: the player draws more at its end (`swiftly_queue::radio::WHOLE_LIBRARY`).
pub(crate) const SHUFFLED_SONGS: &str = "songs-shuffled";

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    sink: Arc<dyn PlaySink>,
    translator: Translator,
    locale: String,
    live: Mutex<Live>,
    cell: Cell<LibraryView>,
}

/// The library tab's view model.
pub struct LibraryVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for LibraryVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

fn collator(tag: &str) -> Arc<StandardCollator> {
    Arc::new(
        StandardCollator::new(tag)
            .or_else(|_| StandardCollator::new("en"))
            .unwrap_or_else(|_| unreachable!("the root collation always builds")),
    )
}

pub(crate) fn downloaded_of(directory: &Directory) -> Downloaded {
    let reference_album = |r: &CollectionRef| Album {
        image: r.image.clone(),
        kind: r.album_kind,
        ..Album::new(r.id.clone(), r.title.clone())
    };
    Downloaded {
        albums: directory
            .collections_of(CollectionKind::Album)
            .iter()
            .map(|c| reference_album(&c.reference))
            .collect(),
        playlists: directory
            .collections_of(CollectionKind::Playlist)
            .iter()
            // The favourites have a row of their own in the library.
            .filter(|c| c.reference.key() != FAVOURITES_KEY)
            .map(|c| Playlist {
                image: c.reference.image.clone(),
                ..Playlist::new(c.reference.id.clone(), c.reference.title.clone())
            })
            .collect(),
        songs: directory.files().count(),
        ..Downloaded::default()
    }
    .with_files(directory)
}

impl<T: HttpTransport + 'static> LibraryVm<T> {
    /// A tab that has not loaded; texts and sorting in `locale`. Send [`LibraryIntent::Load`]
    /// when it appears.
    pub fn new(core: MusicCore<T>, locale: Locale, sink: Arc<dyn PlaySink>) -> Self {
        let tag = locale.tag();
        let translator = Translator::new(locale);
        let live = Live {
            library: Library::new(collator(&tag)),
            source: None,
            run: 0,
            epoch: 0,
            heart_flips: 0,
            online: true,
            busy: None,
            more_waiting: false,
            refreshed: false,
            capsule: None,
            libraries: Vec::new(),
            shuffling: false,
            shuffle_run: 0,
            loaded: None,
            notice: None,
        };
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                sink,
                locale: tag,
                cell: Cell::new(LibraryView {
                    capsules: Vec::new(),
                    selected: None,
                    sort: LibrarySort::RecentlyPlayed,
                    sort_label: String::new(),
                    sort_choices: Vec::new(),
                    pinned: Vec::new(),
                    device_only: false,
                    note: None,
                    count: None,
                    screen: LibraryScreen::Loading,
                    libraries: Vec::new(),
                    shuffle_label: String::new(),
                    shuffling: false,
                    notice: None,
                    outage: None,
                }),
                translator,
                live: Mutex::new(live),
            }),
        };
        vm.rebuild();
        let hearts = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |id, on| {
            hearts.upgrade().is_some_and(|shell| {
                Self { shell }.heart_elsewhere(id, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_playlists(move || {
            weak.upgrade().is_some_and(|shell| {
                let me = Self { shell };
                // A tab that never loaded has nothing to refresh.
                if me.live().source.is_some() {
                    me.kick(Op::Refresh);
                }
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
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_playing(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.mark_rows();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_recent(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.send_later(LibraryIntent::RecentChanged);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_library(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.library_chosen();
                true
            })
        });
        vm
    }

    /// Sends an intent of the page's own that reads the disk: not on the thread that caused it. A
    /// tab that never loaded has nothing to follow.
    fn send_later(&self, intent: LibraryIntent) {
        if self.live().source.is_none() {
            return;
        }
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move { me.send(intent) }));
    }

    /// A download moved: the rows on screen show it, and when something became whole or went, what
    /// the page knows of the device is read again.
    fn downloads_moved(&self) {
        let loaded = Marks::of(&self.shell.core).loaded();
        let news = {
            let mut live = self.live();
            live.source.is_some() && live.loaded.replace(loaded) != Some(loaded)
        };
        if news {
            self.send_later(LibraryIntent::DownloadsChanged);
        }
        self.mark_rows();
    }

    /// Only the marks of the rows changed: the list itself stays as it was built.
    fn mark_rows(&self) {
        // Builds and stores go one after the other.
        let live = self.live();
        let marks = Marks::of(&self.shell.core);
        let shown = self.view();
        let LibraryScreen::Loaded { rows, .. } = &shown.screen else {
            return;
        };
        let there = |row: &EntityRow| live.library.is_downloaded(&row.key);
        if rows.iter().all(|row| marks.stand_at(row, there(row))) {
            return;
        }
        let mut view = (*shown).clone();
        if let LibraryScreen::Loaded { rows, .. } = &mut view.screen {
            for row in rows {
                marks.put(row, there(row));
            }
        }
        self.shell.cell.put(view);
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the tab shows now.
    pub fn view(&self) -> Arc<LibraryView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: LibraryIntent) {
        match intent {
            LibraryIntent::Load | LibraryIntent::Refresh | LibraryIntent::Retry => {
                if !self.bind_if_needed() {
                    self.kick(Op::Refresh);
                }
                self.ask_libraries();
            }
            LibraryIntent::SetOnline { online } => {
                let back = {
                    let mut live = self.live();
                    let back = online && !live.online;
                    live.online = online;
                    live.epoch += 1;
                    if back {
                        live.library.reachable_again();
                    }
                    back
                };
                if back || !online {
                    self.kick(Op::Refresh);
                }
                if back {
                    self.ask_libraries();
                }
            }
            LibraryIntent::DownloadedOnlyChanged => {
                self.live().epoch += 1;
                self.kick(Op::Refresh);
            }
            LibraryIntent::ToggleCapsule { capsule } => self.toggle_capsule(capsule),
            LibraryIntent::SetSort { sort }
                if self.live().capsule == Some(LibraryCapsule::Songs) =>
            {
                let Some(order) = track_sort(sort) else {
                    return;
                };
                {
                    let mut live = self.live();
                    let now = live.source.as_ref().map(|s| live.library.song_order(&**s));
                    if now == Some(order) {
                        return;
                    }
                    live.library.set_song_sort(order);
                    live.epoch += 1;
                }
                self.rebuild();
                self.kick(Op::Songs);
            }
            LibraryIntent::SetSort { sort } => {
                {
                    let mut live = self.live();
                    if live.library.sort() == sort {
                        return;
                    }
                    live.library.set_sort(sort);
                    live.epoch += 1;
                    if let Some(source) = live.source.clone() {
                        live.library
                            .restore(&self.shell.core.entity_cache(), &*source);
                    }
                }
                self.rebuild();
                self.kick(Op::Refresh);
            }
            LibraryIntent::SelectLibrary { id } => self.shell.core.select_library(id),
            LibraryIntent::ShuffleAll => self.shuffle_all(),
            LibraryIntent::DismissNotice => {
                self.live().notice = None;
                self.rebuild();
            }
            LibraryIntent::LoadMore => self.load_more(false),
            LibraryIntent::RetryMore => self.load_more(true),
            LibraryIntent::PlaySong { id } => self.play_song(&id),
            LibraryIntent::DownloadSong { id } => {
                request_song_download(&self.shell.core, self.song(&id), true);
            }
            LibraryIntent::RemoveSongDownload { id } => {
                request_song_download(&self.shell.core, self.song(&id), false);
            }
            LibraryIntent::SongPlayNext { id } => self.enqueue_song(&id, true),
            LibraryIntent::SongAddToQueue { id } => self.enqueue_song(&id, false),
            LibraryIntent::SongMix { id } => self.song_mix(&id),
            LibraryIntent::ToggleFavourite { id } => self.toggle_song_heart(&id),
            LibraryIntent::RecentChanged => {
                {
                    let mut live = self.live();
                    // Read under the lock: of two quick plays the later answer stays.
                    let recent = self.recent();
                    live.library.set_played_on_device(&recent);
                    live.epoch += 1;
                }
                self.rebuild();
            }
            LibraryIntent::DownloadsChanged => {
                {
                    let mut live = self.live();
                    let downloaded = self.downloaded();
                    live.library.set_downloaded(downloaded);
                    live.epoch += 1;
                }
                self.rebuild();
            }
        }
    }

    /// The setting "Nur Heruntergeladenes": the library behaves as without network.
    fn downloaded_only(&self) -> bool {
        self.shell.core.settings().part().downloaded_only
    }

    fn recent(&self) -> Vec<CollectionRef> {
        self.shell
            .core
            .active_store()
            .map(|s| s.load_recent())
            .unwrap_or_default()
    }

    fn downloaded(&self) -> Downloaded {
        self.shell
            .core
            .active_store()
            .map(|s| downloaded_of(&s.load_offline(None)))
            .unwrap_or_default()
    }

    fn toggle_capsule(&self, capsule: LibraryCapsule) {
        let songs_wanted = {
            let mut live = self.live();
            live.capsule = (live.capsule != Some(capsule)).then_some(capsule);
            live.more_waiting = false;
            capsule == LibraryCapsule::Songs
                && live.capsule.is_some()
                && live.library.shelf(Some(Capsule::Songs)).is_loading()
        };
        self.rebuild();
        if songs_wanted {
            self.kick(Op::Songs);
        }
    }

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
        let (recent, downloaded) = (self.recent(), self.downloaded());
        {
            let mut live = self.live();
            live.run += 1;
            live.epoch += 1;
            live.busy = None;
            live.more_waiting = false;
            live.refreshed = false;
            live.library = Library::new(collator(&self.shell.locale));
            live.library.set_played_on_device(&recent);
            live.library.set_downloaded(downloaded);
            if let Some(source) = &active {
                live.library
                    .restore(&self.shell.core.entity_cache(), &**source);
            }
            live.libraries.clear();
            live.shuffling = false;
            live.shuffle_run += 1;
            live.notice = None;
            live.source = active.clone();
        }
        self.rebuild();
        if active.is_some() {
            self.kick(Op::Refresh);
        }
        true
    }

    /// Asks which music libraries the server has, for the picker. A failure keeps the last answer. A
    /// remembered choice the server no longer has (or has as its only one) goes back to "Alle".
    fn ask_libraries(&self) {
        let source = {
            let live = self.live();
            if !live.online {
                return;
            }
            live.source.clone()
        };
        let Some(source) = source else {
            return;
        };
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let Ok(libraries) = source.libraries().await else {
                    return;
                };
                {
                    let mut live = me.live();
                    if !live
                        .source
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &source))
                    {
                        return;
                    }
                    live.libraries.clone_from(&libraries);
                }
                me.rebuild();
                me.shell.core.libraries_seen(&source, &libraries);
            }));
    }

    /// Another music library was chosen: its remembered lists (or placeholders) are on screen at
    /// once, then the server is asked. Sort and capsule stay.
    fn library_chosen(&self) {
        {
            let mut live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            live.run += 1;
            live.epoch += 1;
            live.busy = None;
            live.more_waiting = false;
            live.refreshed = false;
            live.shuffling = false;
            live.shuffle_run += 1;
            live.library
                .restore(&self.shell.core.entity_cache(), &*source);
        }
        self.rebuild();
        self.kick(Op::Refresh);
    }

    /// Starts `op` unless one runs (then the answer of the running one is dropped when it is
    /// stale, and the refresh starts again).
    fn kick(&self, op: Op) {
        let (source, mut library, run, epoch, online, capsule) = {
            let mut live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            if live.busy.is_some() {
                return;
            }
            live.busy = Some(op);
            (
                source,
                live.library.clone(),
                live.run,
                live.epoch,
                live.online && !self.downloaded_only(),
                live.capsule,
            )
        };
        self.rebuild();
        let me = self.clone();
        let cache = self.shell.core.entity_cache();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                match op {
                    Op::Refresh => {
                        library.refresh(&*source, &cache, online).await;
                        if online {
                            me.shell
                                .core
                                .login_seen(&source, library.refused().or(library.unreached()));
                        }
                        if capsule == Some(LibraryCapsule::Songs) {
                            library.refresh_songs(&*source, &cache, online).await;
                        }
                    }
                    Op::Songs => library.refresh_songs(&*source, &cache, online).await,
                    Op::More(capsule) => {
                        library.load_more(capsule, &*source, &cache).await;
                    }
                }
                let (stale, songs_waiting, more_waiting) = {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    live.busy = None;
                    let stale = if live.epoch == epoch {
                        // The count may have arrived since this answer's copy was made.
                        library.set_favourites(live.library.favourites());
                        live.library = library;
                        live.refreshed = true;
                        false
                    } else {
                        live.more_waiting |= matches!(op, Op::More(_));
                        true
                    };
                    // Songs asked for while this op ran were turned away by `busy`: ask for them now. Not after a
                    // songs load itself, so a failed one does not ask again and again.
                    let songs_waiting = !matches!(op, Op::Songs)
                        && live.capsule == Some(LibraryCapsule::Songs)
                        && live.library.shelf(Some(Capsule::Songs)).is_loading();
                    let more_waiting =
                        !stale && !songs_waiting && std::mem::take(&mut live.more_waiting);
                    (stale, songs_waiting, more_waiting)
                };
                me.rebuild();
                if op == Op::Refresh && online && !stale {
                    me.count_favourites(source, run);
                }
                if stale {
                    me.kick(Op::Refresh);
                } else if songs_waiting {
                    me.kick(Op::Songs);
                } else if more_waiting {
                    me.load_more(false);
                }
            }));
    }

    /// The number on the row of the Lieblingssongs, once the lists are shown. A nicety: a failure
    /// leaves what stands there.
    fn count_favourites(&self, source: Arc<dyn MusicSource>, run: u64) {
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                loop {
                    let flips = me.live().heart_flips;
                    let Ok(list) = source.favourite_tracks().await else {
                        return;
                    };
                    let mut live = me.live();
                    // Another account or another library was chosen meanwhile.
                    if live.run != run {
                        return;
                    }
                    // A heart changed while the server counted: nobody knows whether it is in.
                    if live.heart_flips == flips {
                        live.library.set_favourites(Some(list.len()));
                        break;
                    }
                }
                me.rebuild();
            }));
    }

    /// The next page under the selected capsule; `retry` first re-arms a page that failed.
    fn load_more(&self, retry: bool) {
        let (capsule, more) = {
            let mut live = self.live();
            let capsule = live.capsule.map(LibraryCapsule::core);
            if retry {
                live.library.retry_paging(capsule);
            }
            let more = live.library.has_more(capsule);
            // The list tells its end only once: what is asked for now must not be forgotten.
            if more && live.busy.is_some_and(|op| op != Op::More(capsule)) {
                live.more_waiting = true;
            }
            (capsule, more)
        };
        if more {
            self.kick(Op::More(capsule));
        } else if retry {
            self.rebuild();
        }
    }

    fn play_song(&self, id: &str) {
        let request = {
            let live = self.live();
            let tracks: Vec<_> = live
                .library
                .shelf(Some(Capsule::Songs))
                .items()
                .iter()
                .filter_map(|e| match e {
                    LibraryEntry::Track(t) => Some(t.clone()),
                    _ => None,
                })
                .collect();
            let Some(start) = tracks.iter().position(|t| t.id == id) else {
                return;
            };
            PlayRequest {
                collection: CollectionRef::new(
                    CollectionKind::Playlist,
                    "songs",
                    self.shell.translator.t("Songs"),
                ),
                tracks,
                start,
                shuffle: false,
            }
        };
        self.shell.sink.play(request);
    }

    fn shuffle_all(&self) {
        let device_only = self.downloaded_only();
        let (source, run) = {
            let mut live = self.live();
            if live.shuffling {
                return;
            }
            live.notice = None;
            let source = live.source.clone().filter(|_| live.online && !device_only);
            live.shuffling = source.is_some();
            live.shuffle_run += 1;
            (source, live.shuffle_run)
        };
        self.rebuild();
        let Some(source) = source else {
            self.play_shuffled("songs", self.songs_on_device());
            return;
        };
        let me = self.clone();
        let wish = self.shell.core.wish_play();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let answer = source
                    .tracks(ListQuery {
                        count: SHUFFLE_SONGS,
                        ..ListQuery::new(TrackSort::Random)
                    })
                    .await;
                {
                    let mut live = me.live();
                    // Another account or another library was chosen meanwhile.
                    if live.shuffle_run != run {
                        return;
                    }
                    live.shuffling = false;
                }
                if !me.shell.core.still_wished(&wish) {
                    me.rebuild();
                    return;
                }
                match answer {
                    Ok(page) => {
                        let mut tracks = page.items;
                        me.shell.core.heart_overlay(&mut tracks);
                        me.play_shuffled(SHUFFLED_SONGS, tracks);
                    }
                    Err(error) => {
                        let on_device = me.songs_on_device();
                        if is_offline(&error) && !on_device.is_empty() {
                            me.play_shuffled("songs", on_device);
                        } else {
                            me.live().notice = Some(music_error_text(&me.shell.translator, &error));
                            me.rebuild();
                        }
                    }
                }
            }));
    }

    /// Every song that lies on the device, without the parts of audiobooks.
    fn songs_on_device(&self) -> Vec<Track> {
        let Some(store) = self.shell.core.active_store() else {
            return Vec::new();
        };
        store
            .offline_cached()
            .files()
            .map(|f| f.track.clone())
            .filter(|t| !t.is_audiobook_part)
            .collect()
    }

    /// `id`: [`SHUFFLED_SONGS`] for a draw from the server's library, `songs` for what lies on the device, which is all there is.
    fn play_shuffled(&self, id: &str, tracks: Vec<Track>) {
        let tr = &self.shell.translator;
        if tracks.is_empty() {
            self.live().notice = Some(tr.t("Hier ist noch nichts"));
            self.rebuild();
            return;
        }
        self.rebuild();
        self.shell.sink.play(PlayRequest {
            collection: CollectionRef::new(CollectionKind::Playlist, id, tr.t("Songs")),
            tracks,
            start: 0,
            shuffle: true,
        });
    }

    fn toggle_song_heart(&self, id: &str) {
        let (source, on) = {
            let live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            let shelf = live.library.shelf(Some(Capsule::Songs));
            let Some(track) = shelf.items().iter().find_map(|e| match e {
                LibraryEntry::Track(t) if t.id == id => Some(t),
                _ => None,
            }) else {
                return;
            };
            (source, !track.favourite)
        };
        // The core announces to every screen, this one included (outside the lock), and flips back
        // when the server refuses.
        self.live().notice = None;
        let me = self.clone();
        self.shell
            .core
            .toggle_track_heart(source, id, on, move |error| {
                me.live().notice = Some(music_error_text(&me.shell.translator, &error));
                me.rebuild();
            });
    }

    /// Another screen (or this one) changed the heart of a song.
    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            let changed = live.library.set_track_heart(id, on);
            if changed {
                live.epoch += 1;
            }
            // Every announcement is one heart that changed, or went back after a refusal.
            live.heart_flips += 1;
            let count = live.library.favourites();
            let now = count.map(|n| if on { n + 1 } else { n.saturating_sub(1) });
            live.library.set_favourites(now);
            changed || now != count
        };
        if changed {
            self.rebuild();
        }
    }

    fn enqueue_song(&self, id: &str, next: bool) {
        let live = self.live();
        let shelf = live.library.shelf(Some(Capsule::Songs));
        let tracks = shelf.items().iter().filter_map(|e| match e {
            LibraryEntry::Track(t) => Some(t),
            _ => None,
        });
        enqueue_by_id(&*self.shell.sink, tracks, id, next);
    }

    /// The song with this id in the songs list.
    fn song(&self, id: &str) -> Option<Track> {
        let live = self.live();
        let shelf = live.library.shelf(Some(Capsule::Songs));
        let tracks = shelf.items().iter().filter_map(|e| match e {
            LibraryEntry::Track(t) => Some(t),
            _ => None,
        });
        track_by_id(tracks, id)
    }

    fn song_mix(&self, id: &str) {
        let track = self.song(id);
        self.live().notice = None;
        self.rebuild();
        let me = self.clone();
        start_song_mix(
            &self.shell.core,
            self.shell.core.active_source(),
            Arc::clone(&self.shell.sink),
            &self.shell.translator,
            track,
            move |notice| {
                me.live().notice = Some(notice);
                me.rebuild();
            },
        );
    }

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

/// The songs' order for an entry of the sort menu; the orders of the other lists have none.
fn track_sort(sort: LibrarySort) -> Option<TrackSort> {
    match sort {
        LibrarySort::Recent | LibrarySort::Artist | LibrarySort::Year => None,
        LibrarySort::RecentlyPlayed => Some(TrackSort::RecentlyPlayed),
        LibrarySort::RecentlyAdded => Some(TrackSort::New),
        LibrarySort::Name => Some(TrackSort::Name),
    }
}

/// The order in use and the menu of the songs: only what the server can sort by; no menu when that
/// is one order.
fn song_sorts(live: &Live) -> (LibrarySort, Vec<LibrarySort>) {
    let Some(source) = live.source.as_ref() else {
        return (LibrarySort::Name, Vec::new());
    };
    let entry = |s: TrackSort| match s {
        TrackSort::RecentlyPlayed => LibrarySort::RecentlyPlayed,
        TrackSort::New => LibrarySort::RecentlyAdded,
        _ => LibrarySort::Name,
    };
    let orders = live.library.song_orders(&**source);
    let menu = if orders.len() > 1 {
        orders.into_iter().map(entry).collect()
    } else {
        Vec::new()
    };
    (entry(live.library.song_order(&**source)), menu)
}

/// The order in use and the menu of the other lists. Only albums know an artist and a year, and only
/// where the server can sort by them: it pages, so the device cannot do it alone.
fn list_sorts(live: &Live) -> (LibrarySort, Vec<LibrarySort>) {
    let mut menu = vec![
        LibrarySort::Recent,
        LibrarySort::RecentlyPlayed,
        LibrarySort::RecentlyAdded,
        LibrarySort::Name,
    ];
    let sort = live.library.sort();
    if live.capsule == Some(LibraryCapsule::Albums)
        && let Some(source) = live.source.as_ref()
    {
        let can = source.capabilities().album_sorts;
        if can.contains(&AlbumSort::Artist) {
            menu.push(LibrarySort::Artist);
        }
        if can.contains(&AlbumSort::Year) {
            menu.push(LibrarySort::Year);
        }
    }
    // An order of the albums leaves the other lists by name.
    let shown = if menu.contains(&sort) {
        sort
    } else {
        LibrarySort::Name
    };
    (shown, menu)
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> LibraryView {
    let tr = &shell.translator;
    let capsule = live.capsule.map(LibraryCapsule::core);
    let (sort, sorts) = if live.capsule == Some(LibraryCapsule::Songs) {
        song_sorts(live)
    } else {
        list_sorts(live)
    };
    let sort_label = |s: LibrarySort| {
        tr.t(match s {
            LibrarySort::Recent => "Zuletzt",
            LibrarySort::RecentlyPlayed => "Zuletzt gehört",
            LibrarySort::RecentlyAdded => "Zuletzt hinzugefügt",
            LibrarySort::Name => "Name",
            LibrarySort::Artist => "Künstler",
            LibrarySort::Year => "Jahr",
        })
    };
    let retry_label = tr.t("Erneut versuchen");
    let marks = Marks::of(&shell.core);
    let screen = match &live.source {
        None => LibraryScreen::Loading,
        Some(source) => match live.library.shelf(capsule) {
            ListState::Loading => LibraryScreen::Loading,
            ListState::Empty => LibraryScreen::Empty {
                title: tr.t("Hier ist noch nichts"),
            },
            // The setting is on and the device holds nothing of this kind: there is a network, so not "Kein Netz".
            ListState::Offline if live.online && live.library.mode() == Mode::DeviceOnly => {
                LibraryScreen::Empty {
                    title: tr.t("Hier ist noch nichts"),
                }
            }
            ListState::Offline => LibraryScreen::Offline {
                title: tr.t("Kein Netz"),
                retry_label,
            },
            ListState::Failed(failure) => LibraryScreen::Failed {
                message: match failure {
                    Failure::Error(error) => music_error_text(tr, &error),
                    Failure::TimedOut => tr.t("Die Titel kommen gerade nicht an."),
                },
                retry_label,
            },
            ListState::Loaded { items, .. } => LibraryScreen::Loaded {
                rows: items
                    .iter()
                    .map(|e| {
                        let mut row = entity_row(&**source, tr, &shell.locale, e);
                        let on_device = live.library.is_downloaded(&row.key);
                        marks.put(&mut row, on_device);
                        row
                    })
                    .collect(),
                end: ListEnd::of(
                    tr,
                    match (live.library.paging(capsule), live.busy) {
                        (Paging::More(at), Some(Op::More(_))) => Paging::Loading(at),
                        (Paging::More(at), Some(_)) if live.more_waiting => Paging::Loading(at),
                        (paging, _) => paging,
                    },
                ),
                refreshing: live.busy.is_some() || !live.refreshed,
            },
        },
    };
    let outage = live
        .library
        .unreached()
        .filter(|_| matches!(screen, LibraryScreen::Loaded { .. }))
        .map(|e| music_error_text(tr, e))
        .filter(|text| !text.is_empty());
    LibraryView {
        capsules: LibraryCapsule::ALL
            .iter()
            .map(|c| CapsuleChip {
                capsule: *c,
                label: c.label(tr),
                selected: live.capsule == Some(*c),
            })
            .collect(),
        selected: live.capsule,
        sort,
        sort_label: sort_label(sort),
        sort_choices: sorts
            .into_iter()
            .map(|s| SortChoice {
                sort: s,
                label: sort_label(s),
                selected: s == sort,
            })
            .collect(),
        pinned: live
            .library
            .pinned(capsule)
            .into_iter()
            .map(|row| match row {
                PinnedRow::Favourites { count } => PinnedView {
                    kind: PinnedKind::Favourites,
                    title: tr.t("Lieblingssongs"),
                    line: count.map(|n| songs_text(tr, n)),
                },
                PinnedRow::Downloaded { songs } => PinnedView {
                    kind: PinnedKind::Downloaded,
                    title: tr.t("Geladen"),
                    line: Some(songs_text(tr, songs)),
                },
            })
            .collect(),
        device_only: live.library.mode() == Mode::DeviceOnly,
        note: (live.library.mode() == Mode::DeviceOnly).then(|| {
            tr.t(if live.online {
                "Du siehst nur Geladenes"
            } else {
                "Kein Netz – du siehst nur Geladenes"
            })
        }),
        count: live.library.count(capsule),
        screen,
        libraries: library_choices(tr, live),
        shuffle_label: tr.t("Zufällig abspielen"),
        shuffling: live.shuffling,
        notice: live.notice.clone(),
        outage,
    }
}

fn library_choices(tr: &Translator, live: &Live) -> Vec<LibraryChoice> {
    let Some(source) = &live.source else {
        return Vec::new();
    };
    if live.libraries.len() < 2 || live.library.mode() == Mode::DeviceOnly {
        return Vec::new();
    }
    let chosen = source.selected_library();
    let all = LibraryChoice {
        id: None,
        name: tr.t("Alle"),
        selected: chosen.is_none(),
    };
    std::iter::once(all)
        .chain(live.libraries.iter().map(|l| LibraryChoice {
            selected: chosen.as_deref() == Some(l.id.as_str()),
            id: Some(l.id.clone()),
            name: l.name.clone(),
        }))
        .collect()
}
