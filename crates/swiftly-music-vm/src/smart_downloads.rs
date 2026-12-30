//! **`SmartDownloadsVm`: smart downloads and the download manager they run on.**
//!
//! The user picks a size (5, 10, 25, 50 or 100 GB) and which kinds of songs may be kept
//! (Lieblingssongs, zuletzt gehört, oft gehört, neu hinzugefügt) in the settings
//! ([`crate::MusicSettingsVm`]). This view model
//!
//! * owns the offline manager ([`Offline`]) of the active account, over its saved directory, and
//!   the smart machine ([`SmartMachine`], one state enum, see `swiftly_music::offline::smart`);
//! * asks the server for the candidates (favourites; the albums heard last, most and added last,
//!   opened song by song until the budget is covered), runs the planner and makes the plan the
//!   manager's smart set; what falls out of the plan is evicted, songs of the user's own downloads
//!   are never touched;
//! * follows the settings (a change plans again; "only over Wi-Fi" goes to the manager) and the
//!   facts the host reports (network, free space, the transfers);
//! * hands the host the commands of the manager ([`SmartDownloadsVm::take_commands`]): load this
//!   address to this path, cancel, delete. The directory is saved here, on the manager's `Save`.
//!
//! It is also **the one host of the user's own downloads**: "Laden" on an album, a playlist or a
//! song and "Download entfernen" come in as intents ([`SmartDownloadsIntent::DownloadCollection`]
//! and friends) or, from the screens, as [`DownloadRequest`]s through the core, and after every
//! change the picture of all download states goes to the core
//! ([`MusicCore::downloads`](crate::MusicCore::downloads)), so every album page, song row and the
//! Geladen page shows the same truth.
//!
//! The host's loop: send [`SmartDownloadsIntent::Refresh`] at start and whenever a song was heard or
//! the user's downloads changed, report the network, the free space and every transfer, and after
//! every change of [`SmartDownloadsVm::version`] run what [`SmartDownloadsVm::take_commands`] gives.

use std::io::Read;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::AccountKey;
use swiftly_music::lrclib::LrcLibClient;
use swiftly_music::lyrics_lookup::LyricsLookup;
use swiftly_music::model::{Album, CollectionKind, CollectionRef, Playlist, Track};
use swiftly_music::offline::{
    Command, DiskFile, DownloadRoutes, Event, FAVOURITES_ID, FAVOURITES_KEY, FailKind, HEAD_BYTES,
    Intent, Notice, Offline, SmartBudget, SmartCandidates, SmartCommand, SmartEvent, SmartKind,
    SmartMachine, SmartSettings, SmartState, SmartUse, apply_intent, is_ours, plan, refusal,
    track_bytes,
};
use swiftly_music::persist::AccountStore;
use swiftly_music::source::{MusicError, MusicSource, PlayRoute};
use swiftly_net::{ErrorKind, HttpTransport};
use swiftly_queue::network::Connection;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::{DownloadRequest, MusicCore};
use crate::host::{Sleeper, SleeperTimer};
use crate::playlist_edit::is_offline;
use crate::settings::MusicSettingsPart;
use crate::sign_in_text::music_error_text;
use crate::tracklist::favourites_playlist;
use crate::view::{Now, system_now};

/// Bits of the parts of [`SmartDownloadsVm`].
pub mod smart_downloads_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// How many rounds of "tell the machine the facts, apply what it asks" one call may take.
const MAX_ROUNDS: usize = 6;

/// An error text a server sent in place of a song is never bigger than this.
const ERROR_TEXT_BYTES: u64 = 64 * 1024;

/// How long a look at the playlists on the device holds (a quarter of an hour).
const SYNC_EVERY_MS: i64 = 15 * 60 * 1_000;

/// How long after a play or a heart the smart set is planned again.
const PLAN_AFTER_SECONDS: f64 = 3.0;

/// One size the picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartBudgetChoice {
    /// The size.
    pub budget: SmartBudget,
    /// "Aus", "5 GB" ...
    pub label: String,
    /// The one in force.
    pub selected: bool,
}

/// One kind of songs, a switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartKindChoice {
    /// The kind.
    pub kind: SmartKind,
    /// "Lieblingssongs" ...
    pub label: String,
    /// Whether it may load.
    pub on: bool,
}

/// The one part of [`SmartDownloadsVm`]: the page "Smart Downloads".
#[derive(Debug, Clone, PartialEq)]
pub struct SmartDownloadsView {
    /// "Smart Downloads".
    pub title: String,
    /// Where it is.
    pub state: SmartState,
    /// The state in words: "Lädt 3 von 40 Songs".
    pub status: String,
    /// What the user chose.
    pub settings: SmartSettings,
    /// The sizes, "Aus" first.
    pub budget_choices: Vec<SmartBudgetChoice>,
    /// The kinds in the order of their priority.
    pub kind_choices: Vec<SmartKindChoice>,
    /// The budget in bytes; 0 when off.
    pub budget_bytes: u64,
    /// Bytes the smart songs take on the device.
    pub auto_bytes: u64,
    /// Bytes of the user's own downloads: shown for information, never part of the budget.
    pub manual_bytes: u64,
    /// **Everything on the device**, the user's own and the smart songs: the one storage line of
    /// the settings ("Speicher", next to "Alles entfernen").
    pub used_bytes: u64,
    /// "Speicher".
    pub used_label: String,
    /// A notice of the manager for the user ("Nicht genug Speicherplatz."), until dismissed or
    /// the next request.
    pub notice: Option<String>,
    /// Songs of the smart set on the device.
    pub songs_done: usize,
    /// Songs in the smart set.
    pub songs_total: usize,
    /// `auto_bytes` of `budget_bytes`, 0..=1 (0 when off).
    pub fraction: f64,
    /// "Eigene Downloads".
    pub manual_label: String,
    /// The explanation under the picker.
    pub footer: String,
    /// "Was geladen wird".
    pub kinds_title: String,
    /// "Speichergrenze".
    pub budget_title: String,
}

/// What the screen and the host can tell the view model.
#[derive(Debug, Clone, PartialEq)]
pub enum SmartDownloadsIntent {
    /// Plan again: at start, when the app comes to the front, after a song was heard, after the
    /// user's downloads changed. Loading that an error stopped goes on.
    Refresh,
    /// The device's free bytes (`None` when it cannot tell). Below 2 GB loading pauses.
    SetFreeSpace(Option<u64>),
    /// The network changed; `now` is seconds on a steady clock.
    NetworkChanged {
        /// The line.
        connection: Connection,
        /// Seconds on a steady clock.
        now: f64,
    },
    /// The timer of a `WakeAt` command fired.
    Tick {
        /// Seconds on the same steady clock.
        now: f64,
    },
    /// A transfer got further.
    TransferProgress {
        /// The transfer of the `Download` command.
        transfer: u64,
        /// Bytes so far.
        done: u64,
        /// Bytes expected.
        total: Option<u64>,
    },
    /// A transfer finished and the file lies at its path.
    TransferFinished {
        /// The transfer.
        transfer: u64,
        /// Size of the file.
        size: u64,
    },
    /// A transfer failed.
    TransferFailed {
        /// The transfer.
        transfer: u64,
        /// For good (the server refused) or for now (the line broke).
        permanent: bool,
    },
    /// A loaded file is gone from the disk.
    FileMissing {
        /// The track.
        track_id: String,
    },
    /// The answer to the `ListFolder` command: the files in the account's folder. The manager
    /// takes over whole files of wanted songs and deletes the strays and half-loaded ones of its
    /// own kind. Send it only when the listing worked.
    FolderListed {
        /// The files, no sub folders.
        files: Vec<DiskFile>,
    },
    /// Transfers of an earlier run of the app that the system still loads. Send it right before
    /// [`FolderListed`](Self::FolderListed): what is still wanted goes on, the rest is cancelled.
    TransfersAlive {
        /// Transfer and path of the `Download` command that started each.
        transfers: Vec<(u64, String)>,
    },
    /// The app went to the background (`true`) or came back: in the background a whole batch of
    /// songs is handed out at once.
    Background(bool),
    /// The system loads for the host, also while the app sleeps (a background session): the user's
    /// own songs are handed out as a batch in the front already. Said once, at start.
    HandAhead(bool),
    /// "Alles Geladene entfernen": every file of the account goes, the user's own downloads and the
    /// smart ones, and the running transfers stop. The smart budget stays as it is; the smart set is
    /// planned again only with the next [`Refresh`](Self::Refresh).
    RemoveAll,
    /// **"Laden" on an album or a playlist** whose tracks are not at hand: the server is asked for
    /// them, then the collection is marked for loading. The free space and the clock are the
    /// view model's own.
    DownloadCollection {
        /// Album, playlist or audiobook.
        reference: CollectionRef,
    },
    /// **"Laden" in a song's menu**: the server is asked for the song, then it loads on its own.
    DownloadSong {
        /// The track id.
        id: String,
    },
    /// "Download entfernen" on an album or a playlist ([`CollectionRef::key`]).
    RemoveCollection {
        /// The key.
        key: String,
    },
    /// "Download entfernen" on a song loaded on its own.
    RemoveSong {
        /// The track id.
        id: String,
    },
    /// The notice was read.
    DismissNotice,
}

/// The manager's address of a song, over the source, in the quality the user wants for downloads.
struct Routes<'a>(&'a dyn MusicSource, Option<u32>);

impl DownloadRoutes for Routes<'_> {
    fn route_for(&self, track: &Track) -> Option<PlayRoute> {
        self.0.download_route(track, self.1)
    }

    fn cover_url(&self, image: &swiftly_music::model::ImageRef) -> Option<String> {
        self.0.image_url(image, swiftly_music::offline::COVER_EDGE)
    }
}

/// Everything of one account's downloads.
struct Engine {
    account: AccountKey,
    source: Arc<dyn MusicSource>,
    store: Arc<AccountStore>,
    offline: Offline,
    machine: SmartMachine,
    /// The highest rate for downloads, `None` = original.
    max_kbps: Option<u32>,
    free_space: Option<u64>,
    /// For the host, in order.
    pending: Vec<Command>,
    /// Names this engine, so the answer of a plan for an earlier account is ignored.
    generation: u64,
    /// The last save of the directory failed: try again with the next batch.
    unsaved: bool,
    /// The last notice of the manager for the user.
    notice: Option<Notice>,
    /// Why the songs of the last "Laden" did not come from the server, in words.
    unanswered: Option<String>,
}

impl Engine {
    /// The user asked for something new or read the notice: the old words go.
    fn read(&mut self) {
        self.notice = None;
        self.unanswered = None;
    }
}

struct Live {
    engine: Option<Engine>,
    generation: u64,
    /// Names the running look at the playlists; the answers of an older one are dropped.
    sync_run: u64,
    /// When the playlists were looked at last (`None`: not yet, or it did not get through).
    synced_at: Option<i64>,
    /// Names the last wish to plan soon; an older one that wakes up does nothing.
    soon: u64,
    /// The timer of the lyrics lookups; `None`: the host only loads files.
    lyrics_timer: Option<Arc<dyn Sleeper>>,
    /// The app is in the background; kept here for the engine of the next account.
    background: bool,
    /// The system loads for the host ([`SmartDownloadsIntent::HandAhead`]); kept for the same reason.
    hand_ahead: bool,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    now: Now,
    live: Mutex<Live>,
    cell: Cell<SmartDownloadsView>,
}

/// The view model of the smart downloads and their manager.
pub struct SmartDownloadsVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for SmartDownloadsVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> SmartDownloadsVm<T> {
    /// The page on the core's active account. Send [`SmartDownloadsIntent::Refresh`] when the app
    /// starts.
    pub fn new(core: MusicCore<T>, locale: Locale) -> Self {
        Self::with_clock(core, locale, system_now())
    }

    /// Like [`new`](Self::new) with a clock of its own (tests).
    pub fn with_clock(core: MusicCore<T>, locale: Locale, now: Now) -> Self {
        let translator = Translator::new(locale);
        let part = core.settings().part();
        let cell = Cell::new(build_view(&translator, None, None, &part.smart));
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                translator,
                now,
                live: Mutex::new(Live {
                    engine: None,
                    generation: 0,
                    sync_run: 0,
                    synced_at: None,
                    soon: 0,
                    lyrics_timer: None,
                    background: false,
                    hand_ahead: false,
                }),
                cell,
            }),
        };
        let weak: Weak<Shell<T>> = Arc::downgrade(&vm.shell);
        vm.shell.core.settings().listen(move |part| {
            let Some(shell) = weak.upgrade() else {
                return false;
            };
            Self { shell }.settings_changed(part);
            true
        });
        // The screens' "Laden" and "Download entfernen" come through the core.
        let weak: Weak<Shell<T>> = Arc::downgrade(&vm.shell);
        vm.shell.core.set_download_handler(move |request| {
            let Some(shell) = weak.upgrade() else {
                return false;
            };
            Self { shell }.request(request);
            true
        });
        // A heart changed: downloaded favourites are looked at again at the next refresh.
        let weak: Weak<Shell<T>> = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |_, _| {
            let Some(shell) = weak.upgrade() else {
                return false;
            };
            let me = Self { shell };
            let mut live = me.live();
            if live
                .engine
                .as_ref()
                .is_some_and(|e| e.offline.directory().collection(FAVOURITES_KEY).is_some())
            {
                live.synced_at = None;
            }
            true
        });
        // A playlist was edited in the app: the ones on the device follow at once.
        let weak: Weak<Shell<T>> = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_playlists(move || {
            let Some(shell) = weak.upgrade() else {
                return false;
            };
            let me = Self { shell };
            me.sync_playlists(&mut me.live());
            true
        });
        vm.publish();
        vm
    }

    /// **Plans again by itself a moment after something was played or a heart changed**, once
    /// however often that happens (a heart tapped three times plans once). Nothing is asked while
    /// nobody uses the app. From then on a song that was loaded brings its lyrics along too.
    pub fn follow_listening(&self, sleeper: &Arc<dyn Sleeper>) {
        self.live().lyrics_timer = Some(Arc::clone(sleeper));
        let (weak, timer) = (Arc::downgrade(&self.shell), Arc::clone(sleeper));
        self.shell.core.listen_hearts(move |_, _| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.refresh_soon(&*timer);
                true
            })
        });
        let (weak, timer) = (Arc::downgrade(&self.shell), Arc::clone(sleeper));
        self.shell.core.listen_recent(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.refresh_soon(&*timer);
                true
            })
        });
    }

    fn refresh_soon(&self, sleeper: &dyn Sleeper) {
        let run = {
            let mut live = self.live();
            live.soon += 1;
            live.soon
        };
        let sleep = sleeper.sleep(PLAN_AFTER_SECONDS);
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                sleep.await;
                let newest = me.live().soon == run;
                if newest {
                    me.send(SmartDownloadsIntent::Refresh);
                }
            }));
    }

    /// A request of a screen (through the core): the tracks are at hand, nothing to ask the server.
    fn request(&self, request: DownloadRequest) {
        let intent = match request {
            DownloadRequest::Collection { reference, tracks } => {
                self.collection_ready(None, reference, tracks);
                return;
            }
            DownloadRequest::Song { track } => {
                self.song_ready(None, track);
                return;
            }
            DownloadRequest::Songs { tracks } => {
                self.user_intents(None, |engine, now| {
                    tracks
                        .into_iter()
                        .map(|track| Intent::AddSong {
                            track,
                            free_space: engine.free_space,
                            now,
                        })
                        .collect()
                });
                return;
            }
            DownloadRequest::RemoveSongs { ids } => {
                self.user_intents(None, |_, _| {
                    ids.into_iter()
                        .map(|id| Intent::RemoveSong { id })
                        .collect()
                });
                return;
            }
            DownloadRequest::PlaylistRead {
                account,
                playlist,
                tracks,
            } => {
                self.playlist_read(&account, &playlist, tracks);
                return;
            }
            DownloadRequest::RemoveCollection { key } => {
                SmartDownloadsIntent::RemoveCollection { key }
            }
            DownloadRequest::RemoveSong { id } => SmartDownloadsIntent::RemoveSong { id },
        };
        self.send(intent);
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<SmartDownloadsView> {
        self.shell.cell.get()
    }

    /// Where the cover for the picture at this server address lies on the device, relative to the app's
    /// data folder: what a screen shows when the picture itself cannot be loaded (no network).
    pub fn stored_cover(&self, address: &str) -> Option<String> {
        self.live()
            .engine
            .as_ref()?
            .offline
            .cover_for_address(address)
    }

    /// The version; moves when the view changed or commands wait for the host.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the version is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    /// **The commands the host has to run**, in order: `Download`, `DownloadCover`, `Cancel`,
    /// `Delete`, `WakeAt`. The manager's `Save` and notices are handled here.
    pub fn take_commands(&self) -> Vec<Command> {
        self.live()
            .engine
            .as_mut()
            .map(|e| std::mem::take(&mut e.pending))
            .unwrap_or_default()
    }

    /// An intent from the screen or a report of the host. Never blocks.
    pub fn send(&self, intent: SmartDownloadsIntent) {
        let mut live = self.live();
        if let SmartDownloadsIntent::Background(on) = intent {
            live.background = on;
        }
        if let SmartDownloadsIntent::HandAhead(on) = intent {
            live.hand_ahead = on;
        }
        if !self.ensure_engine(&mut live) {
            drop(live);
            self.rebuild();
            return;
        }
        let mut first = Vec::new();
        let mut offline_event = None;
        let mut retry = false;
        match intent {
            SmartDownloadsIntent::Refresh => {
                retry = true;
                first.push(SmartEvent::Refresh);
                // Comes after every song too: the playlists are asked now and then only.
                let now = (self.shell.now)();
                if live
                    .synced_at
                    .is_none_or(|at| now.saturating_sub(at) >= SYNC_EVERY_MS)
                {
                    self.sync_playlists(&mut live);
                }
            }
            SmartDownloadsIntent::SetFreeSpace(free) => {
                if let Some(e) = live.engine.as_mut() {
                    e.free_space = free;
                }
            }
            SmartDownloadsIntent::NetworkChanged { connection, now } => {
                offline_event = Some(Event::NetworkChanged { connection, now });
            }
            SmartDownloadsIntent::Tick { now } => offline_event = Some(Event::Tick { now }),
            SmartDownloadsIntent::TransferProgress {
                transfer,
                done,
                total,
            } => {
                offline_event = Some(Event::Progress {
                    transfer,
                    done,
                    total,
                });
            }
            SmartDownloadsIntent::TransferFinished { transfer, size } => {
                let refused = live
                    .engine
                    .as_ref()
                    .and_then(|e| e.offline.target_of(transfer))
                    .and_then(|path| self.refused_file(&path, size));
                offline_event = Some(match refused {
                    Some(kind) => Event::Failed { transfer, kind },
                    None => Event::Finished {
                        transfer,
                        size,
                        now: (self.shell.now)(),
                    },
                });
            }
            SmartDownloadsIntent::TransferFailed {
                transfer,
                permanent,
            } => {
                offline_event = Some(Event::Failed {
                    transfer,
                    kind: if permanent {
                        FailKind::Permanent
                    } else {
                        FailKind::Transient
                    },
                });
            }
            SmartDownloadsIntent::FileMissing { track_id } => {
                offline_event = Some(Event::FileMissing { track_id });
            }
            SmartDownloadsIntent::FolderListed { mut files } => {
                // An error text that an earlier run took for a song goes, and the song loads again.
                if let Some(engine) = live.engine.as_mut() {
                    let folder = engine.offline.folder().to_owned();
                    files.retain(|file| {
                        let path = format!("{folder}/{}", file.name);
                        let whole =
                            !is_ours(&file.name) || self.refused_file(&path, file.size).is_none();
                        if !whole {
                            engine.pending.push(Command::Delete { path });
                        }
                        whole
                    });
                }
                offline_event = Some(Event::FolderListed {
                    files,
                    now: (self.shell.now)(),
                });
            }
            SmartDownloadsIntent::TransfersAlive { transfers } => {
                offline_event = Some(Event::TransfersAlive(transfers));
            }
            SmartDownloadsIntent::Background(on) => {
                if let Some(engine) = live.engine.as_mut() {
                    let out = engine.offline.intent(
                        Intent::Background(on),
                        &Routes(&*engine.source, engine.max_kbps),
                    );
                    absorb(engine, out);
                }
            }
            SmartDownloadsIntent::HandAhead(on) => {
                if let Some(engine) = live.engine.as_mut() {
                    let out = engine.offline.intent(
                        Intent::HandAhead(on),
                        &Routes(&*engine.source, engine.max_kbps),
                    );
                    absorb(engine, out);
                }
            }
            SmartDownloadsIntent::RemoveAll => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                    let out = engine
                        .offline
                        .intent(Intent::RemoveAll, &Routes(&*engine.source, engine.max_kbps));
                    absorb(engine, out);
                    first.push(SmartEvent::Cleared);
                }
            }
            SmartDownloadsIntent::DownloadCollection { reference } => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                    self.spawn_collection(engine, reference);
                }
            }
            SmartDownloadsIntent::DownloadSong { id } => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                    self.spawn_song(engine, id);
                }
            }
            SmartDownloadsIntent::RemoveCollection { key } => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                    let out = engine.offline.intent(
                        Intent::Remove { key },
                        &Routes(&*engine.source, engine.max_kbps),
                    );
                    absorb(engine, out);
                    first.push(SmartEvent::Refresh);
                }
            }
            SmartDownloadsIntent::RemoveSong { id } => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                    let out = engine.offline.intent(
                        Intent::RemoveSong { id },
                        &Routes(&*engine.source, engine.max_kbps),
                    );
                    absorb(engine, out);
                    first.push(SmartEvent::Refresh);
                }
            }
            SmartDownloadsIntent::DismissNotice => {
                if let Some(engine) = live.engine.as_mut() {
                    engine.read();
                }
            }
        }
        let mut back = false;
        if let (Some(event), Some(engine)) = (offline_event, live.engine.as_mut()) {
            let before = engine.offline.connection();
            let loading = match &event {
                Event::Finished { transfer, .. } => {
                    engine.offline.song_of(*transfer).map(str::to_owned)
                }
                _ => None,
            };
            let out = engine
                .offline
                .event(event, &Routes(&*engine.source, engine.max_kbps));
            absorb(engine, out);
            back = before == Some(Connection::None)
                && engine.offline.connection() != Some(Connection::None);
            let whole = loading.and_then(|id| {
                let file = engine.offline.directory().file(&id)?;
                Some((file.track.clone(), Arc::clone(&engine.source)))
            });
            if let (Some((track, source)), Some(timer)) = (whole, &live.lyrics_timer) {
                self.keep_lyrics(source, track, Arc::clone(timer));
            }
        }
        if back {
            self.sync_playlists(&mut live);
        }
        self.drive(&mut live, first);
        // After the plan: with the smart downloads off it takes their left-overs out of the queue.
        if retry && let Some(engine) = live.engine.as_mut() {
            let out = engine
                .offline
                .intent(Intent::Retry, &Routes(&*engine.source, engine.max_kbps));
            absorb(engine, out);
        }
        drop(live);
        self.rebuild();
    }

    /// How a file of `size` bytes in the data folder failed when it holds an error text and no
    /// song. A file that cannot be read counts as a song, as before.
    fn refused_file(&self, path: &str, size: u64) -> Option<FailKind> {
        if size > ERROR_TEXT_BYTES {
            return None;
        }
        let file = std::fs::File::open(self.shell.core.inner().host.data_dir.join(path));
        let mut head = Vec::new();
        file.ok()?
            .take(HEAD_BYTES as u64)
            .read_to_end(&mut head)
            .ok()?;
        refusal(&head)
    }

    /// The lyrics of a song that lies on the device now, so they are there without a network too. The
    /// lookup keeps what it finds; a song that has none or a server that is busy costs nothing more.
    fn keep_lyrics(&self, source: Arc<dyn MusicSource>, track: Track, timer: Arc<dyn Sleeper>) {
        let settings = self.shell.core.settings().part();
        if !settings.lyrics || track.is_audiobook_part {
            return;
        }
        let inner = self.shell.core.inner();
        let lookup = LyricsLookup::new(
            self.shell.core.entity_cache(),
            LrcLibClient::new(inner.transport.clone(), &inner.host.app_version),
            Arc::new(SleeperTimer(timer)),
        );
        let online = settings.lyrics_online;
        inner.host.spawner.spawn(Box::pin(async move {
            let _ = lookup.find(source.as_ref(), &track, online).await;
        }));
    }

    // ---- the user's own downloads

    /// Asks the server for the tracks of a collection, then marks it for loading.
    fn spawn_collection(&self, engine: &Engine, reference: CollectionRef) {
        let me = self.clone();
        let source = Arc::clone(&engine.source);
        let generation = engine.generation;
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let tracks = match reference.kind {
                    CollectionKind::Album => source.album(&reference.id).await.map(|d| d.tracks),
                    CollectionKind::Playlist if reference.id == FAVOURITES_ID => {
                        source.favourite_tracks().await
                    }
                    CollectionKind::Playlist => {
                        source.playlist(&reference.id).await.map(|d| d.tracks)
                    }
                    CollectionKind::Audiobook => {
                        source.audiobook(&reference.id).await.map(|d| d.parts)
                    }
                    CollectionKind::Artist => Err(MusicError::Unsupported),
                };
                match tracks {
                    Ok(tracks) => me.collection_ready(Some(generation), reference, tracks),
                    Err(error) => me.not_answered(generation, &error),
                }
            }));
    }

    /// Asks the server for one song, then marks it for loading.
    fn spawn_song(&self, engine: &Engine, id: String) {
        let me = self.clone();
        let source = Arc::clone(&engine.source);
        let generation = engine.generation;
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                match source.tracks_by_ids(std::slice::from_ref(&id)).await {
                    Ok(mut tracks) => {
                        if let Some(track) = tracks.drain(..).find(|t| t.id == id) {
                            me.song_ready(Some(generation), track);
                        }
                    }
                    Err(error) => me.not_answered(generation, &error),
                }
            }));
    }

    /// The server did not say which songs to load: the user hears why nothing starts.
    fn not_answered(&self, generation: u64, error: &MusicError) {
        let words = music_error_text(&self.shell.translator, error);
        {
            let mut live = self.live();
            let Some(engine) = live.engine.as_mut().filter(|e| e.generation == generation) else {
                return;
            };
            engine.unanswered = Some(words);
        }
        self.rebuild();
    }

    // ---- the playlists on the device follow the server

    /// Asks the server for every playlist on the device, one after the other, and brings them up to
    /// date ([`Self::playlist_read`]). A playlist that does not answer stays as it is.
    fn sync_playlists(&self, live: &mut Live) {
        let Some(engine) = live.engine.as_ref() else {
            return;
        };
        let ids: Vec<String> = engine
            .offline
            .directory()
            .collections_of(CollectionKind::Playlist)
            .into_iter()
            .map(|c| c.reference.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let source = Arc::clone(&engine.source);
        let account = engine.account.clone();
        live.sync_run += 1;
        live.synced_at = Some((self.shell.now)());
        let run = live.sync_run;
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                for id in ids {
                    let answer = if id == FAVOURITES_ID {
                        source
                            .favourite_tracks()
                            .await
                            .map(|tracks| (favourites_playlist(&me.shell.translator), tracks))
                    } else {
                        source.playlist(&id).await.map(|detail| {
                            let playlist = Playlist {
                                id,
                                ..detail.playlist
                            };
                            (playlist, detail.tracks)
                        })
                    };
                    if me.live().sync_run != run {
                        return;
                    }
                    match answer {
                        Ok((playlist, tracks)) => {
                            me.playlist_read(&account, &playlist, tracks);
                        }
                        // No line: the others would only time out too, the next look asks again.
                        Err(error) if is_offline(&error) => {
                            me.live().synced_at = None;
                            return;
                        }
                        Err(_) => {}
                    }
                }
            }));
    }

    /// The server's list of a playlist arrived ([`Intent::Update`]). A list without songs counts
    /// only when the server says itself that the playlist has none, and a list with fewer songs than
    /// the server counts only adds: a broken answer never deletes.
    fn playlist_read(&self, account: &AccountKey, playlist: &Playlist, mut tracks: Vec<Track>) {
        if tracks.is_empty() && playlist.track_count != Some(0) {
            return;
        }
        let mut live = self.live();
        let Some(engine) = live.engine.as_mut().filter(|e| e.account == *account) else {
            return;
        };
        let reference = CollectionRef::from_playlist(playlist, None);
        if playlist
            .track_count
            .is_some_and(|stated| (stated as usize) > tracks.len())
            && let Some(held) = engine.offline.directory().collection(&reference.key())
        {
            let missing: Vec<Track> = held
                .tracks
                .iter()
                .filter(|h| !tracks.iter().any(|t| t.id == h.id))
                .cloned()
                .collect();
            tracks.extend(missing);
        }
        let intent = Intent::Update {
            reference,
            tracks,
            free_space: engine.free_space,
            now: (self.shell.now)(),
        };
        let out = engine
            .offline
            .intent(intent, &Routes(&*engine.source, engine.max_kbps));
        if out.is_empty() {
            return;
        }
        absorb(engine, out);
        self.drive(&mut live, vec![SmartEvent::Refresh]);
        drop(live);
        self.rebuild();
    }

    /// The tracks of a collection are at hand: [`Intent::Add`] with the free space and the clock.
    /// `generation` names the engine the answer was for (`None`: the one of now).
    fn collection_ready(
        &self,
        generation: Option<u64>,
        reference: CollectionRef,
        tracks: Vec<Track>,
    ) {
        self.user_intent(generation, |engine, now| Intent::Add {
            reference,
            tracks,
            free_space: engine.free_space,
            now,
        });
    }

    /// One song is at hand: [`Intent::AddSong`].
    fn song_ready(&self, generation: Option<u64>, track: Track) {
        self.user_intent(generation, |engine, now| Intent::AddSong {
            track,
            free_space: engine.free_space,
            now,
        });
    }

    /// Runs one intent of the user on the manager, then plans the smart set again (the user's
    /// songs leave it; what was smart and is now the user's stays).
    fn user_intent(&self, generation: Option<u64>, make: impl FnOnce(&Engine, i64) -> Intent) {
        self.user_intents(generation, |engine, now| vec![make(engine, now)]);
    }

    /// Like [`user_intent`](Self::user_intent), several in one go: saved, planned and shown once.
    fn user_intents(
        &self,
        generation: Option<u64>,
        make: impl FnOnce(&Engine, i64) -> Vec<Intent>,
    ) {
        let mut live = self.live();
        if generation.is_none() && !self.ensure_engine(&mut live) {
            drop(live);
            self.rebuild();
            return;
        }
        let Some(engine) = live
            .engine
            .as_mut()
            .filter(|e| generation.is_none_or(|g| g == e.generation))
        else {
            return;
        };
        let mut out = Vec::new();
        for intent in make(engine, (self.shell.now)()) {
            out.extend(
                engine
                    .offline
                    .intent(intent, &Routes(&*engine.source, engine.max_kbps)),
            );
        }
        absorb(engine, out);
        self.drive(&mut live, vec![SmartEvent::Refresh]);
        drop(live);
        self.rebuild();
    }

    /// The settings changed (the listener of the core's settings).
    fn settings_changed(&self, part: &MusicSettingsPart) {
        let mut live = self.live();
        if let Some(engine) = live.engine.as_mut() {
            engine.max_kbps = part.download_kbps();
            let out = engine.offline.intent(
                Intent::SetWifiOnly(part.wifi_only_downloads),
                &Routes(&*engine.source, engine.max_kbps),
            );
            absorb(engine, out);
            self.drive(&mut live, vec![SmartEvent::Settings(part.smart)]);
        }
        drop(live);
        self.rebuild();
    }

    /// Makes sure the engine belongs to the active account; false when nobody is signed in.
    fn ensure_engine(&self, live: &mut Live) -> bool {
        let (Some(source), Some(store)) = (
            self.shell.core.active_source(),
            self.shell.core.active_store(),
        ) else {
            live.engine = None;
            return false;
        };
        let account = source.account();
        if let Some(engine) = live.engine.as_mut().filter(|e| e.account == account) {
            // The same account signed in again: what loads from now on uses the new sign-in.
            if !Arc::ptr_eq(&engine.source, &source) {
                engine.source = source;
                engine.store = store;
            }
            return true;
        }
        let part = self.shell.core.settings().part();
        let directory = store.load_offline(None);
        live.generation += 1;
        live.synced_at = None;
        let mut offline = Offline::new(&account, directory, part.wifi_only_downloads);
        // The first thing the host does for an account: list its folder, so the directory is set
        // right by what a killed run left on the disk before anything loads.
        let scan = offline.scan_request();
        // Hands nothing out before the folder is listed.
        for intent in [
            Intent::HandAhead(live.hand_ahead),
            Intent::Background(live.background),
        ] {
            offline.intent(intent, &Routes(&*source, part.download_kbps()));
        }
        live.engine = Some(Engine {
            offline,
            machine: SmartMachine::new(part.smart),
            max_kbps: part.download_kbps(),
            account,
            source,
            store,
            free_space: None,
            pending: vec![scan],
            generation: live.generation,
            unsaved: false,
            notice: None,
            unanswered: None,
        });
        true
    }

    /// **Feeds the machine and applies what it asks until nothing changes.** `first` are the
    /// events that start it; after each round the machine hears the manager's facts (what the smart
    /// set takes, whether loading may run, the free space).
    fn drive(&self, live: &mut Live, first: Vec<SmartEvent>) {
        let Some(engine) = live.engine.as_mut() else {
            return;
        };
        let mut batch = first;
        for _ in 0..MAX_ROUNDS {
            let mut touched = false;
            for event in std::mem::take(&mut batch) {
                touched |= self.step(engine, event);
            }
            for event in facts(engine) {
                touched |= self.step(engine, event);
            }
            if !touched {
                break;
            }
        }
    }

    /// One event into the machine; its commands go to the manager or the planner. Returns whether
    /// the manager was touched.
    fn step(&self, engine: &mut Engine, event: SmartEvent) -> bool {
        let mut touched = false;
        for command in engine.machine.event(event) {
            if let SmartCommand::Plan(settings) = command {
                self.spawn_plan(engine, settings);
            } else if let Some(intent) = apply_intent(&command, (self.shell.now)()) {
                let out = engine
                    .offline
                    .intent(intent, &Routes(&*engine.source, engine.max_kbps));
                absorb(engine, out);
                touched = true;
            }
        }
        touched
    }

    fn spawn_plan(&self, engine: &Engine, settings: SmartSettings) {
        let me = self.clone();
        let source = Arc::clone(&engine.source);
        let generation = engine.generation;
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = gather(&*source, &settings).await;
                me.plan_done(generation, settings, result);
            }));
    }

    fn plan_done(
        &self,
        generation: u64,
        settings: SmartSettings,
        result: Result<SmartCandidates, MusicError>,
    ) {
        let mut live = self.live();
        let Some(engine) = live.engine.as_ref().filter(|e| e.generation == generation) else {
            return;
        };
        let event = match result {
            Ok(candidates) => {
                let directory = engine.offline.directory();
                let manual = directory
                    .manual_ids()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                SmartEvent::PlanReady {
                    settings,
                    plan: plan(&settings, &candidates, &manual, &directory.sizes()),
                }
            }
            Err(_) => SmartEvent::PlanFailed,
        };
        self.drive(&mut live, vec![event]);
        drop(live);
        self.rebuild();
    }

    fn rebuild(&self) {
        let part = self.shell.core.settings().part();
        let (view, commands_wait) = {
            let live = self.live();
            let view = build_view(
                &self.shell.translator,
                live.engine
                    .as_ref()
                    .map(|e| (&e.machine, e.offline.used(), e.notice)),
                live.engine.as_ref().and_then(|e| e.unanswered.clone()),
                &part.smart,
            );
            let wait = live.engine.as_ref().is_some_and(|e| !e.pending.is_empty());
            (view, wait)
        };
        // Commands wait for the host also when the view stayed the same (a download with the smart
        // downloads off): the bell is what makes it take them.
        self.shell.cell.put_or_ring(view, commands_wait);
        self.publish();
    }

    /// Hands the core the picture of every download state (outside the lock: the screens that
    /// listen rebuild themselves at once).
    fn publish(&self) {
        let snapshot = self
            .live()
            .engine
            .as_ref()
            .map(|e| e.offline.snapshot())
            .unwrap_or_default();
        self.shell.core.publish_downloads(snapshot);
    }
}

/// Saves the directory on the manager's `Save` (once per batch, after the last change of it; a
/// failed save is tried again with the next batch), keeps the last notice for the view, queues the
/// rest for the host.
fn absorb(engine: &mut Engine, commands: Vec<Command>) {
    let mut save = engine.unsaved;
    for command in commands {
        match command {
            Command::Save => save = true,
            Command::Notice(notice) => engine.notice = Some(notice),
            other => engine.pending.push(other),
        }
    }
    if save {
        engine.unsaved = engine
            .store
            .save_offline(engine.offline.directory())
            .is_err();
    }
}

/// What the machine hears after every change of the manager.
fn facts(engine: &Engine) -> [SmartEvent; 2] {
    [
        SmartEvent::Progress(engine.offline.smart_use()),
        SmartEvent::Environment {
            network_ok: engine.offline.network_allows(),
            free_space: engine.free_space,
        },
    ]
}

/// Asks the server for the songs of every kind that is on, best kind first; stops asking when the
/// candidates cover twice the budget (the planner leaves out the user's songs and duplicates).
async fn gather(
    source: &dyn MusicSource,
    settings: &SmartSettings,
) -> Result<SmartCandidates, MusicError> {
    let budget = settings.budget.bytes().unwrap_or(0);
    let count = (usize::try_from(settings.budget.gb()).unwrap_or(0) * 10).clamp(50, 500);
    let enough = budget.saturating_mul(2);
    let mut out = SmartCandidates::default();
    for kind in SmartKind::ALL
        .into_iter()
        .filter(|k| settings.kinds.has(*k))
    {
        if out.estimated_bytes() >= enough {
            break;
        }
        match kind {
            SmartKind::Favourites => out.favourites = source.favourite_tracks().await?,
            SmartKind::Recent => {
                let albums = source.recently_played(count).await?;
                out.recent = songs_of(source, albums, budget).await?;
            }
            SmartKind::Frequent => {
                let albums = source.frequent_albums(count).await?;
                out.frequent = songs_of(source, albums, budget).await?;
            }
            SmartKind::New => {
                let albums = source.recently_added(count).await?;
                out.new = songs_of(source, albums, budget).await?;
            }
        }
    }
    Ok(out)
}

/// Whether this failure is about the one album (gone, broken on the server) and not about the
/// connection, the sign-in or a server that is down or too busy.
fn only_this_album(error: &MusicError) -> bool {
    let status = match error {
        MusicError::NotFound | MusicError::Decoding(_) => return true,
        MusicError::Server { code, .. } => return !matches!(code, 40..=44),
        MusicError::Net(ErrorKind::Decoding(_)) => return true,
        MusicError::Net(ErrorKind::Http { status, .. }) | MusicError::Http { status } => *status,
        _ => return false,
    };
    !matches!(status, 401 | 407 | 408 | 429 | 502..=504)
}

/// The songs of the albums in their order, album by album, until `budget` bytes are covered. An
/// album that is gone or broken is skipped. **An outage is an error, never a short list**: the plan
/// made from a short list deletes the songs it lacks, just when the device is offline. That also
/// holds when not one album opens and the server did not say they are gone.
async fn songs_of(
    source: &dyn MusicSource,
    albums: Vec<Album>,
    budget: u64,
) -> Result<Vec<Track>, MusicError> {
    let mut out = Vec::new();
    let mut bytes = 0u64;
    let mut opened = false;
    let mut broken = None;
    for album in albums {
        if bytes >= budget {
            break;
        }
        let detail = match source.album(&album.id).await {
            Ok(detail) => detail,
            Err(MusicError::NotFound | MusicError::Server { code: 70, .. }) => continue,
            Err(error) if only_this_album(&error) => {
                broken = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        };
        opened = true;
        for track in detail.tracks {
            bytes = bytes.saturating_add(track_bytes(&track));
            out.push(track);
        }
    }
    match broken {
        Some(error) if !opened => Err(error),
        _ => Ok(out),
    }
}

fn gb_label(tr: &Translator, budget: SmartBudget) -> String {
    match budget {
        SmartBudget::Off => tr.t("Aus"),
        b => tr.t_args("%lld GB", &[Arg::Int(i64::from(b.gb()))]),
    }
}

fn kind_label(tr: &Translator, kind: SmartKind) -> String {
    tr.t(match kind {
        SmartKind::Favourites => "Lieblingssongs",
        SmartKind::Recent => "Zuletzt gehört",
        SmartKind::Frequent => "Oft gehört",
        SmartKind::New => "Neu hinzugefügt",
    })
}

fn status_text(tr: &Translator, state: SmartState) -> String {
    match state {
        SmartState::Off => tr.t("Aus"),
        SmartState::Planning => tr.t("Wird geplant …"),
        SmartState::Downloading { done, total, .. } => tr.plural(
            "Lädt %2$lld von %1$lld Songs",
            i64::try_from(total).unwrap_or(i64::MAX),
            &[Arg::Int(i64::try_from(done).unwrap_or(i64::MAX))],
        ),
        SmartState::UpToDate => tr.t("Alles auf dem Gerät"),
        SmartState::PausedNoWifi => tr.t("Wartet auf WLAN"),
        SmartState::PausedLowDisk => tr.t("Pausiert, zu wenig Speicher"),
        SmartState::Error => tr.t("Konnte nicht geplant werden"),
    }
}

fn notice_text(tr: &Translator, notice: Notice) -> String {
    match notice {
        Notice::NotEnoughSpace => tr.t("Nicht genug Speicherplatz."),
        Notice::WaitsForNetwork => tr.t("Läuft weiter, sobald das Netz zurück ist."),
        Notice::WaitsForWifi => tr.t("Der Download startet von selbst, sobald WLAN da ist."),
        Notice::SongFailed => tr.t("Der Download ist gescheitert."),
        Notice::StillNeeded => {
            tr.t("Der Song bleibt geladen, weil ein Album oder eine Playlist ihn braucht.")
        }
        Notice::KeptBySmart => tr.t("Der Song bleibt geladen, weil Smart Downloads ihn behält."),
    }
}

/// The page from the machine (when an account is active), the bytes on the device, the last
/// notice and the settings.
fn build_view(
    tr: &Translator,
    engine: Option<(&SmartMachine, u64, Option<Notice>)>,
    unanswered: Option<String>,
    settings: &SmartSettings,
) -> SmartDownloadsView {
    let (state, usage): (SmartState, SmartUse) = engine.map_or_else(
        || {
            let state = if settings.is_on() {
                SmartState::UpToDate
            } else {
                SmartState::Off
            };
            (state, SmartUse::default())
        },
        |(m, _, _)| (m.state(), m.usage()),
    );
    let used_bytes = engine.map_or(0, |(_, used, _)| used);
    let notice = engine
        .and_then(|(_, _, n)| n)
        .map(|n| notice_text(tr, n))
        .or(unanswered);
    let budget_bytes = settings.budget.bytes().unwrap_or(0);
    let fraction = if budget_bytes == 0 {
        0.0
    } else {
        (usage.auto_bytes as f64 / budget_bytes as f64).clamp(0.0, 1.0)
    };
    SmartDownloadsView {
        title: tr.t("Smart Downloads"),
        state,
        status: status_text(tr, state),
        settings: *settings,
        budget_choices: SmartBudget::ALL
            .into_iter()
            .map(|budget| SmartBudgetChoice {
                budget,
                label: gb_label(tr, budget),
                selected: budget == settings.budget,
            })
            .collect(),
        kind_choices: SmartKind::ALL
            .into_iter()
            .map(|kind| SmartKindChoice {
                kind,
                label: kind_label(tr, kind),
                on: settings.kinds.has(kind),
            })
            .collect(),
        budget_bytes,
        auto_bytes: usage.auto_bytes,
        manual_bytes: usage.manual_bytes,
        used_bytes,
        used_label: tr.t("Speicher"),
        notice,
        songs_done: usage.done,
        songs_total: usage.total,
        fraction,
        manual_label: tr.t("Eigene Downloads"),
        footer: tr.t(
            "Hält Musik bis zur gewählten Größe auf dem Gerät. Deine eigenen Downloads bleiben immer und zählen nicht mit.",
        ),
        kinds_title: tr.t("Was geladen wird"),
        budget_title: tr.t("Speichergrenze"),
    }
}
