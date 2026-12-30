//! **The download manager of the music core, as a pure state machine** (`Ablage`).
//!
//! Intents (what the user does) and events (what the host reports) go in, [`Command`]s come out;
//! nothing here touches the network, the disk or a clock. The host does the transfers and the file
//! work, saves the directory when told to, and asks [`Offline::song_state`] and
//! [`Offline::collection_state`] what to show.
//!
//! * **One song at a time** (H4): an album of twelve songs loads song by song, the rest waits in the
//!   queue ([`Directory::queue`]). **In the background a whole batch** ([`BACKGROUND_BATCH`]): the
//!   system carries on with what it was given, but has to wake the app for every song that is not,
//!   and does so more and more rarely. A host whose system loads for it says so
//!   ([`Intent::HandAhead`]) and gets the user's own songs as a batch in the front already: a
//!   transfer that begins in the background runs only when the system finds it convenient.
//! * **Transfers outlive the app**: what the system still loads after a restart is taken over
//!   ([`Event::TransfersAlive`]), not started again.
//! * **A shared file goes only when no collection needs it** ([`Directory::remove`]).
//! * **A reply of an old transfer cannot finish or fail the new one**: every transfer has an id, and
//!   only the running one is heard. A transfer that was cancelled but still finished leaves its file
//!   behind; that file is deleted when its (late) report comes.
//! * **Network**: loading runs when [`may_download`] says so. A change counts only after 5 s without
//!   a contrary report ([`NetDebounce`], the network flutter of 15.10. broke downloads); the first
//!   report counts at once. Before the first report nothing starts (the old app assumed Wi-Fi; that
//!   guess could spend mobile data). What the system holds as a batch is not cancelled by a change:
//!   it waits for a line by itself, keeps the Wi-Fi rule it was started with, and an app that sleeps
//!   with nothing handed out is never woken again.
//! * A transfer fails for good ([`FailKind::Permanent`]: skipped until the next start) or for now
//!   ([`FailKind::Transient`]: loading stops until the next trigger; a batch only stops after
//!   [`FAILURES_IN_A_ROW`], and goes on by itself when one of its songs gets through).
//!
//! Folder: `Musik/<account>` relative to the host's data directory, one per account
//! ([`account_folder`]); a downloaded track belongs to its account.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use swiftly_queue::network::{Connection, NetDebounce, may_download};
use swiftly_queue::play_rule::mime_for_container;

use super::directory::{Directory, Progress, SMART_KEY, SmartUse, StoredFile};
use super::reconcile::{DiskFile, is_ours, is_partial};
use super::state::{CollectionState, DownloadSnapshot, FailKind, Notice, SongState, Wait};
use crate::ids::AccountKey;
use crate::library::Downloaded;
use crate::model::{Album, CollectionKind, CollectionRef, ImageRef, Playlist, Track, UnixMillis};
use crate::source::{MusicSource, PlayKind, PlayRoute, Transcode};

/// Names one transfer. Unique over the whole process, so the late report of a transfer of an
/// earlier `Offline` (account switch) never meets a new one.
pub type TransferId = u64;

static NEXT_TRANSFER: AtomicU64 = AtomicU64::new(0);

/// A transfer id that no earlier run of the app handed out: the first one starts at the clock
/// (milliseconds, shifted by 20 bits, room for a million transfers per millisecond), so the late
/// report of a transfer of a killed run (a background session finishes it after the restart)
/// never matches a transfer of this run.
fn next_transfer() -> TransferId {
    let first = {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| u64::try_from(d.as_millis()).unwrap_or(1));
        ms.max(1) << 20
    };
    // The first caller moves the counter from 0 to the clock; all callers then count up.
    let _ = NEXT_TRANSFER.compare_exchange(0, first, Ordering::Relaxed, Ordering::Relaxed);
    NEXT_TRANSFER.fetch_add(1, Ordering::Relaxed)
}

/// Free space that has to remain after a download (bytes).
pub const SPACE_PADDING: u64 = 200_000_000;

/// The edge of a stored cover, in pixels (the old app loaded 600).
pub const COVER_EDGE: u32 = 600;

/// How many cancelled transfers are remembered to clean up after their late reports.
const CANCELLED_KEPT: usize = 2 * BACKGROUND_BATCH;

/// How many songs are handed out at once while the app is in the background.
pub const BACKGROUND_BATCH: usize = 50;

/// How many songs of a batch fail for now, one after the other, before nothing new is asked for.
pub const FAILURES_IN_A_ROW: u32 = 3;

/// The folder of one account, relative to the host's data directory (`Musik/<account>`). The name
/// is the same as in the Swift app, so folders written there are found again.
pub fn account_folder(account: &AccountKey) -> String {
    format!("Musik/{}", account.storage_name())
}

/// The file name for a track id: letters and digits of the id (at most 40) and a hash of the whole
/// id (`dateiname`), so ids with odd characters stay unique and valid.
pub fn file_stem(id: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let readable: String = id
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(40)
        .collect();
    format!("{readable}-{hash:x}")
}

/// What a user does.
// An intent is made once and consumed at once: boxing the track of `AddSong` would only add
// indirection.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// Download a collection. `free_space` is what the device has free, when it can tell.
    Add {
        /// Album, playlist or audiobook.
        reference: CollectionRef,
        /// All its tracks, in order.
        tracks: Vec<Track>,
        /// Free bytes on the device.
        free_space: Option<u64>,
        /// Now, for the queue order.
        now: UnixMillis,
    },
    /// **The server's list of a collection that is on the device changed**: new songs load, the
    /// files of songs that left go (unless another collection needs them). Nothing happens when the
    /// collection is not on the device or the list is the same. An empty list empties it, so only
    /// pass one the server really meant.
    Update {
        /// The collection, with its title and picture of now.
        reference: CollectionRef,
        /// All its tracks, in order.
        tracks: Vec<Track>,
        /// Free bytes on the device.
        free_space: Option<u64>,
        /// Now.
        now: UnixMillis,
    },
    /// Remove one collection; files no other collection needs are deleted.
    Remove {
        /// [`CollectionRef::key`].
        key: String,
    },
    /// **Download one song on its own** ("Laden" in the song's menu): it joins the single-song set
    /// ([`super::directory::songs_reference`]) and loads like any wanted song.
    AddSong {
        /// The song.
        track: Track,
        /// Free bytes on the device.
        free_space: Option<u64>,
        /// Now, for the queue order.
        now: UnixMillis,
    },
    /// Take one song out of the single-song set; its file goes when no collection needs it.
    RemoveSong {
        /// The track id.
        id: String,
    },
    /// Remove everything of this account.
    RemoveAll,
    /// Delete files no collection lists.
    RemoveOrphans,
    /// "Only over Wi-Fi" changed.
    SetWifiOnly(bool),
    /// Go on loading what is missing, also what failed (start, a retry).
    Continue,
    /// **Go on after an error stopped the loading** (the app came to the front, a new sign-in).
    /// Nothing happens when none did, and a stopped manager stays stopped. The song that failed
    /// comes after the ones not tried yet, so one bad song never holds up the others.
    Retry,
    /// Stop loading, e.g. on sign-out. Files and collections stay.
    Stop,
    /// **Hold the smart songs back** (space is short) or load them again. The user's own songs and
    /// what an error stopped are not touched by it.
    HoldSmart(bool),
    /// The app went to the background (`true`) or came back. What was handed out goes on loading.
    Background(bool),
    /// The system loads for the host, also while the app sleeps: the user's own songs are handed out
    /// as a batch in the front already.
    HandAhead(bool),
}

/// What the host reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A transfer got further.
    Progress {
        /// The transfer.
        transfer: TransferId,
        /// Bytes so far.
        done: u64,
        /// Bytes expected.
        total: Option<u64>,
    },
    /// A transfer finished and the file lies at its path.
    Finished {
        /// The transfer.
        transfer: TransferId,
        /// Size of the file.
        size: u64,
        /// Now.
        now: UnixMillis,
    },
    /// A transfer failed.
    Failed {
        /// The transfer.
        transfer: TransferId,
        /// For good or for now.
        kind: FailKind,
    },
    /// The system reported the network. `now` is on a steady clock, in seconds.
    NetworkChanged {
        /// The line.
        connection: Connection,
        /// Seconds on a steady clock.
        now: f64,
    },
    /// The timer of [`Command::WakeAt`] fired.
    Tick {
        /// Seconds on the same steady clock.
        now: f64,
    },
    /// A loaded file is gone from the disk (checked at start, or found missing when playing).
    FileMissing {
        /// The track.
        track_id: String,
    },
    /// Transfers of an earlier run that the system still loads: id and path, as in the
    /// [`Command::Download`] that started them. Comes before [`Event::FolderListed`], which takes
    /// over what is still wanted and cancels the rest.
    TransfersAlive(Vec<(TransferId, String)>),
    /// The answer to [`Command::ListFolder`]: every file in the account's folder. The manager
    /// sets the directory right by it ([`Offline::scan_request`]).
    FolderListed {
        /// The files of the folder (no sub folders).
        files: Vec<DiskFile>,
        /// Now, for the files that are taken over.
        now: UnixMillis,
    },
}

/// What the host has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Load `url` to `path` (relative to the data directory). The host may use the background
    /// session. Without `allow_cellular` it must not use mobile data.
    Download {
        /// Names the transfer in the reports.
        transfer: TransferId,
        /// The address.
        url: String,
        /// Where the file goes.
        path: String,
        /// Whether mobile data may be used.
        allow_cellular: bool,
    },
    /// Load the cover of one album: a small picture, its own kind of transfer next to the songs
    /// (one per album, one at a time). It reports back with the same [`Event::Finished`] and
    /// [`Event::Failed`] as a song; `size` is the picture's size.
    DownloadCover {
        /// Names the transfer in the reports.
        transfer: TransferId,
        /// The address.
        url: String,
        /// Where the file goes (relative to the data directory).
        path: String,
        /// Whether mobile data may be used.
        allow_cellular: bool,
    },
    /// Stop this transfer and drop what it has; it reports nothing more.
    Cancel {
        /// The transfer.
        transfer: TransferId,
    },
    /// Delete this file (relative to the data directory). A file that is not there is no error.
    Delete {
        /// The path.
        path: String,
    },
    /// List the files of this folder (relative to the data directory, no sub folders, with
    /// their sizes) and answer with [`Event::FolderListed`]. Only when the listing worked: a
    /// failed listing must not be reported as an empty folder.
    ListFolder {
        /// The folder.
        path: String,
    },
    /// The directory changed: save it ([`Offline::directory`]).
    Save,
    /// Call back with [`Event::Tick`] at this time on the steady clock.
    WakeAt {
        /// Seconds.
        at: f64,
    },
    /// Tell the user.
    Notice(Notice),
}

/// Gives the download address of a track. Every [`MusicSource`] does; tests use their own.
pub trait DownloadRoutes {
    /// The address to download to the device (the original when the device plays it).
    fn route_for(&self, track: &Track) -> Option<PlayRoute>;
    /// The address of a cover picture ([`COVER_EDGE`] pixels). `None` by default: no cover loads.
    fn cover_url(&self, _image: &ImageRef) -> Option<String> {
        None
    }
}

impl<S: MusicSource + ?Sized> DownloadRoutes for S {
    fn route_for(&self, track: &Track) -> Option<PlayRoute> {
        MusicSource::download_route(self, track, None)
    }

    fn cover_url(&self, image: &ImageRef) -> Option<String> {
        MusicSource::image_url(self, image, COVER_EDGE)
    }
}

/// A song that loads now.
#[derive(Debug, Clone)]
struct Running {
    transfer: TransferId,
    track_id: String,
    /// File name inside the account folder.
    name: String,
    kind: PlayKind,
    mime: Option<String>,
    done: u64,
    total: Option<u64>,
}

/// The cover that loads now.
#[derive(Debug, Clone)]
struct RunningCover {
    transfer: TransferId,
    album_id: String,
    /// File name inside the account folder.
    name: String,
}

/// The file name and media type a track gets on the device, by the route it loads from.
fn file_for(track: &Track, route: &PlayRoute) -> (String, Option<String>) {
    let transcoded = route.kind == PlayKind::Transcoded;
    let extension = if transcoded {
        route.transcode.as_ref().map_or("mp3", |t| t.codec.as_str())
    } else {
        track
            .format
            .as_ref()
            .and_then(|f| f.container.as_deref())
            .filter(|c| !c.is_empty())
            .unwrap_or("mp3")
    };
    let name = format!("{}.{extension}", file_stem(&track.id));
    let mime = if transcoded {
        Some("audio/mpeg".to_owned())
    } else {
        route
            .mime
            .clone()
            .or_else(|| mime_for_container(Some(extension)).map(str::to_owned))
    };
    (name, mime)
}

/// What a track will take on the device: the converted size when it loads converted, else the size
/// of the original. `None` when neither is known.
fn expected_bytes(track: &Track, route: Option<&PlayRoute>) -> Option<u64> {
    let converted = route
        .and_then(|r| r.transcode.as_ref())
        .zip(track.duration_secs.filter(|s| *s > 0.0))
        .map(|(t, secs)| (f64::from(t.bitrate_kbps) * 125.0 * secs) as u64);
    converted.or(track.size_bytes)
}

/// The rate of a converted file: the offered one nearest to what its size says (the server
/// converts at a fixed rate), 320 when the length is unknown.
fn stored_kbps(file: &StoredFile) -> u32 {
    let Some(secs) = file.track.duration_secs.filter(|s| *s > 0.0) else {
        return 320;
    };
    let rate = file.size as f64 / 125.0 / secs;
    [320u32, 256, 192, 128]
        .into_iter()
        .min_by(|a, b| {
            let off = |k: u32| (f64::from(k) - rate).abs();
            off(*a).total_cmp(&off(*b))
        })
        .unwrap_or(320)
}

/// The id of the picture a server address asks for: `…/Items/<id>/Images/Primary` (Jellyfin, Engine)
/// or `…/getCoverArt?id=<id>` (Subsonic). A wide backdrop is no cover.
fn picture_id(address: &str) -> Option<String> {
    let url = swiftly_net::Url::parse(address).ok()?;
    let parts: Vec<&str> = url.path_segments()?.collect();
    if let [.., "Items", id, "Images", "Primary"] = parts[..] {
        return Some(id.to_owned());
    }
    parts
        .last()
        .filter(|last| last.trim_end_matches(".view") == "getCoverArt")?;
    url.query_pairs()
        .find(|(name, _)| name == "id")
        .map(|(_, id)| id.into_owned())
}

/// The cover file name of an album: `cover-<stem>.img`.
pub fn cover_name(album_id: &str) -> String {
    format!("cover-{}.img", file_stem(album_id))
}

/// The offline state of one account.
#[derive(Debug)]
pub struct Offline {
    folder: String,
    dir: Directory,
    wifi_only: bool,
    net: NetDebounce,
    /// The songs that load now, in the order they were handed out.
    running: Vec<Running>,
    /// Transfers of an earlier run, until the folder is listed ([`Event::TransfersAlive`]).
    left_over: Vec<(TransferId, String)>,
    background: bool,
    /// Said by the host ([`Intent::HandAhead`]).
    hand_ahead: bool,
    /// The cover that loads now; runs next to a song.
    cover: Option<RunningCover>,
    /// Albums whose cover did not load, this session or until the next trigger.
    cover_failed: BTreeSet<String>,
    /// Cancelled transfers and their file names, to clean up after a late report.
    cancelled: BTreeMap<TransferId, String>,
    /// Songs that did not load, this session only.
    failed: BTreeMap<String, FailKind>,
    /// Songs that failed for now before the last [`Intent::Retry`]: their turn comes last.
    later: BTreeSet<String>,
    /// Per collection the new songs that did not fit at its last update: said once, not at every
    /// look at the server.
    no_room: BTreeMap<String, BTreeSet<String>>,
    /// A transient failure stopped the run.
    halted: bool,
    /// Transient failures since the last song that got through or the last trigger.
    failures: u32,
    stopped: bool,
    /// Songs only the smart set wants wait ([`Intent::HoldSmart`]).
    smart_held: bool,
    /// The folder was asked for ([`Offline::scan_request`]) and has not been answered: nothing
    /// loads until the directory is set right by the files that are really there.
    awaiting_scan: bool,
}

impl Offline {
    /// The offline state of `account` over a directory read from storage. Nothing runs until the
    /// network is reported and [`Intent::Continue`] (or any other intent) arrives.
    pub fn new(account: &AccountKey, directory: Directory, wifi_only: bool) -> Self {
        Self {
            folder: account_folder(account),
            dir: directory,
            wifi_only,
            net: NetDebounce::new(),
            running: Vec::new(),
            left_over: Vec::new(),
            background: false,
            hand_ahead: false,
            cover: None,
            cover_failed: BTreeSet::new(),
            cancelled: BTreeMap::new(),
            failed: BTreeMap::new(),
            later: BTreeSet::new(),
            no_room: BTreeMap::new(),
            halted: false,
            failures: 0,
            stopped: false,
            smart_held: false,
            awaiting_scan: false,
        }
    }

    // ---------------------------------------------------------------- questions

    /// What is on the device (what to save).
    pub fn directory(&self) -> &Directory {
        &self.dir
    }

    /// The account folder, relative to the data directory.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// The space the files take.
    pub fn used(&self) -> u64 {
        self.dir.used()
    }

    /// "Only over Wi-Fi".
    pub fn wifi_only(&self) -> bool {
        self.wifi_only
    }

    /// The line that holds (after the debounce); `None` before the first report.
    pub fn connection(&self) -> Option<Connection> {
        self.net.holds()
    }

    /// Whether the network allows loading now.
    pub fn network_allows(&self) -> bool {
        self.net
            .holds()
            .is_some_and(|c| may_download(c, self.wifi_only))
    }

    /// The song that loads now, the first one of a batch.
    pub fn loading(&self) -> Option<&str> {
        self.running.first().map(|r| r.track_id.as_str())
    }

    /// The transfer of [`Self::loading`].
    pub fn running_transfer(&self) -> Option<TransferId> {
        self.running.first().map(|r| r.transfer)
    }

    /// Why loading waits for the network; `None` when it does not (or nothing is left to load).
    pub fn waiting(&self) -> Option<Wait> {
        if self.network_allows() || self.dir.queue().is_empty() {
            return None;
        }
        Some(match self.net.holds() {
            Some(Connection::Cellular) => Wait::WifiOnly,
            _ => Wait::NoNetwork,
        })
    }

    /// What the smart set takes. A song the server refuses for good is not waited for: nothing loads
    /// any more then, and "499 of 500" would stand there for ever. When it refuses every one, the
    /// number stays.
    pub fn smart_use(&self) -> SmartUse {
        let mut out = self.dir.smart_use();
        let refused: BTreeSet<&str> = self
            .dir
            .smart()
            .into_iter()
            .flat_map(|set| set.tracks.iter().map(|t| t.id.as_str()))
            .filter(|id| !self.dir.is_loaded(id))
            .filter(|id| self.failed.get(*id) == Some(&FailKind::Permanent))
            .collect();
        if out.done > 0 {
            out.total = out.total.saturating_sub(refused.len());
        }
        out
    }

    /// Where one song is.
    pub fn song_state(&self, track_id: &str) -> SongState {
        if self.dir.is_loaded(track_id) {
            SongState::Loaded
        } else if !self.dir.is_needed(track_id) && !self.is_running(track_id) {
            SongState::NotLoaded
        } else {
            self.missing_state(track_id)
        }
    }

    /// The state of a song that is wanted and not on the device.
    fn missing_state(&self, track_id: &str) -> SongState {
        if let Some(run) = self.running.iter().find(|r| r.track_id == track_id) {
            if self.connection().is_some() && !self.network_allows() {
                // The system holds it until the line is back.
                return SongState::WaitingForWifi;
            }
            SongState::Loading {
                done: run.done,
                total: run.total,
            }
        } else if self.failed.contains_key(track_id) {
            SongState::Failed
        } else if !self.network_allows() {
            SongState::WaitingForWifi
        } else {
            SongState::Queued
        }
    }

    fn is_running(&self, track_id: &str) -> bool {
        self.running.iter().any(|r| r.track_id == track_id)
    }

    /// Where one collection is.
    pub fn collection_state(&self, key: &str) -> CollectionState {
        let Some(c) = self.dir.collection(key) else {
            return CollectionState::NotLoaded;
        };
        let total = c.tracks.len();
        let done = match self.dir.progress(key) {
            Progress::NotLoaded => return CollectionState::NotLoaded,
            Progress::Whole => return CollectionState::Loaded,
            Progress::Partial { done, .. } => done,
        };
        if total == 0 {
            return CollectionState::NotLoaded;
        }
        let mut any_open = false;
        for t in c.tracks.iter().filter(|t| !self.dir.is_loaded(&t.id)) {
            match self.missing_state(&t.id) {
                SongState::Loading { .. } => return CollectionState::Loading { done, total },
                SongState::Failed => {}
                _ => any_open = true,
            }
        }
        if !any_open {
            CollectionState::Failed
        } else if self.network_allows() {
            CollectionState::Queued
        } else {
            CollectionState::WaitingForWifi
        }
    }

    /// The song `transfer` is loading, if it runs now.
    pub fn song_of(&self, transfer: TransferId) -> Option<&str> {
        self.running
            .iter()
            .find(|run| run.transfer == transfer)
            .map(|run| run.track_id.as_str())
    }

    /// Where the file of a running transfer (song or cover) lands, relative to the data directory.
    pub fn target_of(&self, transfer: TransferId) -> Option<String> {
        let songs = self.running.iter().map(|r| (r.transfer, &r.name));
        let cover = self.cover.as_ref().map(|c| (c.transfer, &c.name));
        songs
            .chain(cover)
            .find(|(t, _)| *t == transfer)
            .map(|(_, name)| format!("{}/{name}", self.folder))
    }

    /// **Where every download stands**, for the screens (see [`DownloadSnapshot`]): every song a
    /// collection wants or that lies on the device, every collection, the bytes in use.
    pub fn snapshot(&self) -> DownloadSnapshot {
        let mut songs = BTreeMap::new();
        for id in self.dir.needed_ids() {
            songs.insert(id.to_owned(), self.song_state(id).in_steps());
        }
        for f in self.dir.files() {
            songs.entry(f.track.id.clone()).or_insert(SongState::Loaded);
        }
        let collections = self
            .dir
            .collections()
            .map(|c| {
                let key = c.reference.key();
                let state = self.collection_state(&key);
                (key, state)
            })
            .collect();
        DownloadSnapshot {
            songs,
            collections,
            used_bytes: self.dir.used(),
        }
    }

    /// The tracks of a collection that are missing.
    pub fn missing(&self, key: &str) -> Vec<&Track> {
        self.dir.missing(key)
    }

    /// Where the cover of an album lies, relative to the data directory, when it is on the device.
    pub fn cover_path(&self, album_id: &str) -> Option<String> {
        self.dir
            .cover(album_id)
            .map(|name| format!("{}/{name}", self.folder))
    }

    /// The cover on the device that stands for the picture at this server address, relative to the data
    /// directory: a picture of an album with songs here, or of one of its songs.
    pub fn cover_for_address(&self, address: &str) -> Option<String> {
        let wanted = picture_id(address)?;
        let album = self.dir.covers().map(|(album, _)| album).find(|album| {
            // Navidrome names pictures `al-<album>_<stamp>`.
            wanted == *album
                || wanted
                    .strip_prefix("al-")
                    .and_then(|rest| rest.strip_prefix(*album))
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        });
        let album = album.or_else(|| {
            self.dir.files().find_map(|file| {
                let image = file.track.image.as_ref()?;
                (image.id == wanted).then_some(file.track.album_id.as_deref()?)
            })
        })?;
        self.cover_path(album)
    }

    /// Where the file of a loaded track lies, relative to the data directory.
    pub fn local_path(&self, track_id: &str) -> Option<String> {
        self.dir
            .file(track_id)
            .map(|f| format!("{}/{}", self.folder, f.path))
    }

    /// **A loaded song plays from its file.** The route to the file, when the track is on the
    /// device. `root` is the absolute path of the host's data directory; the address is a `file://`
    /// URL (spaces and other characters percent-encoded).
    pub fn local_route(&self, track_id: &str, root: &str) -> Option<PlayRoute> {
        let file = self.dir.file(track_id)?;
        let path = format!(
            "{}/{}/{}",
            root.trim_end_matches('/'),
            self.folder,
            file.path
        );
        let transcoded = file.kind == PlayKind::Transcoded;
        Some(PlayRoute {
            address: file_url(&path),
            mime: file.mime.clone(),
            kind: file.kind,
            format: file.track.format.clone(),
            transcode: transcoded.then(|| Transcode {
                codec: "mp3".into(),
                bitrate_kbps: stored_kbps(file),
            }),
            session: None,
        })
    }

    /// The route to play a track: its file when loaded, else the server's `remote` route.
    pub fn playback_route(
        &self,
        track_id: &str,
        remote: Option<PlayRoute>,
        root: &str,
    ) -> Option<PlayRoute> {
        self.local_route(track_id, root).or(remote)
    }

    /// What the library's pinned "Geladen" row and the offline lists show: every collection in the
    /// directory, also those not complete yet.
    pub fn downloaded(&self) -> Downloaded {
        let albums = self
            .dir
            .collections_of(CollectionKind::Album)
            .into_iter()
            .map(|c| Album {
                image: c.reference.image.clone(),
                track_count: u32::try_from(c.tracks.len()).ok(),
                added: Some(c.created),
                ..Album::new(c.reference.id.clone(), c.reference.title.clone())
            })
            .collect();
        let playlists = self
            .dir
            .collections_of(CollectionKind::Playlist)
            .into_iter()
            .map(|c| Playlist {
                image: c.reference.image.clone(),
                ..Playlist::new(c.reference.id.clone(), c.reference.title.clone())
            })
            .collect();
        Downloaded {
            albums,
            playlists,
            songs: self.dir.files().count(),
            ..Downloaded::default()
        }
        .with_files(&self.dir)
    }

    // ---------------------------------------------------------------- input

    /// A user action.
    pub fn intent(&mut self, intent: Intent, routes: &dyn DownloadRoutes) -> Vec<Command> {
        let mut out = Vec::new();
        match intent {
            Intent::Add {
                reference,
                tracks,
                free_space,
                now,
            } => self.add(reference, tracks, free_space, now, routes, &mut out),
            Intent::Update {
                reference,
                tracks,
                free_space,
                now,
            } => self.update(reference, tracks, free_space, now, routes, &mut out),
            Intent::Remove { key } => self.remove(&key, routes, &mut out),
            Intent::AddSong {
                track,
                free_space,
                now,
            } => self.add_song(track, free_space, now, routes, &mut out),
            Intent::RemoveSong { id } => self.remove_song(&id, routes, &mut out),
            Intent::RemoveAll => {
                self.cancel_songs(|_| true, &mut out);
                self.cancel_cover(&mut out);
                for f in self.dir.clear() {
                    self.delete(&f.path, &mut out);
                }
                self.prune_covers(&mut out);
                self.failed.clear();
                self.cover_failed.clear();
                out.push(Command::Save);
            }
            Intent::RemoveOrphans => {
                let orphans = self.dir.remove_orphans();
                let any = !orphans.is_empty();
                for f in orphans {
                    self.delete(&f.path, &mut out);
                }
                if self.prune_covers(&mut out) || any {
                    out.push(Command::Save);
                }
            }
            Intent::SetWifiOnly(value) => {
                if value != self.wifi_only {
                    self.wifi_only = value;
                    // What runs was started under the old rule, and the host cannot change it on the
                    // way: it would wait for Wi-Fi for ever, or go on over mobile data.
                    self.cancel_songs(|_| true, &mut out);
                    self.cancel_cover(&mut out);
                    self.connection_changed(routes, &mut out);
                }
            }
            Intent::Continue => {
                self.stopped = false;
                self.retry_marks();
                self.pump(routes, &mut out);
            }
            Intent::Retry => {
                if self.retry_due() {
                    self.retry_failed_last();
                    self.pump(routes, &mut out);
                }
            }
            Intent::Stop => {
                self.cancel_songs(|_| true, &mut out);
                self.cancel_cover(&mut out);
                self.stopped = true;
            }
            Intent::HoldSmart(true) => {
                self.smart_held = true;
                let own = self.own_ids();
                self.cancel_songs(|id| !own.contains(id), &mut out);
                self.pump(routes, &mut out);
            }
            Intent::HoldSmart(false) => {
                self.smart_held = false;
                self.pump(routes, &mut out);
            }
            Intent::Background(on) => {
                self.background = on;
                if self.retry_due() {
                    self.retry_failed_last();
                }
                self.pump(routes, &mut out);
            }
            Intent::HandAhead(on) => {
                self.hand_ahead = on;
                self.pump(routes, &mut out);
            }
        }
        out
    }

    /// A report of the host.
    pub fn event(&mut self, event: Event, routes: &dyn DownloadRoutes) -> Vec<Command> {
        let mut out = Vec::new();
        match event {
            Event::Progress {
                transfer,
                done,
                total,
            } => {
                // Only for a song that loads now, and never backwards: a late report of the
                // one before must not overwrite the new bar.
                if let Some(run) = self.running.iter_mut().find(|r| r.transfer == transfer) {
                    run.done = run.done.max(done);
                    run.total = total.or(run.total);
                }
            }
            Event::Finished {
                transfer,
                size,
                now,
            } => {
                // An answer without a body is no song and no picture, whatever its status says.
                if size == 0 && self.target_of(transfer).is_some() {
                    self.failed(transfer, FailKind::Transient, routes, &mut out);
                } else {
                    self.finished(transfer, size, now, routes, &mut out);
                }
            }
            Event::Failed { transfer, kind } => self.failed(transfer, kind, routes, &mut out),
            Event::NetworkChanged { connection, now } => {
                let due = self.net.due();
                if self.net.report(connection, now).is_some() {
                    self.connection_changed(routes, &mut out);
                }
                let after = self.net.due();
                if let Some(at) = after.filter(|_| after != due) {
                    out.push(Command::WakeAt { at });
                }
            }
            Event::Tick { now } => {
                if self.net.check(now).is_some() {
                    self.connection_changed(routes, &mut out);
                }
                // Too early (the timer fired before the candidate held): arm it again.
                if let Some(at) = self.net.due() {
                    out.push(Command::WakeAt { at });
                }
            }
            Event::FileMissing { track_id } => {
                if self.dir.is_loaded(&track_id) {
                    self.dir.forget(&track_id);
                    self.prune_covers(&mut out);
                    out.push(Command::Save);
                    self.pump(routes, &mut out);
                }
            }
            Event::TransfersAlive(transfers) => self.left_over = transfers,
            Event::FolderListed { files, now } => {
                self.reconcile(files, now, routes, &mut out);
            }
        }
        out
    }

    /// **Asks the host what is really in the account's folder**, once at start. Until the answer
    /// ([`Event::FolderListed`]) nothing loads, so a file that lands meanwhile is never taken for
    /// a stray one. A host that cannot list the folder simply does not call this.
    pub fn scan_request(&mut self) -> Command {
        self.awaiting_scan = true;
        Command::ListFolder {
            path: self.folder.clone(),
        }
    }

    // ---------------------------------------------------------------- the steps

    /// Sets the directory right by the files that are on the disk (see [`super::reconcile`]):
    /// * a recorded file that is gone is forgotten (its track is queued again), a changed size
    ///   is corrected;
    /// * a recorded file that is empty is deleted and forgotten, so its track loads again;
    /// * a file of ours that the directory does not know is taken over when a collection wants
    ///   that song and the file is whole (size above 0, and the server's size when it gave
    ///   one); otherwise it is deleted, as is every half-loaded file;
    /// * files that do not look like ours are never touched.
    fn reconcile(
        &mut self,
        files: Vec<DiskFile>,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        self.awaiting_scan = false;
        let on_disk: BTreeMap<String, u64> = files
            .into_iter()
            .filter(|f| !f.name.is_empty() && !f.name.contains('/'))
            .map(|f| (f.name, f.size))
            .collect();
        let mut changed = false;

        // 1. What the directory has but the disk has not (or has with another size).
        let recorded: Vec<(String, String, u64)> = self
            .dir
            .files()
            .map(|f| (f.track.id.clone(), f.path.clone(), f.size))
            .collect();
        for (id, path, size) in recorded {
            match on_disk.get(&path) {
                None => {
                    self.dir.forget(&id);
                    changed = true;
                }
                // An empty file an earlier run took for the song; step 2 deletes it as a stray one.
                Some(0) => {
                    self.dir.forget(&id);
                    changed = true;
                }
                Some(&actual) if actual != size => {
                    if let Some(mut file) = self.dir.file(&id).cloned() {
                        file.size = actual;
                        self.dir.record(file);
                        changed = true;
                    }
                }
                Some(_) => {}
            }
        }
        changed |= self
            .dir
            .drop_covers_not_in(|name| on_disk.contains_key(name));

        // 2. What the disk has but the directory does not know.
        let mut known: BTreeSet<String> = self.dir.files().map(|f| f.path.clone()).collect();
        known.extend(self.dir.covers().map(|(_, n)| n.to_owned()));
        known.extend(self.running.iter().map(|r| r.name.clone()));
        known.extend(self.cover.as_ref().map(|c| c.name.clone()));
        // Songs a collection wants and the disk may have: by the name they would be given.
        let mut wanted: BTreeMap<String, (Track, PlayKind, Option<String>)> = BTreeMap::new();
        for track in self.dir.collections().flat_map(|c| c.tracks.iter()) {
            if self.dir.is_loaded(&track.id) {
                continue;
            }
            if let Some(route) = routes.route_for(track) {
                let (name, mime) = file_for(track, &route);
                wanted
                    .entry(name)
                    .or_insert((track.clone(), route.kind, mime));
            }
        }
        let mut strays = Vec::new();
        for (name, size) in &on_disk {
            if known.contains(name) || !is_ours(name) {
                continue;
            }
            let whole = *size > 0 && !is_partial(name);
            match wanted.get(name) {
                Some((track, kind, mime))
                    if whole
                        && (*kind == PlayKind::Transcoded
                            || track.size_bytes.is_none_or(|n| n == *size)) =>
                {
                    self.failed.remove(&track.id);
                    self.dir.record(StoredFile {
                        track: track.clone(),
                        path: name.clone(),
                        size: *size,
                        kind: *kind,
                        mime: mime.clone(),
                        loaded_at: now,
                    });
                    changed = true;
                }
                _ => strays.push(name.clone()),
            }
        }
        // Covers of albums that have a song on the device.
        let albums: BTreeSet<String> = self
            .dir
            .files()
            .filter_map(|f| f.track.album_id.clone())
            .collect();
        strays.retain(|name| {
            let album = albums.iter().find(|a| &cover_name(a) == name);
            match album {
                Some(a)
                    if on_disk.get(name).is_some_and(|s| *s > 0) && self.dir.cover(a).is_none() =>
                {
                    self.dir.record_cover(a.clone(), name.clone());
                    changed = true;
                    false
                }
                _ => true,
            }
        });
        for name in strays {
            self.delete(&name, out);
        }
        changed |= self.prune_covers(out);
        if changed {
            out.push(Command::Save);
        }
        self.take_over(&wanted, out);
        self.pump(routes, out);
    }

    /// The transfers an earlier run left behind: a song that is still wanted and missing goes on,
    /// everything else stops. `wanted`: the missing songs by the file name they would be given.
    fn take_over(
        &mut self,
        wanted: &BTreeMap<String, (Track, PlayKind, Option<String>)>,
        out: &mut Vec<Command>,
    ) {
        let own = self.own_ids();
        for (transfer, path) in std::mem::take(&mut self.left_over) {
            if self.target_of(transfer).is_some() {
                continue;
            }
            let name = path
                .strip_prefix(self.folder.as_str())
                .and_then(|rest| rest.strip_prefix('/'));
            let song = name.and_then(|n| wanted.get(n)).filter(|(track, ..)| {
                !self.stopped
                    && !self.dir.is_loaded(&track.id)
                    && !self.is_running(&track.id)
                    && (!self.smart_held || own.contains(&track.id))
            });
            match (name, song) {
                (Some(name), Some((track, kind, mime))) => self.running.push(Running {
                    transfer,
                    track_id: track.id.clone(),
                    name: name.to_owned(),
                    kind: *kind,
                    mime: mime.clone(),
                    done: 0,
                    total: track.size_bytes.filter(|_| *kind != PlayKind::Transcoded),
                }),
                (name, _) => {
                    if let Some(name) = name {
                        self.remember_cancelled(transfer, name.to_owned());
                    }
                    out.push(Command::Cancel { transfer });
                }
            }
        }
    }

    /// The songs the user asked for, not only the smart set.
    fn own_ids(&self) -> BTreeSet<String> {
        let own = self.dir.manual_ids();
        own.into_iter().map(|id| id.to_string()).collect()
    }

    fn add(
        &mut self,
        reference: CollectionRef,
        tracks: Vec<Track>,
        free_space: Option<u64>,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        let loadable = matches!(
            reference.kind,
            CollectionKind::Album | CollectionKind::Playlist | CollectionKind::Audiobook
        );
        if !loadable || tracks.is_empty() {
            return;
        }
        // Check first whether it fits: better to say so before than after half of it.
        let needed = tracks
            .iter()
            .filter(|t| !self.dir.is_loaded(&t.id))
            .filter_map(|t| expected_bytes(t, routes.route_for(t).as_ref()))
            .fold(0u64, u64::saturating_add);
        if let Some(free) = free_space
            && needed > 0
            && free
                < needed
                    .saturating_add(self.queued_bytes(&tracks, routes))
                    .saturating_add(SPACE_PADDING)
        {
            out.push(Command::Notice(Notice::NotEnoughSpace));
            return;
        }
        self.set_tracks(reference, tracks, now, routes, out);
        match self.waiting() {
            Some(Wait::NoNetwork) => out.push(Command::Notice(Notice::WaitsForNetwork)),
            Some(Wait::WifiOnly) => out.push(Command::Notice(Notice::WaitsForWifi)),
            None => {}
        }
    }

    /// A collection on the device follows the server. The user did not ask just now, so there is no
    /// word about a missing network; songs that do not fit stay out, the rest is brought up to date.
    fn update(
        &mut self,
        reference: CollectionRef,
        mut tracks: Vec<Track>,
        free_space: Option<u64>,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        let Some(old) = self.dir.collection(&reference.key()) else {
            return;
        };
        let known: BTreeSet<&str> = old.tracks.iter().map(|t| t.id.as_str()).collect();
        let new_bytes = tracks
            .iter()
            .filter(|t| !known.contains(t.id.as_str()) && !self.dir.is_loaded(&t.id))
            .filter_map(|t| expected_bytes(t, routes.route_for(t).as_ref()))
            .fold(0u64, u64::saturating_add);
        if let Some(free) = free_space
            && new_bytes > 0
            && free
                < new_bytes
                    .saturating_add(self.queued_bytes(&tracks, routes))
                    .saturating_add(SPACE_PADDING)
        {
            let left_out: BTreeSet<String> = tracks
                .iter()
                .filter(|t| !known.contains(t.id.as_str()) && !self.dir.is_loaded(&t.id))
                .map(|t| t.id.clone())
                .collect();
            tracks.retain(|t| !left_out.contains(&t.id));
            if self.no_room.get(&reference.key()) != Some(&left_out) {
                self.no_room.insert(reference.key(), left_out);
                out.push(Command::Notice(Notice::NotEnoughSpace));
            }
        } else {
            self.no_room.remove(&reference.key());
        }
        let same = old.reference.title == reference.title
            && old.reference.image == reference.image
            && old
                .tracks
                .iter()
                .map(|t| &t.id)
                .eq(tracks.iter().map(|t| &t.id));
        if !same {
            self.set_tracks(reference, tracks, now, routes, out);
        }
    }

    /// Takes over the tracks of a collection: files nothing needs any more go, what is missing
    /// loads.
    fn set_tracks(
        &mut self,
        reference: CollectionRef,
        tracks: Vec<Track>,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        let smart = reference.key() == SMART_KEY;
        self.dir.add_collection(reference, tracks, now);
        // The new list can have dropped tracks (an album that lost one): their files go.
        for f in self.dir.remove_orphans() {
            self.delete(&f.path, out);
        }
        self.drop_unneeded_state(out);
        self.prune_covers(out);
        out.push(Command::Save);
        if !smart {
            self.retry_marks();
        } else if self.halted {
            // Nobody asked for this one: a song that fails again and again keeps its place at the
            // end, or it would hold up the others after every plan.
            self.retry_failed_last();
        }
        self.pump(routes, out);
    }

    /// The bytes the user's songs still take that wait or load already, without those in `asked`.
    /// The smart songs do not count: they give way when space is short.
    fn queued_bytes(&self, asked: &[Track], routes: &dyn DownloadRoutes) -> u64 {
        let asked: BTreeSet<&str> = asked.iter().map(|t| t.id.as_str()).collect();
        let manual = self.dir.manual_ids();
        self.dir
            .queue()
            .into_iter()
            .filter(|t| manual.contains(t.id.as_str()) && !asked.contains(t.id.as_str()))
            .filter(|t| self.failed.get(&t.id) != Some(&FailKind::Permanent))
            .filter_map(|t| expected_bytes(t, routes.route_for(t).as_ref()))
            .fold(0u64, u64::saturating_add)
    }

    fn remove(&mut self, key: &str, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        if self.dir.collection(key).is_none() {
            return;
        }
        for f in self.dir.remove(key) {
            self.delete(&f.path, out);
        }
        self.drop_unneeded_state(out);
        self.prune_covers(out);
        out.push(Command::Save);
        self.pump(routes, out);
    }

    /// One song on its own: the space check of a collection, then the single-song set.
    fn add_song(
        &mut self,
        track: Track,
        free_space: Option<u64>,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        if self.dir.is_single(&track.id) {
            // Asked twice: at most a retry of a failed one.
            self.retry_marks();
            self.pump(routes, out);
            return;
        }
        let needed = if self.dir.is_loaded(&track.id) {
            0
        } else {
            expected_bytes(&track, routes.route_for(&track).as_ref()).unwrap_or(0)
        };
        if let Some(free) = free_space
            && needed > 0
            && free
                < needed
                    .saturating_add(self.queued_bytes(std::slice::from_ref(&track), routes))
                    .saturating_add(SPACE_PADDING)
        {
            out.push(Command::Notice(Notice::NotEnoughSpace));
            return;
        }
        self.dir.add_song(track, now);
        out.push(Command::Save);
        self.retry_marks();
        self.pump(routes, out);
        match self.waiting() {
            Some(Wait::NoNetwork) => out.push(Command::Notice(Notice::WaitsForNetwork)),
            Some(Wait::WifiOnly) => out.push(Command::Notice(Notice::WaitsForWifi)),
            None => {}
        }
    }

    fn remove_song(&mut self, id: &str, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        if !self.dir.is_single(id) {
            self.say_why_it_stays(id, out);
            return;
        }
        for f in self.dir.remove_song(id) {
            self.delete(&f.path, out);
        }
        self.say_why_it_stays(id, out);
        self.drop_unneeded_state(out);
        self.prune_covers(out);
        out.push(Command::Save);
        self.pump(routes, out);
    }

    /// The hint for a song that was to go and stays, by who still wants it.
    fn say_why_it_stays(&self, id: &str, out: &mut Vec<Command>) {
        if self.dir.manual_ids().contains(id) {
            out.push(Command::Notice(Notice::StillNeeded));
        } else if self.dir.is_needed(id) {
            out.push(Command::Notice(Notice::KeptBySmart));
        }
    }

    /// Deletes the covers of albums with no song on the device any more and stops the cover that
    /// loads for such an album. Returns whether anything changed (the directory needs saving).
    fn prune_covers(&mut self, out: &mut Vec<Command>) -> bool {
        let names = self.dir.prune_covers();
        let mut changed = !names.is_empty();
        for name in names {
            self.delete(&name, out);
        }
        if self
            .cover
            .as_ref()
            .is_some_and(|c| !self.dir.album_has_file(&c.album_id))
        {
            self.cancel_cover(out);
            changed = true;
        }
        self.cover_failed.retain(|a| self.dir.album_has_file(a));
        changed
    }

    /// Forgets failures of songs no collection wants, and stops the transfer of such a song.
    fn drop_unneeded_state(&mut self, out: &mut Vec<Command>) {
        let needed: Vec<String> = self
            .dir
            .needed_ids()
            .into_iter()
            .map(str::to_owned)
            .collect();
        self.failed.retain(|id, _| needed.contains(id));
        self.cancel_songs(|id| !needed.iter().any(|n| n == id), out);
    }

    fn finished(
        &mut self,
        transfer: TransferId,
        size: u64,
        now: UnixMillis,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        if self.cover.as_ref().is_some_and(|c| c.transfer == transfer) {
            self.cover_finished(routes, out);
            return;
        }
        // Done before the folder was listed: the listing finds the file.
        self.left_over.retain(|(t, _)| *t != transfer);
        let Some(at) = self.running.iter().position(|r| r.transfer == transfer) else {
            // The report of a transfer that was cancelled: its file may still have landed.
            if let Some(name) = self.cancelled.remove(&transfer) {
                let in_use = self.dir.files().any(|f| f.path == name)
                    || self.dir.covers().any(|(_, n)| n == name)
                    || self.running.iter().any(|r| r.name == name)
                    || self.cover.as_ref().is_some_and(|c| c.name == name);
                if !in_use {
                    self.delete(&name, out);
                }
            }
            return;
        };
        let run = self.running.remove(at);
        // Only record what is still needed: the collection can have been removed while loading.
        let track = self
            .dir
            .collections()
            .flat_map(|c| c.tracks.iter())
            .find(|t| t.id == run.track_id)
            .cloned();
        match track {
            Some(track) => {
                self.failed.remove(&run.track_id);
                self.failures = 0;
                if self.halted && self.hands_batches() {
                    // The server is there again, and nobody else may come to say so.
                    self.retry_failed_last();
                }
                self.dir.record(StoredFile {
                    track,
                    path: run.name,
                    size,
                    kind: run.kind,
                    mime: run.mime,
                    loaded_at: now,
                });
                out.push(Command::Save);
            }
            None => self.delete(&run.name, out),
        }
        self.pump(routes, out);
    }

    fn failed(
        &mut self,
        transfer: TransferId,
        kind: FailKind,
        routes: &dyn DownloadRoutes,
        out: &mut Vec<Command>,
    ) {
        if self.cover.as_ref().is_some_and(|c| c.transfer == transfer) {
            // A cover that fails leaves nothing behind and does not stop the songs.
            if let Some(run) = self.cover.take() {
                self.delete(&run.name, out);
                self.cover_failed.insert(run.album_id);
            }
            self.pump(routes, out);
            return;
        }
        self.left_over.retain(|(t, _)| *t != transfer);
        let Some(at) = self.running.iter().position(|r| r.transfer == transfer) else {
            self.cancelled.remove(&transfer);
            return;
        };
        let run = self.running.remove(at);
        // A failed transfer leaves nothing behind: a cancelled earlier one may have landed its file
        // in this very path meanwhile, and nothing else would ever delete it.
        self.delete(&run.name, out);
        self.failed.insert(run.track_id, kind);
        if kind == FailKind::Transient {
            self.failures += 1;
        }
        // The server went away: the whole batch fails, said once.
        if kind == FailKind::Permanent || (!self.halted && self.failures == 1) {
            out.push(Command::Notice(Notice::SongFailed));
        }
        if kind == FailKind::Transient
            && (!self.hands_batches() || self.failures >= FAILURES_IN_A_ROW)
        {
            // Do not circle without a network: the next trigger goes on.
            self.halted = true;
        }
        self.pump(routes, out);
    }

    /// The cover loaded: record it when its album still has a song on the device, else delete it.
    fn cover_finished(&mut self, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        if let Some(run) = self.cover.take() {
            if self.dir.album_has_file(&run.album_id) {
                self.dir.record_cover(run.album_id, run.name);
                out.push(Command::Save);
            } else {
                self.delete(&run.name, out);
            }
        }
        self.pump(routes, out);
    }

    /// The network or its rule changed: a new try, and a running transfer that is no longer
    /// allowed stops, unless the system holds a batch: it waits for the line by itself.
    fn connection_changed(&mut self, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        self.retry_marks();
        if !self.network_allows() && !self.hands_batches() {
            self.cancel_songs(|_| true, out);
            self.cancel_cover(out);
        }
        self.pump(routes, out);
    }

    /// A trigger for a new try: what failed for now gets another go.
    fn retry_marks(&mut self) {
        self.halted = false;
        self.failures = 0;
        self.failed.retain(|_, k| *k == FailKind::Permanent);
        self.later.clear();
        self.cover_failed.clear();
    }

    /// Whether the system gets songs ahead of time and carries on with them alone.
    fn hands_batches(&self) -> bool {
        self.background || self.hand_ahead
    }

    /// Whether an error stopped the run or left a song of a batch behind.
    fn retry_due(&self) -> bool {
        self.halted || self.failed.values().any(|k| *k == FailKind::Transient)
    }

    /// A new try after an error stopped the run; what failed for now goes behind the rest.
    fn retry_failed_last(&mut self) {
        let mut later = std::mem::take(&mut self.later);
        later.extend(
            self.failed
                .iter()
                .filter(|(_, kind)| **kind == FailKind::Transient)
                .map(|(id, _)| id.clone()),
        );
        self.retry_marks();
        self.later = later;
    }

    /// Starts what is due: the next song and the next missing cover, each when nothing of its own
    /// kind runs and the rules allow it.
    fn pump(&mut self, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        self.pump_songs(routes, out);
        self.pump_cover(routes, out);
    }

    /// Starts the cover of an album that has a song on the device and no cover yet (the old
    /// app did it right after the song): one per album, none when it is on the disk already.
    fn pump_cover(&mut self, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        while self.cover.is_none()
            && !self.stopped
            && !self.halted
            && !self.awaiting_scan
            && self.network_allows()
        {
            let Some((album_id, image)) = self.dir.missing_cover(&self.cover_failed) else {
                return;
            };
            let Some(url) = routes.cover_url(&image) else {
                self.cover_failed.insert(album_id);
                continue;
            };
            let name = cover_name(&album_id);
            let transfer = next_transfer();
            out.push(Command::DownloadCover {
                transfer,
                url,
                path: format!("{}/{name}", self.folder),
                allow_cellular: !self.wifi_only,
            });
            self.cover = Some(RunningCover {
                transfer,
                album_id,
                name,
            });
        }
    }

    /// Whether the song `id` may be handed out next to the ones that run. Back in the front, what is
    /// left of a batch of smart songs does not hold up a song the user asked for.
    fn has_room(&self, id: &str, own: &BTreeSet<String>) -> bool {
        if self.background {
            return self.running.len() < BACKGROUND_BATCH;
        }
        if self.hand_ahead && own.contains(id) {
            return self.running.len() < BACKGROUND_BATCH;
        }
        let batch = self.running.len() > 1;
        !self
            .running
            .iter()
            .any(|r| !batch || !own.contains(id) || own.contains(&r.track_id))
    }

    /// Starts the next songs when there is room and the rules allow it.
    fn pump_songs(&mut self, routes: &dyn DownloadRoutes, out: &mut Vec<Command>) {
        let own = self.own_ids();
        while !self.stopped && !self.halted && !self.awaiting_scan && self.network_allows() {
            let next = {
                self.dir
                    .queue()
                    .into_iter()
                    .filter(|t| !self.smart_held || own.contains(&t.id))
                    .filter(|t| !self.is_running(&t.id))
                    .find(|t| !self.failed.contains_key(&t.id) && !self.later.contains(&t.id))
                    .cloned()
            };
            let Some(track) = next else {
                if self.later.is_empty() {
                    return;
                }
                // Only the ones that failed before are left: now it is their turn.
                self.later.clear();
                continue;
            };
            if !self.has_room(&track.id, &own) {
                return;
            }
            let Some(route) = routes.route_for(&track) else {
                // No address: this one will not load, the rest goes on.
                self.failed.insert(track.id, FailKind::Permanent);
                continue;
            };
            let (name, mime) = file_for(&track, &route);
            let total = expected_bytes(&track, Some(&route));
            let transfer = next_transfer();
            out.push(Command::Download {
                transfer,
                url: route.address,
                path: format!("{}/{name}", self.folder),
                allow_cellular: !self.wifi_only,
            });
            self.running.push(Running {
                transfer,
                track_id: track.id,
                name,
                kind: route.kind,
                mime,
                done: 0,
                total,
            });
        }
    }

    /// Stops the songs that load now and match.
    fn cancel_songs(&mut self, stops: impl Fn(&str) -> bool, out: &mut Vec<Command>) {
        let (gone, stay) = std::mem::take(&mut self.running)
            .into_iter()
            .partition(|r| stops(&r.track_id));
        self.running = stay;
        let gone: Vec<Running> = gone;
        for run in gone {
            self.remember_cancelled(run.transfer, run.name);
            out.push(Command::Cancel {
                transfer: run.transfer,
            });
        }
    }

    fn cancel_cover(&mut self, out: &mut Vec<Command>) {
        if let Some(run) = self.cover.take() {
            self.remember_cancelled(run.transfer, run.name);
            out.push(Command::Cancel {
                transfer: run.transfer,
            });
        }
    }

    fn remember_cancelled(&mut self, transfer: TransferId, name: String) {
        self.cancelled.insert(transfer, name);
        while self.cancelled.len() > CANCELLED_KEPT {
            self.cancelled.pop_first();
        }
    }

    fn delete(&self, name: &str, out: &mut Vec<Command>) {
        out.push(Command::Delete {
            path: format!("{}/{name}", self.folder),
        });
    }
}

/// `file://` and the path with everything but unreserved characters and `/` percent-encoded.
pub fn file_url(absolute_path: &str) -> String {
    let mut url = String::from("file://");
    for byte in absolute_path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                url.push(char::from(byte));
            }
            other => url.push_str(&format!("%{other:02X}")),
        }
    }
    url
}
