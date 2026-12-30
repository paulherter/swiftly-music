//! **`PlayerVm`: the audio player of Swiftly Music.** It owns the pure state machine
//! (`swiftly_queue::player::Player`), carries out its commands and shows the result as two parts:
//! `now` (what plays, for the mini player and the full player) and `queue`.
//!
//! * **Engine.** The machine's engine commands go to an [`AudioEngine`] the host brings (AVFoundation
//!   on Apple); what the engine does comes back through [`PlayerVm::engine_event`]. The trait has the
//!   eight methods of `swiftly_queue::player::AudioEngine`, defined here so the UniFFI crate can
//!   export it as a foreign trait.
//! * **Net work** runs on the host's [`Spawner`]: resolving the address (`play_route`), play reports
//!   and listens (`report`, `scrobble`, kept in order by one serial outbox), listens that failed offline
//!   (the account store), the radio (`instant_mix`), the heart (`set_favourite`).
//! * **Timers.** The machine names the next time it needs a `Tick` (`next_deadline_from`); the VM
//!   sleeps to it on the host's [`Sleeper`] and feeds the tick. No timer runs while nothing is due.
//! * **One door.** Every input (intent, engine event, answer of a task) goes through `feed`: inputs
//!   are queued and one caller at a time drains them, so an engine that answers from inside a call
//!   cannot dead-lock or reorder, and commands run outside the lock.
//!
//! Metadata: the machine knows only [`QueueItem`]s (ids, length, loudness). The VM keeps the
//! [`Track`]s of the queue in a side map (title, artist, cover, heart) and stores them next to every
//! saved queue, so a restored queue can be drawn without the network.
//!
//! **Where Connect fits (C1).** The output of the machine is [`OutputTarget`]: this device (the
//! engine is the local one) or later a remote session (the engine is a proxy that forwards the eight
//! calls to the other device, and its position and state come back as [`AudioEvent`]s). Swap it with
//! [`PlayerVm::set_output`]. Nothing else in the VM knows which one it is.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_images::CoverTint;
use swiftly_l10n::Translator;
use swiftly_music::model::{ArtistRef, AudioFormat, CollectionKind, CollectionRef, Track};
use swiftly_music::offline::{DownloadState, Offline};
use swiftly_music::persist::AccountStore;
use swiftly_music::source::{
    FavouriteTarget, ListQuery, MixTarget, PlayKind as RouteKind, PlayReport, PlayRoute,
    PlaybackState, TrackSort,
};
use swiftly_music::{AccountKey, MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_queue::item::QueueItem;
use swiftly_queue::pending::PendingListen;
use swiftly_queue::play_rule::{
    self, AudioFormat as RuleFormat, Conversion, PlayKind as RuleKind, PlayPath,
};
use swiftly_queue::player::{
    Command, EngineCommand, Input, Intent, Now as MachineNow, Player, Report, ReportKind,
    Resolution, Scrobble, Settings,
};
use swiftly_queue::queue::{EntryId, QueueEntry, SplitMix64, TakenOut};
use swiftly_queue::radio;
use swiftly_runtime::Clock;
use swiftly_runtime::bell::{Bell, Changed};
use swiftly_settings::Value;

use crate::core::MusicCore;
use crate::downloaded::titled;
use crate::host::{Sleeper, SleeperTimer};
use crate::library_page::{SHUFFLE_SONGS, SHUFFLED_SONGS};
use crate::lyrics_part::{LyricsLive, LyricsPart, Wanted};
use crate::play::{
    PlayRequest, PlaySink, SONG_MIX_SIZE, is_passing_mix, request_song_download, song_mix_of,
};
use crate::sign_in_text::music_error_text;
use crate::sleep_timer::{
    SleepChoice, SleepEvent, SleepMenu, SleepState, SongClock, reduce, sleep_menu,
};
use crate::start::GENRE_MIX_PREFIX;
use crate::view::{ImageUrls, Now, tint_key};
use swiftly_music::lrclib::LrcLibClient;
use swiftly_music::lyrics_lookup::LyricsLookup;

use swiftly_queue::crossfade::{self, AlbumSlot};
use swiftly_queue::equalizer::EqGains;
pub use swiftly_queue::network::Connection;
pub use swiftly_queue::player::{AudioEvent, FailKind, FailReason, State as PlayState};
pub use swiftly_queue::queue::Repeat;

/// Bits of the parts of [`PlayerVm`].
pub mod player_part {
    /// What plays now.
    pub const NOW: u32 = 1;
    /// The queue.
    pub const QUEUE: u32 = 2;
    /// The lyrics of the running song.
    pub const LYRICS: u32 = 4;
    /// The sleep timer.
    pub const SLEEP: u32 = 8;
    /// The volume.
    pub const VOLUME: u32 = 16;
}

const NOW_INDEX: usize = 0;
const QUEUE_INDEX: usize = 1;
const LYRICS_INDEX: usize = 2;
const SLEEP_INDEX: usize = 3;
const VOLUME_INDEX: usize = 4;

/// The shortest sleep when a timer is armed for a time that has already passed (so a timer the
/// machine does not consume cannot spin).
const MIN_SLEEP: f64 = 0.05;

// ---------------------------------------------------------------- the engine seam

/// What the machine tells an engine to do (see `swiftly_queue::player::AudioEngine` for the contract
/// an engine keeps). Every call returns at once; results come back as [`AudioEvent`]s.
pub trait AudioEngine: Send + Sync {
    /// Opens the item at `start_s` (paused) with the volume `gain` (0..1).
    fn load(&self, url: &str, start_s: f64, gain: f32);
    /// Prepares the item that follows the running one.
    fn preload_next(&self, url: &str, gain: f32);
    /// Drops the prepared item.
    fn clear_preload(&self);
    /// Starts or resumes the sound.
    fn play(&self);
    /// Holds the sound.
    fn pause(&self);
    /// Seeks in the running item (seconds).
    fn seek(&self, seconds: f64);
    /// New volume of the running item (0..1).
    fn set_gain(&self, gain: f32);
    /// Stops and drops everything.
    fn stop(&self);
    /// Seconds of fade from the running song into the prepared one when it ends by itself (0 = exact
    /// gapless). Sent before every `preload_next` with the value for that change. Default: ignored.
    fn set_crossfade(&self, _seconds: f32) {}
    /// The equalizer curve in dB for the ten bands, all zero = bypassed. Default: ignored.
    fn set_equalizer(&self, _gains_db: EqGains) {}
}

/// Where a song sits on its album: what the server told about the track, else what the queue item knows.
fn album_slot<'a>(track: Option<&'a Track>, item: &'a QueueItem) -> AlbumSlot<'a> {
    AlbumSlot {
        album_id: track
            .and_then(|t| t.album_id.as_deref())
            .or(item.album_id.as_deref()),
        disc: track.and_then(|t| t.disc_number),
        track: track.and_then(|t| t.track_number),
    }
}

fn apply_engine(command: &EngineCommand, engine: &dyn AudioEngine) {
    match command {
        EngineCommand::Load { url, start_s, gain } => engine.load(url, *start_s, *gain),
        EngineCommand::PreloadNext { url, gain } => engine.preload_next(url, *gain),
        EngineCommand::ClearPreload => engine.clear_preload(),
        EngineCommand::Play => engine.play(),
        EngineCommand::Pause => engine.pause(),
        EngineCommand::Seek(s) => engine.seek(*s),
        EngineCommand::SetGain(g) => engine.set_gain(*g),
        EngineCommand::Stop => engine.stop(),
    }
}

/// Where the sound comes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputTarget {
    /// This device.
    ThisDevice,
    /// Another device's session (Connect): the engine is a proxy for it.
    Remote {
        /// The session's id.
        session: String,
        /// The device's name, as the screen shows it.
        name: String,
    },
}

/// The queue as the Sonos glue reads it ([`PlayerVm::sonos_view`]).
pub(crate) struct SonosView {
    /// Entry, item and metadata (if known), in play order.
    pub entries: Vec<(EntryId, QueueItem, Option<Track>)>,
    /// The running entry's place.
    pub at: Option<usize>,
    /// The repeat mode.
    pub repeat: swiftly_queue::queue::Repeat,
    /// What goes to the speaker as the next song.
    pub next: Option<EntryId>,
    /// The signed-in source.
    pub source: Option<Arc<dyn MusicSource>>,
}

// ---------------------------------------------------------------- the carousel step

/// **The one source of the carousel direction** (port of `Karussell.schritte`): how many places the
/// new song is from the old one; positive means it comes from the right. With `wrap` (repeat on) the
/// shorter way round the ring (from the first back to the last is -1). `None` where the places do
/// not say (no old place, no new one, or no change).
pub fn carousel_step(
    from: Option<usize>,
    to: Option<usize>,
    count: usize,
    wrap: bool,
) -> Option<i32> {
    // i128: the doubling below cannot overflow for any usize places.
    let (a, b) = (i128::try_from(from?).ok()?, i128::try_from(to?).ok()?);
    if a == b {
        return None;
    }
    let count = i128::try_from(count).ok()?;
    let mut d = b - a;
    if wrap && count > 1 {
        if 2 * d > count {
            d -= count;
        } else if 2 * d < -count {
            d += count;
        }
    }
    i32::try_from(d).ok()
}

// ---------------------------------------------------------------- the parts

/// The position as an anchor the screen draws from per frame (the "Stellenuhr" rule): the position at
/// `mono_at` and the rate it runs at (0 while standing). The position now is
/// `pos + rate * (PlayerVm::mono_now() - mono_at)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionAnchor {
    /// Seconds into the song at `mono_at`.
    pub pos: f64,
    /// Seconds of song per second of time: 0 or 1.
    pub rate: f64,
    /// The VM's monotonic clock (seconds) when `pos` held.
    pub mono_at: f64,
}

/// How far (seconds) the clock may leave the line a screen draws before the screen is told. Nobody
/// sees it in a progress bar, and it is never the sum of several reports: each is measured against
/// the line the screen has.
const RUNNING_DRIFT: f64 = 0.05;

impl PositionAnchor {
    /// Whether `other` describes the same running (or standing) clock: the same rate and, at
    /// `other.mono_at`, the position this anchor predicts (within a millisecond).
    fn is_same_line(&self, other: &Self) -> bool {
        self.rate == other.rate
            && (self.pos + self.rate * (other.mono_at - self.mono_at) - other.pos).abs()
                < if self.rate > 0.0 { RUNNING_DRIFT } else { 1e-3 }
    }

    /// `next`, or this anchor while the clock still runs along its line: the reports of an engine
    /// waver by a few milliseconds, and a screen must not hear about each of them.
    pub(crate) fn or_same_line(self, next: Self) -> Self {
        if self.is_same_line(&next) { self } else { next }
    }
}

/// How loud this device plays, for a slider. A part of its own: a dragged slider must not ring what
/// plays now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumePart {
    /// 0..1, what the listener chose; stays while muted.
    pub volume: f64,
    /// Muted.
    pub muted: bool,
}

/// What plays now.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPart {
    /// The queue entry that plays; `None` when nothing is queued.
    pub entry: Option<u64>,
    /// The track's id.
    pub track_id: Option<String>,
    /// The track's album id.
    pub album_id: Option<String>,
    /// The track's artist id.
    pub artist_id: Option<String>,
    /// Title; empty without a song.
    pub title: String,
    /// The artist line.
    pub artist: Option<String>,
    /// The album's title.
    pub album: Option<String>,
    /// The cover at every tier.
    pub cover: Option<ImageUrls>,
    /// The key of the cover tint (feed it with [`PlayerVm::cover_seen`]).
    pub tint_key: Option<String>,
    /// The tint, once the cover was seen.
    pub tint: Option<CoverTint>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// The position anchor.
    pub anchor: PositionAnchor,
    /// The machine's state.
    pub state: PlayState,
    /// The play button shows "pause" (playing, buffering, or loading with play meant).
    pub playing: bool,
    /// A loading indicator is due (waiting longer than 0.4 s).
    pub loading_visible: bool,
    /// The track has a heart.
    pub favourite: bool,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffled.
    pub shuffle: bool,
    /// The carousel direction of the last song change (see [`carousel_step`]); stays until the next
    /// change. `None` for a first song, a new queue, or where the places do not say.
    pub step: Option<i32>,
    /// Where the sound comes out.
    pub output: OutputTarget,
    /// Every artist of the song; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
    /// Why nothing plays, in words, while `state` is `Failed`; `None` otherwise.
    pub error: Option<String>,
    /// A heart the server refused, in words, until [`PlayerIntent::DismissNotice`], the next heart
    /// or the next song. A mix that did not come says so here too.
    pub notice: Option<String>,
    /// Where the download of the running song stands ("Laden" in the player's menu); `None` while
    /// nothing plays.
    pub download: Option<DownloadState>,
    /// How the running song sounds: "FLAC 24/96", "MP3 320", converted "OPUS 128". `None` until its
    /// way is known, and where the server names no format.
    pub quality: Option<String>,
    /// What the queue was started from; `None` for single songs, for a song the player added by
    /// itself and while nothing plays.
    pub context: Option<PlayContext>,
}

/// **What the queue was started from** ("Du hörst: ...").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayContext {
    /// "Playlist", "Album", "Künstler", "Hörbuch", "Genre-Mix"; `None` where the title says it
    /// ("Mix zu ...").
    pub caption: Option<String>,
    /// The name.
    pub title: String,
    /// What a tap opens; `None` for a mix that has no page.
    pub reference: Option<CollectionRef>,
}

/// Where a queue row stands relative to the running song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowPlace {
    /// Played already.
    Played,
    /// The running song.
    Current,
    /// Still to come.
    Upcoming,
}

/// One row of the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueRow {
    /// The entry id (what `PlayFromQueue` takes).
    pub entry: u64,
    /// The track's id.
    pub track_id: String,
    /// Title.
    pub title: String,
    /// The artist line.
    pub artist: Option<String>,
    /// The album's title.
    pub album: Option<String>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// The cover at every tier.
    pub cover: Option<ImageUrls>,
    /// Played, running or still to come.
    pub place: RowPlace,
    /// Every artist of the song; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
    /// Nobody chose the song: the player added it because the queue ran out.
    pub by_itself: bool,
}

impl QueueRow {
    /// Everything but the place, which follows from [`QueuePart::current`].
    fn is_same_song(&self, other: &Self) -> bool {
        self.entry == other.entry
            && self.track_id == other.track_id
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.duration == other.duration
            && self.cover == other.cover
            && self.artists == other.artists
            && self.by_itself == other.by_itself
    }
}

/// Compares two lists of shared rows; a row that was taken over is not looked into.
fn same_rows(
    a: &[Arc<QueueRow>],
    b: &[Arc<QueueRow>],
    same: impl Fn(&QueueRow, &QueueRow) -> bool,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| Arc::ptr_eq(a, b) || same(a, b))
}

/// The queue in play order.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuePart {
    /// Moves when a row comes, goes, moves or changes. A song change only moves `current`: the rows
    /// are the same, and [`QueueRow::place`] follows from it.
    pub version: u64,
    /// The rows.
    pub rows: Vec<Arc<QueueRow>>,
    /// The index of the running row.
    pub current: Option<usize>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffled.
    pub shuffle: bool,
    /// The title of the first song taken out since the offer began (empty when unknown), while
    /// [`PlayerIntent::RestoreRemoved`] can still put it back; `None` otherwise.
    /// Every [`PlayerIntent::RemoveFromQueue`] and [`PlayerIntent::ClearUpcoming`] adds to a
    /// standing offer. It ends with a restore, a dismiss, a song mix or a new queue.
    pub undo_title: Option<String>,
    /// How many songs [`PlayerIntent::RestoreRemoved`] puts back: all taken out since the offer
    /// began, 0 when there is nothing to undo.
    pub undo_count: usize,
}

impl QueuePart {
    fn is_same(&self, other: &Self) -> bool {
        self.version == other.version
            && self.current == other.current
            && self.repeat == other.repeat
            && self.shuffle == other.shuffle
            && self.undo_title == other.undo_title
            && self.undo_count == other.undo_count
            && same_rows(&self.rows, &other.rows, QueueRow::eq)
    }
}

/// The sleep timer as a screen shows it. Moves when the choice, the end time or the fade
/// changes, not with every look of the clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SleepPart {
    /// What is picked (`Off` without a timer).
    pub choice: SleepChoice,
    /// The moment the timer ends on the monotonic clock of [`PositionAnchor::mono_at`], for a
    /// countdown label; `None` without a timer, while "end of song" is not running (paused,
    /// no song, no length), or when nothing plays.
    pub ends_at: Option<f64>,
    /// The sound is fading out.
    pub fading: bool,
}

impl SleepPart {
    fn off() -> Self {
        Self {
            choice: SleepChoice::Off,
            ends_at: None,
            fading: false,
        }
    }
}

/// What the screens can ask of [`PlayerVm`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerIntent {
    /// Play, as the button does not (media keys, remote commands).
    Play,
    /// Pause.
    Pause,
    /// The play/pause button.
    Toggle,
    /// Pause, close the run for the server.
    Stop,
    /// The next song.
    Next,
    /// Restart the song after 3 s, else the previous one.
    Previous,
    /// Jump to this second.
    Seek(f64),
    /// Shuffle on or off.
    SetShuffle(bool),
    /// Set the repeat mode.
    SetRepeat(Repeat),
    /// Off, then all, then one, then off.
    CycleRepeat,
    /// The heart of the running song.
    ToggleFavourite,
    /// **"Laden"**: the running song onto the device.
    Download,
    /// **"Download entfernen"** for the running song.
    RemoveDownload,
    /// **"Mix zu diesem Song"** for the running song: it goes on playing, and songs like it take the
    /// place of what came after it. A paused song goes on.
    SongMix,
    /// A tap on a queue row (the entry id).
    PlayFromQueue(u64),
    /// Take a row out of the queue.
    RemoveFromQueue(u64),
    /// Empty what comes after the running song.
    ClearUpcoming,
    /// **Move an upcoming row** (the entry the row at `from` shows) so that it stands on row `to`
    /// afterwards. Both are indices into [`QueuePart::rows`], `to` counted in the NEW order (a list
    /// that names the place before taking out, as SwiftUI `onMove` does, passes `before - 1`
    /// when `before > from`). Only rows after the running one move; `to` is held after the
    /// running row; the running song, its place and the shuffle order stay consistent.
    MoveInQueue {
        /// The row's index now.
        from: usize,
        /// The row's index afterwards.
        to: usize,
    },
    /// Put every song taken out since the offer began back where it stood.
    RestoreRemoved,
    /// The undo offer is over (the toast went away).
    DismissUndo,
    /// The notice ([`NowPart::notice`]) was read.
    DismissNotice,
    /// A tap on lyrics line `index`: seek to its start (synced lyrics only).
    SeekToLyric(usize),
    /// "Erneut versuchen" after the lyrics failed to load; also sent when the lyrics are opened and
    /// there were none: the song is asked again (nothing happens while a text is there).
    RetryLyrics,
    /// Volume 0..1.
    SetVolume(f64),
    /// Mute.
    SetMuted(bool),
    /// Top the queue up with similar songs.
    SetRadio(bool),
    /// **The sleep timer**: off, 5 / 15 / 30 / 45 / 60 minutes, or the end of the song that plays.
    /// The sound fades out over the last 10 s, then the player pauses.
    SetSleepTimer(SleepChoice),
    /// What the system says about the line.
    NetworkChanged(Connection),
    /// A call or alarm began.
    InterruptionBegan,
    /// It ended.
    InterruptionEnded {
        /// The system says to go on.
        should_resume: bool,
    },
    /// Headphones pulled.
    OutputLost,
    /// Put the saved queue back, paused (once at launch).
    Restore,
    /// The active account changed: stop, forget, restore the new account's queue.
    AccountChanged,
}

// ---------------------------------------------------------------- inside

/// Network work whose order matters: reports, then listens.
enum Job {
    Report(Arc<dyn MusicSource>, PlayReport),
    Heard {
        source: Arc<dyn MusicSource>,
        item: QueueItem,
        track: Track,
        started: f64,
        /// Where the listen is kept if it cannot be sent: with its own account, also after a switch.
        store: Option<Arc<AccountStore>>,
    },
    Flush(Arc<dyn MusicSource>, Arc<AccountStore>),
}

/// What waits at the one door of the player.
enum Step {
    /// Something for the machine.
    Input(Input),
    /// The account changed; `retire`: this player takes no new one.
    Switch { retire: bool },
}

/// Takes the songs that are added (`true`: play next) when they belong to another device's queue.
type EnqueueElsewhere = Arc<dyn Fn(&[Track], bool) -> bool + Send + Sync>;

/// Takes a play request when another device is chosen.
type PlayElsewhere = Arc<dyn Fn(&PlayRequest) -> bool + Send + Sync>;

/// The song another device plays and where it stands; `track` is `None` until it is loaded.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mirror {
    pub(crate) track: Option<Track>,
    pub(crate) anchor: PositionAnchor,
}

struct Live {
    player: Player<SplitMix64>,
    engine: Arc<dyn AudioEngine>,
    output: OutputTarget,
    source: Option<Arc<dyn MusicSource>>,
    store: Option<Arc<AccountStore>>,
    tracks: HashMap<String, Track>,
    /// Moves when `tracks` changes (the queue rows are rebuilt).
    tracks_rev: u64,
    /// Counts the hearts of those tracks: no queue row shows one, the stored details keep them.
    hearts_rev: u64,
    saved_tracks: Option<SavedTracks>,
    /// What the queue was started from; counts only while the machine names the same origin.
    context: Option<CollectionRef>,
    inbox: VecDeque<Step>,
    pumping: bool,
    /// The deadline the timer task sleeps to, and which task counts.
    armed: Option<f64>,
    timer_gen: u64,
    outbox: VecDeque<Job>,
    outbox_running: bool,
    /// The queue was replaced: no step from the old places.
    queue_replaced: bool,
    /// What the system said about the line (the stream quality follows it).
    connection: Connection,
    /// The qualities of the settings (Wi-Fi, mobile), to notice a change.
    quality: (u32, u32),
    /// Asked before this player starts something (Connect sends it to the chosen device).
    play_elsewhere: Option<PlayElsewhere>,
    /// The song another device plays: the lyrics are its lyrics.
    mirror: Option<Mirror>,
    /// Where a tapped line of those lyrics goes to.
    mirror_seek: Option<Arc<dyn Fn(f64) + Send + Sync>>,
    /// Called when music starts or stops here, by whatever way (Connect lets one device play per profile).
    on_plays: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    /// What `on_plays` was told last.
    plays_told: bool,
    elsewhere: Option<EnqueueElsewhere>,
    last_entry: Option<EntryId>,
    last_index: Option<usize>,
    step: Option<i32>,
    notice: Option<String>,
    queue_sig: Option<QueueSig>,
    now_part: Arc<NowPart>,
    queue_part: Arc<QueuePart>,
    /// The lyrics of the running song and what they show now.
    lyrics: LyricsLive,
    lyrics_part: Arc<LyricsPart>,
    /// The setting `playback.lyrics`, kept here so a refresh never reads the settings.
    lyrics_enabled: bool,
    /// The setting `playback.lyrics_online` (LrcLib as the last source).
    lyrics_online: bool,
    /// A track whose lyrics are to be fetched (started after the lock is released).
    lyrics_job: Option<String>,
    /// The next song, whose lyrics are to be fetched ahead of time (started likewise).
    lyrics_prefetch: Option<String>,
    /// Closed from the `load` of a song until the engine reports the first sound (or a held song):
    /// lyrics lookups wait behind it, so nothing but the stream asks the server before the sound.
    lyrics_gate: bool,
    /// What the standing undo offer brings back; empty without one.
    undo: Undo,
    /// The sleep timer's state, the task that wakes it (the newest counts), and its part.
    sleep: SleepState,
    sleep_gen: u64,
    /// The moment the waiting task wakes (monotonic).
    sleep_due: Option<f64>,
    sleep_part: Arc<SleepPart>,
    volume_part: VolumePart,
    /// The fade factor on the engine's volume (1.0 = untouched) and the volume the machine last
    /// asked for, before the fade.
    fade: f32,
    base_gain: f32,
    /// The settings `playback.crossfade_s` (seconds) and the equalizer curve, kept here so a preload never
    /// reads the settings.
    crossfade_s: u32,
    eq: EqGains,
}

impl Live {
    /// Where the song of the lyrics stands, and how fast it runs: here, or on the device that is mirrored.
    fn lyrics_clock(&self, mono: f64) -> (f64, f64) {
        match &self.mirror {
            Some(m) => (
                (m.anchor.pos + m.anchor.rate * (mono - m.anchor.mono_at)).max(0.0),
                m.anchor.rate,
            ),
            None => (
                self.player.display_position(mono),
                self.player.position_rate(),
            ),
        }
    }

    /// The metadata of `id`; a song that already left the map (the queue was replaced while its
    /// stop report was on the way) is a bare track, which is all a server needs to count it.
    fn track_or_bare(&self, id: &str) -> Track {
        let mirrored = self.mirror.as_ref().and_then(|m| m.track.as_ref());
        self.tracks
            .get(id)
            .or(mirrored.filter(|t| t.id == id))
            .cloned()
            .unwrap_or_else(|| Track::new(id.to_owned(), String::new()))
    }

    /// Adds to what the undo brings back.
    fn remember_taken(&mut self, taken: TakenOut) {
        for entry in taken.entries() {
            if let Some(track) = self.tracks.get(&entry.item.id) {
                self.undo.tracks.push(track.clone());
            }
        }
        self.undo.taken.push(taken);
    }
}

/// What the user took out of the queue while the undo offer stands, with the details of the songs.
#[derive(Default)]
struct Undo {
    /// In the order it was taken out.
    taken: Vec<TakenOut>,
    tracks: Vec<Track>,
    /// What the queue drew from before it was emptied ("Alles zufällig" goes on after an undo).
    origin: Option<String>,
}

impl Undo {
    fn first(&self) -> Option<&QueueEntry> {
        self.taken.first()?.entries().first()
    }

    fn count(&self) -> usize {
        self.taken.iter().map(|t| t.entries().len()).sum()
    }
}

/// What the stored track details of the queue were written from.
#[derive(PartialEq)]
struct SavedTracks {
    account: String,
    tracks_rev: u64,
    hearts_rev: u64,
    ids: Vec<u64>,
}

#[derive(PartialEq)]
struct QueueSig {
    ids: Vec<u64>,
    position: Option<usize>,
    repeat: Repeat,
    shuffle: bool,
    tracks_rev: u64,
    /// The first song an undo brings back, and how many.
    undo: Option<(u64, usize)>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    clock: Arc<dyn Clock>,
    now: Now,
    sleeper: Arc<dyn Sleeper>,
    bell: Arc<Bell>,
    counter: AtomicU64,
    /// Words the failures and notices of [`NowPart`].
    translator: Mutex<Translator>,
    live: Mutex<Live>,
}

/// The player view model: `send(intent)`, `engine_event(event)`, the `now()` and `queue()`
/// snapshots, `version()`, `changed(seen)`.
pub struct PlayerVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for PlayerVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

fn random_seed() -> u64 {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

fn idle_now(output: OutputTarget) -> NowPart {
    NowPart {
        entry: None,
        track_id: None,
        album_id: None,
        artist_id: None,
        title: String::new(),
        artist: None,
        album: None,
        cover: None,
        tint_key: None,
        tint: None,
        duration: None,
        anchor: PositionAnchor {
            pos: 0.0,
            rate: 0.0,
            mono_at: 0.0,
        },
        state: PlayState::Idle,
        playing: false,
        loading_visible: false,
        favourite: false,
        repeat: Repeat::Off,
        shuffle: false,
        step: None,
        output,
        artists: Vec::new(),
        error: None,
        notice: None,
        download: None,
        quality: None,
        context: None,
    }
}

/// What the queue was started from, in words.
fn context_of(tr: &Translator, collection: &CollectionRef) -> Option<PlayContext> {
    let id = collection.id.as_str();
    if CONTEXTS_WITHOUT_PAGE.contains(&id) || collection.title.is_empty() {
        return None;
    }
    let passing = is_passing_mix(id);
    let caption = match collection.kind {
        CollectionKind::Playlist if passing => None,
        CollectionKind::Playlist if id.starts_with(GENRE_MIX_PREFIX) => Some("Genre-Mix"),
        CollectionKind::Playlist => Some("Playlist"),
        CollectionKind::Album => Some("Album"),
        CollectionKind::Artist => Some("Künstler"),
        CollectionKind::Audiobook => Some("Hörbuch"),
    };
    let named = titled(tr, collection);
    Some(PlayContext {
        caption: caption.map(|c| tr.t(c)),
        title: named.title.clone(),
        reference: (!passing).then_some(named),
    })
}

/// The format line of the running song: what the server converts to, else the file's own format.
fn quality_of(path: &PlayPath, track: Option<&Track>, tr: &Translator) -> Option<String> {
    let english = tr.locale().language() == "en";
    let decimal = if english { '.' } else { ',' };
    play_rule::label(path, decimal).or_else(|| {
        let format = track?.format.as_ref().map(rule_format)?;
        (path.kind == RuleKind::Direct)
            .then(|| play_rule::format_label(Some(&format), decimal))
            .flatten()
    })
}

/// The sentence for a player that gave up.
fn failure_text(tr: &Translator, reason: FailReason) -> String {
    tr.t(match reason {
        FailReason::Offline => "Ohne Netz gibt es hier nur geladene Musik.",
        FailReason::Engine(FailKind::Network | FailKind::Unreachable) => {
            "Die Verbindung zum Server ist abgebrochen."
        }
        FailReason::Unplayable
        | FailReason::Engine(FailKind::Decode | FailKind::NotFound | FailKind::Other) => {
            "Der Titel lässt sich gerade nicht abspielen."
        }
    })
}

impl<T: HttpTransport + 'static> PlayerVm<T> {
    /// A player over the core's active account. `clock` is the monotonic clock of the timers and the
    /// position anchor, `now` the wall clock of the reports, `engine` the local audio engine,
    /// `sleeper` the host's timer. Send [`PlayerIntent::Restore`] once to put the saved queue back.
    pub fn new(
        core: MusicCore<T>,
        engine: Arc<dyn AudioEngine>,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
        now: Now,
    ) -> Self {
        Self::with_seed(core, engine, sleeper, clock, now, random_seed())
    }

    /// As [`PlayerVm::new`] with the seed of the shuffle (for tests).
    pub fn with_seed(
        core: MusicCore<T>,
        engine: Arc<dyn AudioEngine>,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
        now: Now,
        seed: u64,
    ) -> Self {
        // The machine starts with the stored settings (the radio is on unless switched off), so
        // nothing has to be fed before the first play.
        let machine_settings = {
            let part = core.settings().part();
            Settings {
                level_loudness: part.loudness_levelling,
                radio: part.autoplay_similar,
                ..Settings::default()
            }
        };
        let live = Live {
            player: Player::new(machine_settings, SplitMix64::new(seed)),
            engine,
            output: OutputTarget::ThisDevice,
            source: core.active_source(),
            store: core.active_store(),
            tracks: HashMap::new(),
            context: None,
            tracks_rev: 0,
            hearts_rev: 0,
            saved_tracks: None,
            inbox: VecDeque::new(),
            pumping: false,
            armed: None,
            timer_gen: 0,
            outbox: VecDeque::new(),
            outbox_running: false,
            queue_replaced: true,
            connection: Connection::Wifi,
            quality: (0, 0),
            play_elsewhere: None,
            mirror: None,
            mirror_seek: None,
            on_plays: None,
            plays_told: false,
            elsewhere: None,
            last_entry: None,
            last_index: None,
            step: None,
            notice: None,
            queue_sig: None,
            now_part: Arc::new(idle_now(OutputTarget::ThisDevice)),
            queue_part: Arc::new(QueuePart {
                version: 0,
                rows: Vec::new(),
                current: None,
                repeat: Repeat::Off,
                shuffle: false,
                undo_title: None,
                undo_count: 0,
            }),
            lyrics: LyricsLive::new(),
            lyrics_part: Arc::new(LyricsPart::idle()),
            lyrics_enabled: false,
            lyrics_online: true,
            lyrics_job: None,
            lyrics_prefetch: None,
            lyrics_gate: true,
            undo: Undo::default(),
            sleep: SleepState::Off,
            sleep_gen: 0,
            sleep_due: None,
            sleep_part: Arc::new(SleepPart::off()),
            volume_part: VolumePart {
                volume: 1.0,
                muted: false,
            },
            fade: 1.0,
            base_gain: 1.0,
            crossfade_s: 0,
            eq: [0.0; swiftly_queue::equalizer::EQ_BANDS],
        };
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                clock,
                now,
                sleeper,
                bell: Bell::new(),
                counter: AtomicU64::new(0),
                translator: Mutex::new(Translator::new(swiftly_l10n::current_locale())),
                live: Mutex::new(live),
            }),
        };
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |id, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.heart_elsewhere(id, on);
                true
            })
        });
        // "Laden" in the player's menu follows the download of the running song.
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                let vm = Self { shell };
                let now = vm.now();
                let state = now
                    .track_id
                    .as_deref()
                    .map(|id| vm.shell.core.downloads().song(id));
                if state != now.download {
                    vm.refresh_and_ring();
                }
                true
            })
        });
        // The settings the machine reads: now, and whenever they change.
        let settings = vm.shell.core.settings();
        vm.apply_sound(&settings.part());
        {
            let part = settings.part();
            let mut live = vm.live();
            live.lyrics_enabled = part.lyrics;
            live.lyrics_online = part.lyrics_online;
            live.quality = (part.quality_wifi_kbps, part.quality_cellular_kbps);
        }
        let weak = Arc::downgrade(&vm.shell);
        settings.listen(move |part| {
            weak.upgrade().is_some_and(|shell| {
                let vm = Self { shell };
                vm.apply_machine_settings(part);
                vm.apply_sound(part);
                let quality = (part.quality_wifi_kbps, part.quality_cellular_kbps);
                if std::mem::replace(&mut vm.live().quality, quality) != quality {
                    vm.feed_intent(Intent::QualityChanged);
                }
                let changed = {
                    let mut live = vm.live();
                    let online_changed = live.lyrics_online != part.lyrics_online;
                    live.lyrics_online = part.lyrics_online;
                    if online_changed {
                        // What was settled without (or with) LrcLib is asked again.
                        live.lyrics.online_changed();
                    }
                    let changed = live.lyrics_enabled != part.lyrics || online_changed;
                    live.lyrics_enabled = part.lyrics;
                    changed
                };
                if changed {
                    vm.refresh_and_ring();
                }
                true
            })
        });
        vm
    }

    /// Crossfade and equalizer are settings of the engine: kept, and told to it now when they changed.
    /// The crossfade is also re-sent for the change that is prepared (the song after the running one).
    fn apply_sound(&self, part: &crate::MusicSettingsPart) {
        let gains = part.eq_gains();
        let (engine, eq_changed, fade_changed) = {
            let mut live = self.live();
            let eq_changed = live.eq != gains;
            let fade_changed = live.crossfade_s != part.crossfade_s;
            live.eq = gains;
            live.crossfade_s = part.crossfade_s;
            (Arc::clone(&live.engine), eq_changed, fade_changed)
        };
        if eq_changed {
            engine.set_equalizer(gains);
        }
        if fade_changed {
            engine.set_crossfade(self.crossfade_for_next());
        }
    }

    /// The fade in seconds for the change from the running song to the one after it: the setting,
    /// unless the next song follows on the same album (live and concept albums stay seamless) or is
    /// the same song again.
    fn crossfade_for_next(&self) -> f32 {
        let live = self.live();
        if matches!(live.sleep, SleepState::SongEnd { .. }) {
            // The song that is to be the last one plays to its end alone.
            return 0.0;
        }
        let queue = live.player.queue();
        let (Some(now), Some(next)) = (queue.current(), queue.next_entry()) else {
            return live.crossfade_s as f32;
        };
        crossfade::seconds_between(
            live.crossfade_s,
            &album_slot(live.tracks.get(&now.item.id), &now.item),
            &album_slot(live.tracks.get(&next.item.id), &next.item),
            now.item.same_track(&next.item),
        ) as f32
    }

    /// Loudness levelling and the radio (`playback.autoplay_similar`) are settings of the machine,
    /// read from the typed store so they survive a restart.
    fn apply_machine_settings(&self, part: &crate::MusicSettingsPart) {
        if !part.scrobble {
            self.forget_listens();
        }
        let current = self.live().player.settings();
        let wanted = Settings {
            level_loudness: part.loudness_levelling,
            radio: part.autoplay_similar,
            ..current
        };
        if current != wanted {
            self.feed_intent(Intent::SetSettings(wanted));
        }
    }

    /// Another screen (an album page) changed the heart of a track the player holds.
    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            let changed = live
                .tracks
                .get_mut(id)
                .filter(|t| t.favourite != on)
                .map(|t| t.favourite = on)
                .is_some();
            if changed {
                live.hearts_rev += 1;
            }
            changed
        };
        if changed {
            self.refresh_and_ring();
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    // ---- reading

    /// What plays now.
    pub fn now(&self) -> Arc<NowPart> {
        Arc::clone(&self.live().now_part)
    }

    /// The queue.
    pub fn queue(&self) -> Arc<QueuePart> {
        Arc::clone(&self.live().queue_part)
    }

    /// The lyrics of the running song.
    pub fn lyrics(&self) -> Arc<LyricsPart> {
        Arc::clone(&self.live().lyrics_part)
    }

    /// **The lyrics line sung at `position_ms`** (a binary search over the start times; the same
    /// short lead as `LyricsPart::current`). For a scrub that previews the line under the thumb.
    /// `None` before the first line and unless the lyrics are synced.
    pub fn lyrics_line_at(&self, position_ms: u64) -> Option<usize> {
        self.live().lyrics_part.line_at(position_ms)
    }

    /// The sleep timer.
    pub fn sleep(&self) -> Arc<SleepPart> {
        Arc::clone(&self.live().sleep_part)
    }

    /// How loud this device plays.
    pub fn volume(&self) -> VolumePart {
        self.live().volume_part
    }

    /// The language of [`NowPart::error`] and [`NowPart::notice`]; the process-wide one until set.
    pub fn set_locale(&self, locale: swiftly_l10n::Locale) {
        *self
            .shell
            .translator
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Translator::new(locale);
        self.refresh_and_ring();
    }

    fn translator(&self) -> Translator {
        self.shell
            .translator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The sleep timer menu in the user's language, the running choice marked.
    pub fn sleep_menu(&self, locale: swiftly_l10n::Locale) -> SleepMenu {
        sleep_menu(&Translator::new(locale), self.live().sleep_part.choice)
    }

    /// The monotonic time (seconds) that [`PositionAnchor::mono_at`] is measured on.
    pub fn mono_now(&self) -> f64 {
        self.shell.clock.now().as_secs_f64()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the view model is newer than `seen`; the answer names the parts
    /// ([`player_part`]) that changed.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.bell.changed(seen)
    }

    /// Where the sound comes out.
    pub fn output(&self) -> OutputTarget {
        self.live().output.clone()
    }

    /// The id of the track that plays (what the album page marks with `SetPlaying`).
    pub fn playing_track_id(&self) -> Option<String> {
        self.live().now_part.track_id.clone()
    }

    // ---- for Connect (this crate)

    /// Runs `f` before this player starts something of its own (a play request from a screen).
    pub(crate) fn on_play(&self, f: PlayElsewhere) {
        self.live().play_elsewhere = Some(f);
    }

    pub(crate) fn on_mirror_seek(&self, f: Arc<dyn Fn(f64) + Send + Sync>) {
        self.live().mirror_seek = Some(f);
    }

    /// The song another device plays, or `None` while this one plays itself.
    pub(crate) fn set_mirror(&self, mirror: Option<Mirror>) {
        {
            let mut live = self.live();
            if live.mirror == mirror {
                return;
            }
            live.mirror = mirror;
        }
        self.refresh_and_ring();
        self.kick_lyrics();
    }

    /// Asks `f` first when songs are added; it says whether it took them (they went to another device).
    pub(crate) fn on_enqueue(&self, f: EnqueueElsewhere) {
        self.live().elsewhere = Some(f);
    }

    /// Runs `f` whenever music starts (`true`) or stops here. A pause between two songs is no stop.
    pub(crate) fn on_plays(&self, f: Arc<dyn Fn(bool) + Send + Sync>) {
        self.live().on_plays = Some(f);
    }

    fn tell_plays(&self) {
        let (hook, on) = {
            let mut live = self.live();
            let on = live.now_part.playing;
            if live.plays_told == on {
                return;
            }
            live.plays_told = on;
            (live.on_plays.clone(), on)
        };
        if let Some(hook) = hook {
            hook(on);
        }
    }

    fn goes_elsewhere(&self, request: &PlayRequest) -> bool {
        let hook = self.live().play_elsewhere.clone();
        hook.is_some_and(|hook| hook(request))
    }

    /// An intent of the pure machine (Connect's take-over and orders from other devices).
    pub(crate) fn machine_intent(&self, intent: Intent) {
        self.feed_intent(intent);
    }

    /// Keeps the metadata of tracks Connect resolved; `replace` for a new queue, else added.
    pub(crate) fn remember_tracks(&self, tracks: &[Track], replace: bool) {
        let mut live = self.live();
        if replace {
            live.tracks.clear();
        }
        for t in tracks {
            live.tracks.insert(t.id.clone(), t.clone());
        }
        live.tracks_rev += 1;
    }

    /// Says where the sound comes out without touching the engine (the local engine stands while
    /// another device plays).
    pub(crate) fn set_target(&self, target: OutputTarget) {
        let changed = {
            let mut live = self.live();
            let changed = live.output != target;
            live.output = target;
            changed
        };
        if changed {
            self.refresh_and_ring();
        }
    }

    /// The player here as Connect needs it.
    pub(crate) fn local_view(&self) -> swiftly_music::connect::LocalView {
        let now = self.now();
        let queue = self.queue();
        let position =
            (now.anchor.pos + now.anchor.rate * (self.mono_now() - now.anchor.mono_at)).max(0.0);
        swiftly_music::connect::LocalView {
            plays: now.playing,
            queue: queue
                .rows
                .iter()
                .map(|r| swiftly_music::connect::Song {
                    id: r.track_id.clone(),
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    album: r.album.clone(),
                    duration: r.duration,
                    // The player's own songs are known tracks; Connect takes the cover from there.
                    image: None,
                })
                .collect(),
            at: queue.current,
            position,
            muted: self.volume().muted,
        }
    }

    // ---- for Sonos (this crate)

    /// The engine that plays here now.
    pub(crate) fn engine(&self) -> Arc<dyn AudioEngine> {
        Arc::clone(&self.live().engine)
    }

    /// The queue of the machine for the Sonos queue: the entries with their track metadata (a
    /// track whose metadata is not known is `None`), where it stands, the repeat mode and the
    /// entry that comes next.
    pub(crate) fn sonos_view(&self) -> SonosView {
        let live = self.live();
        let queue = live.player.queue();
        SonosView {
            entries: queue
                .entries()
                .iter()
                .map(|e| (e.id, e.item.clone(), live.tracks.get(&e.item.id).cloned()))
                .collect(),
            at: queue.position(),
            repeat: queue.repeat(),
            next: swiftly_music::sonos::rules::next_for_sonos(queue).map(|e| e.id),
            source: live.source.clone(),
        }
    }

    // ---- inputs

    /// What the engine did.
    pub fn engine_event(&self, event: AudioEvent) {
        if matches!(
            event,
            AudioEvent::Playing
                | AudioEvent::Paused
                | AudioEvent::Buffering
                | AudioEvent::Position(_)
                | AudioEvent::ItemEnded
                | AudioEvent::AdvancedToPreloaded
                | AudioEvent::Failed(_)
        ) {
            self.live().lyrics_gate = true;
        }
        // A song that waits paused (after a restart, or "next" in a pause) makes no sound: its
        // lyrics are due once the engine has it.
        if matches!(event, AudioEvent::Loaded { .. }) {
            let mut live = self.live();
            if live.player.state() == (PlayState::Loading { autoplay: false }) {
                live.lyrics_gate = true;
            }
        }
        if event == AudioEvent::Failed(FailKind::Unreachable) {
            let failed = self.live().player.current_entry();
            if let Some(entry) = failed {
                let on_device = self.queued_on_device();
                self.feed_intent(Intent::ServerUnreachable { entry, on_device });
            }
            return;
        }
        // The server's word about a format can be wrong, or there was none: it converts the song then.
        if event == AudioEvent::Failed(FailKind::Decode)
            && let Some((entry, path)) = self.converted()
        {
            self.feed_intent(Intent::PlayConverted {
                entry,
                path: Box::new(path),
            });
            return;
        }
        self.feed(Input::Engine(event));
        if matches!(
            event,
            AudioEvent::ItemEnded | AudioEvent::AdvancedToPreloaded
        ) {
            self.sleep_look(SleepEvent::SongOver);
        }
    }

    /// The running song as the server converts it; `None` without a line or when it cannot.
    fn converted(&self) -> Option<(EntryId, PlayPath)> {
        let (source, entry, track) = {
            let live = self.live();
            if live.connection == Connection::None {
                return None;
            }
            let entry = live.player.current_entry()?;
            let id = &live
                .player
                .queue()
                .current()
                .filter(|e| e.id == entry)?
                .item
                .id;
            (live.source.clone()?, entry, live.tracks.get(id).cloned()?)
        };
        let session = self.new_session();
        let route = source.converted_play_route(&track, &session, self.max_kbps())?;
        Some((
            entry,
            path_of(route, Some(source.kind()), track.duration_secs),
        ))
    }

    /// The name of one play of a song, for the server.
    fn new_session(&self) -> String {
        format!(
            "{:x}-{}",
            (self.shell.now)(),
            self.shell.counter.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// The ids of the queue whose files lie on the device.
    fn queued_on_device(&self) -> Vec<String> {
        // The directory may have to be read from the disk: not under the lock.
        let Some(store) = self.live().store.clone() else {
            return Vec::new();
        };
        let directory = store.offline_cached();
        self.live()
            .player
            .queue()
            .entries()
            .iter()
            .filter(|e| directory.is_loaded(&e.item.id))
            .map(|e| e.item.id.clone())
            .collect()
    }

    /// An intent from a screen or the system. Never blocks.
    pub fn send(&self, intent: PlayerIntent) {
        match intent {
            PlayerIntent::Play => self.feed_intent(Intent::Play),
            PlayerIntent::Pause => self.feed_intent(Intent::Pause),
            PlayerIntent::Toggle => self.feed_intent(Intent::PlayPause),
            PlayerIntent::Stop => self.feed_intent(Intent::Stop),
            PlayerIntent::Next => self.feed_intent(Intent::Next),
            PlayerIntent::Previous => self.feed_intent(Intent::Previous),
            PlayerIntent::Seek(s) => self.feed_intent(Intent::Seek(s)),
            PlayerIntent::SetShuffle(on) => self.feed_intent(Intent::SetShuffle(on)),
            PlayerIntent::SetRepeat(r) => self.feed_intent(Intent::SetRepeat(r)),
            PlayerIntent::CycleRepeat => {
                let next = self.live().player.queue().repeat().next();
                self.feed_intent(Intent::SetRepeat(next));
            }
            PlayerIntent::ToggleFavourite => self.toggle_favourite(),
            PlayerIntent::Download => self.download_running(true),
            PlayerIntent::RemoveDownload => self.download_running(false),
            PlayerIntent::SongMix => self.song_mix(),
            PlayerIntent::PlayFromQueue(id) => self.feed_intent(Intent::JumpTo(EntryId(id))),
            PlayerIntent::RemoveFromQueue(id) => self.remove_from_queue(EntryId(id)),
            PlayerIntent::ClearUpcoming => {
                self.clear_upcoming();
            }
            PlayerIntent::MoveInQueue { from, to } => self.move_in_queue(from, to),
            PlayerIntent::RestoreRemoved => self.restore_removed(),
            PlayerIntent::DismissUndo => {
                self.live().undo = Undo::default();
                self.refresh_and_ring();
            }
            PlayerIntent::DismissNotice => {
                self.live().notice = None;
                self.refresh_and_ring();
            }
            PlayerIntent::SeekToLyric(index) => {
                let (target, elsewhere) = {
                    let live = self.live();
                    let hook = live.mirror.is_some().then(|| live.mirror_seek.clone());
                    (live.lyrics.seek_target(index), hook)
                };
                match (target, elsewhere) {
                    (Some(seconds), Some(hook)) => {
                        if let Some(hook) = hook {
                            hook(seconds);
                        }
                    }
                    (Some(seconds), None) => self.feed_intent(Intent::Seek(seconds)),
                    (None, _) => {}
                }
            }
            PlayerIntent::RetryLyrics => {
                {
                    let mut live = self.live();
                    live.lyrics_job = live.lyrics.retry();
                }
                self.refresh_and_ring();
            }
            PlayerIntent::SetVolume(v) => self.feed_intent(Intent::SetVolume(v)),
            PlayerIntent::SetMuted(m) => self.feed_intent(Intent::SetMuted(m)),
            PlayerIntent::SetRadio(on) => {
                // The explicit choice goes into the store (`playback.autoplay_similar`); the
                // settings listener hands it to the machine.
                self.shell
                    .core
                    .settings()
                    .send(crate::MusicSettingsIntent::SetAutoplaySimilar(on));
            }
            PlayerIntent::SetSleepTimer(choice) => {
                self.sleep_look(SleepEvent::Choose(choice));
                let engine = Arc::clone(&self.live().engine);
                engine.set_crossfade(self.crossfade_for_next());
            }
            PlayerIntent::NetworkChanged(c) => {
                self.live().connection = c;
                self.feed_intent(Intent::NetworkChanged(c));
            }
            PlayerIntent::InterruptionBegan => self.feed_intent(Intent::InterruptionBegan),
            PlayerIntent::InterruptionEnded { should_resume } => {
                self.feed_intent(Intent::InterruptionEnded { should_resume });
            }
            PlayerIntent::OutputLost => self.feed_intent(Intent::OutputLost),
            PlayerIntent::Restore => self.restore(),
            PlayerIntent::AccountChanged => self.account_changed(),
        }
    }

    /// **A cover was decoded** (RGBA): computes its tint once, remembers it in the core under `key`
    /// and rebuilds `now`. `key` is the `tint_key` the host loaded the image for, never read from
    /// the state of now: the song may have changed while the image was decoded. `None` when the
    /// buffer does not fit.
    pub fn cover_seen(
        &self,
        key: &str,
        rgba: &[u8],
        width: usize,
        height: usize,
    ) -> Option<CoverTint> {
        let tint = self.shell.core.cover_seen(key, rgba, width, height)?;
        self.refresh_and_ring();
        Some(tint)
    }

    /// **Swaps where the sound comes out** (Connect): the old engine is stopped, the new one takes
    /// over; the machine itself does not change. The caller decides what plays where (on a transfer it
    /// restarts the queue on the new output).
    pub fn set_output(&self, engine: Arc<dyn AudioEngine>, target: OutputTarget) {
        let old = {
            let mut live = self.live();
            live.output = target;
            std::mem::replace(&mut live.engine, engine)
        };
        old.stop();
        // The new engine plays with the same sound settings.
        let (engine, eq) = {
            let live = self.live();
            (Arc::clone(&live.engine), live.eq)
        };
        engine.set_equalizer(eq);
        engine.set_crossfade(self.crossfade_for_next());
        self.refresh_and_ring();
    }

    /// Swaps the settings the machine reads (loudness, data saver, radio); the persisted radio
    /// choice goes through [`PlayerIntent::SetRadio`].
    pub fn set_settings(&self, settings: Settings) {
        self.feed_intent(Intent::SetSettings(settings));
    }

    fn machine_now(&self) -> MachineNow {
        MachineNow::new(self.mono_now(), (self.shell.now)() as f64 / 1000.0)
    }

    fn feed_intent(&self, intent: Intent) {
        self.feed(Input::from(intent));
    }

    // ---- the one door

    fn feed(&self, input: Input) {
        {
            let mut live = self.live();
            if matches!(
                &input,
                Input::Intent(i) if matches!(**i, Intent::PlayQueue { .. } | Intent::Restore(_) | Intent::Clear)
            ) {
                live.queue_replaced = true;
            }
            live.inbox.push_back(Step::Input(input));
        }
        self.pump();
    }

    /// Works through the inbox, unless a call further up or another thread is at it: that one takes
    /// the new step along.
    fn pump(&self) {
        {
            let mut live = self.live();
            if live.pumping {
                return;
            }
            live.pumping = true;
        }
        loop {
            let (commands, engine) = {
                let mut live = self.live();
                let Some(step) = live.inbox.pop_front() else {
                    let rung = self.refresh(&mut live);
                    live.pumping = false;
                    let sleeping = live.sleep != SleepState::Off;
                    drop(live);
                    self.ring(&rung);
                    self.kick_lyrics();
                    if sleeping {
                        self.sleep_look(SleepEvent::Look);
                    }
                    return;
                };
                let input = match step {
                    Step::Input(input) => input,
                    Step::Switch { retire } => {
                        drop(live);
                        self.switch_account(retire);
                        continue;
                    }
                };
                let now = self.machine_now();
                let commands = live.player.handle(input, now);
                (commands, Arc::clone(&live.engine))
            };
            self.run(commands, &engine);
        }
    }

    fn refresh_and_ring(&self) {
        let rung = {
            let mut live = self.live();
            self.refresh(&mut live)
        };
        self.ring(&rung);
        self.kick_lyrics();
    }

    fn ring(&self, rung: &[usize]) {
        if !rung.is_empty() {
            self.shell.bell.bump(rung);
            let by = Arc::as_ptr(&self.shell).addr();
            let song = || self.playing_track_id();
            self.shell.core.publish_playing(by, song);
            self.tell_plays();
        }
    }

    // ---- queue edits

    fn remove_from_queue(&self, id: EntryId) {
        {
            let mut live = self.live();
            if let Some(removed) = live.player.queue().removal_of(id) {
                live.remember_taken(TakenOut::One(removed));
            }
        }
        self.feed_intent(Intent::Remove(id));
    }

    /// Empties what comes, and remembers it for the undo.
    fn clear_upcoming(&self) {
        {
            let mut live = self.live();
            if let Some(cleared) = live.player.queue().clearing() {
                if let Some(origin) = live.player.origin().map(str::to_owned) {
                    live.undo.origin = Some(origin);
                }
                live.remember_taken(TakenOut::Upcoming(cleared));
            }
        }
        self.feed_intent(Intent::ClearUpcoming);
    }

    fn move_in_queue(&self, from: usize, to: usize) {
        let intent = {
            let live = self.live();
            let queue = live.player.queue();
            let Some(position) = queue.position() else {
                return;
            };
            let Some(entry) = queue.entries().get(from).filter(|_| from > position) else {
                return;
            };
            let to = i64::try_from(to.max(position + 1) - (position + 1)).unwrap_or(i64::MAX);
            Intent::MoveEntry { id: entry.id, to }
        };
        self.feed_intent(intent);
    }

    fn restore_removed(&self) {
        let taken = {
            let mut live = self.live();
            let Undo {
                taken,
                tracks,
                origin,
            } = std::mem::take(&mut live.undo);
            if taken.is_empty() {
                return;
            }
            if !tracks.is_empty() {
                for track in tracks {
                    live.tracks.entry(track.id.clone()).or_insert(track);
                }
                live.tracks_rev += 1;
            }
            if origin.is_some() && live.player.origin().is_none() {
                live.player.set_origin(origin);
            }
            taken
        };
        self.feed_intent(Intent::PutBack(taken));
    }

    // ---- sleep timer

    /// What the engine is told while a fade runs: the machine's volume times the fade factor
    /// (the prepared next song keeps its own, it only plays after a pause or a new load).
    fn faded(&self, command: EngineCommand) -> EngineCommand {
        let mut live = self.live();
        // A timer that ran out leaves the sound silent: the next load or volume change ends that.
        if live.sleep == SleepState::Off
            && matches!(
                command,
                EngineCommand::Load { .. } | EngineCommand::SetGain(_)
            )
        {
            live.fade = 1.0;
        }
        match command {
            EngineCommand::Load { url, start_s, gain } => {
                live.base_gain = gain;
                EngineCommand::Load {
                    url,
                    start_s,
                    gain: gain * live.fade,
                }
            }
            EngineCommand::SetGain(gain) => {
                live.base_gain = gain;
                EngineCommand::SetGain(gain * live.fade)
            }
            other => other,
        }
    }

    /// The timer ran out and paused with the sound faded out: playing again brings it back.
    fn unfade(&self, engine: &Arc<dyn AudioEngine>) {
        let gain = {
            let mut live = self.live();
            if live.sleep != SleepState::Off || live.fade >= 1.0 {
                return;
            }
            live.fade = 1.0;
            live.base_gain
        };
        engine.set_gain(gain);
    }

    /// Feeds the sleep timer's machine ([`reduce`]) and carries out what it says: the fade on the
    /// engine, the pause, the next look. Called after a choice, after every input the player took,
    /// and by the timer task.
    fn sleep_look(&self, event: SleepEvent) {
        let mono = self.mono_now();
        let (step, fade_to, engine, rung, generation) = {
            let mut live = self.live();
            let song = live.player.current_entry().map(|entry| {
                let rate = live.player.position_rate();
                SongClock {
                    entry: entry.0,
                    remaining: live
                        .player
                        .duration()
                        .map(|d| (d - live.player.display_position(mono)).max(0.0)),
                    playing: rate > 0.0,
                    wanted: live.player.wants_play(),
                }
            });
            let (next, step) = reduce(&live.sleep, event, mono, song);
            live.sleep = next;
            // A timer that runs out pauses with the sound as faded as it is; `unfade` brings it back.
            let fade_to = (!step.pause && live.fade.to_bits() != step.fade.to_bits()).then(|| {
                live.fade = step.fade;
                live.base_gain * step.fade
            });
            // The part: the end moment moves with a seek or a pause only, not with every look.
            let ends_at = match next {
                SleepState::Off => None,
                SleepState::Countdown { ends_at, .. } => Some(ends_at),
                SleepState::SongEnd { .. } => song
                    .filter(|s| s.playing)
                    .and_then(|s| s.remaining)
                    .map(|r| mono + r)
                    .map(|end| match live.sleep_part.ends_at {
                        Some(old) if (old - end).abs() < 0.5 => old,
                        _ => end,
                    }),
            };
            let part = SleepPart {
                choice: next.choice(),
                ends_at,
                fading: step.fade < 1.0,
            };
            let mut rung = Vec::new();
            if *live.sleep_part != part {
                live.sleep_part = Arc::new(part);
                rung.push(SLEEP_INDEX);
            }
            // A look that finds the same due moment keeps the task that waits; any other replaces it.
            let due = step.look_in.map(|s| mono + s.max(MIN_SLEEP));
            let respawn = match (live.sleep_due, due) {
                (Some(a), Some(b)) => (a - b).abs() > 0.25,
                (a, b) => a != b,
            };
            if respawn {
                live.sleep_due = due;
                live.sleep_gen += 1;
            }
            (
                step,
                fade_to,
                Arc::clone(&live.engine),
                rung,
                respawn.then_some(live.sleep_gen),
            )
        };
        if let Some(gain) = fade_to {
            engine.set_gain(gain);
        }
        self.ring(&rung);
        if let (Some(seconds), Some(generation)) = (step.look_in, generation) {
            let me = self.clone();
            self.spawn(async move {
                me.shell.sleeper.sleep(seconds.max(MIN_SLEEP)).await;
                {
                    let mut live = me.live();
                    if live.sleep_gen != generation {
                        return;
                    }
                    live.sleep_due = None;
                }
                me.sleep_look(SleepEvent::Look);
            });
        }
        if step.pause {
            self.feed_intent(Intent::Pause);
        }
    }

    // ---- lyrics

    /// Starts the fetch the last refresh asked for (outside the lock: a host that runs a task
    /// at once must find the player free).
    fn kick_lyrics(&self) {
        let (job, prefetch, source, online) = {
            let mut live = self.live();
            // Before the first sound of a loaded song the lookups stay pending (the engine's
            // `Playing` event, or a held song, opens the gate and the next pump starts them).
            if !live.lyrics_gate && live.mirror.is_none() {
                return;
            }
            let job = live
                .lyrics_job
                .take()
                .map(|id| (live.track_or_bare(&id), id));
            let prefetch = live
                .lyrics_prefetch
                .take()
                .map(|id| (live.track_or_bare(&id), id));
            // LrcLib is a call to the internet: with no line it is not tried.
            let online = live.lyrics_online && live.connection != Connection::None;
            (job, prefetch, live.source.clone(), online)
        };
        if job.is_none() && prefetch.is_none() {
            return;
        }
        let Some(source) = source else {
            if let Some((_, id)) = job
                && self.live().lyrics.finish(&id, Err(()))
            {
                self.refresh_and_ring();
            }
            return;
        };
        if let Some((track, id)) = job {
            self.spawn_lyrics(&source, track, id, online, false);
        }
        if let Some((track, id)) = prefetch {
            self.spawn_lyrics(&source, track, id, online, true);
        }
    }

    /// One lookup on the host's runtime. `ahead`: the song is not running yet, its answer only
    /// fills the in-session list (and the entity cache) so it is there when the song starts.
    fn spawn_lyrics(
        &self,
        source: &Arc<dyn MusicSource>,
        track: Track,
        id: String,
        online: bool,
        ahead: bool,
    ) {
        let me = self.clone();
        let source = Arc::clone(source);
        let inner = self.shell.core.inner();
        let lookup = LyricsLookup::new(
            self.shell.core.entity_cache(),
            LrcLibClient::new(inner.transport.clone(), &inner.host.app_version),
            Arc::new(SleeperTimer(Arc::clone(&self.shell.sleeper))),
        );
        self.spawn(async move {
            let answer = lookup
                .find(source.as_ref(), &track, online)
                .await
                .map_err(|_| ());
            if !me.still_bound(&source) {
                return;
            }
            let changed = if ahead {
                me.live().lyrics.prefetched(&id, answer)
            } else {
                me.live().lyrics.finish(&id, answer)
            };
            // An answer for the song that runs now, and a prefetch is next in line.
            if changed || ahead {
                me.refresh_and_ring();
            }
        });
    }

    // ---- commands

    fn run(&self, commands: Vec<Command>, engine: &Arc<dyn AudioEngine>) {
        for command in commands {
            match command {
                Command::Engine(EngineCommand::Play) => {
                    self.unfade(engine);
                    engine.play();
                }
                Command::Engine(c @ EngineCommand::PreloadNext { .. }) => {
                    engine.set_crossfade(self.crossfade_for_next());
                    apply_engine(&self.faded(c), engine.as_ref());
                }
                Command::Engine(c @ EngineCommand::Load { .. }) => {
                    self.live().lyrics_gate = false;
                    apply_engine(&self.faded(c), engine.as_ref());
                }
                Command::Engine(c) => apply_engine(&self.faded(c), engine.as_ref()),
                Command::ResolveUrl {
                    entry, item, role, ..
                } => {
                    // The running song asks for its address: its lookups wait for its sound.
                    if matches!(role, swiftly_queue::player::UrlRole::Current) {
                        self.live().lyrics_gate = false;
                    }
                    self.resolve(entry, item);
                }
                Command::Report(report) => self.report(report),
                Command::Scrobble(Scrobble::Heard { item, started }) => self.heard(item, started),
                // The start report already tells a server that counts "now playing" (Subsonic).
                Command::Scrobble(Scrobble::NowPlaying { .. }) => {}
                Command::StorePending { item, started } => self.store_pending(&item, started),
                Command::FlushPending => self.flush_pending(),
                Command::RequestRadio { entry, seed, count } => self.radio(entry, &seed, count),
                Command::SaveQueue(saved) => self.save_queue(&saved),
                // Phase A: `Settings::exact_copy` stays off, the machine never asks.
                Command::FetchExactCopy { .. } => {}
            }
        }
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    fn bound(&self) -> Option<(Arc<dyn MusicSource>, Arc<AccountStore>)> {
        let live = self.live();
        Some((live.source.clone()?, live.store.clone()?))
    }

    /// Whether `source` is still the one this player is bound to.
    fn still_bound(&self, source: &Arc<dyn MusicSource>) -> bool {
        self.live()
            .source
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, source))
    }

    fn resolve(&self, entry: EntryId, item: QueueItem) {
        let (source, track) = {
            let live = self.live();
            (live.source.clone(), live.tracks.get(&item.id).cloned())
        };
        let (Some(source), Some(track)) = (source, track) else {
            self.feed_intent(Intent::UrlResolved {
                entry,
                resolution: Resolution::Unavailable,
            });
            return;
        };
        let session = self.new_session();
        let (connection, store) = {
            let live = self.live();
            (live.connection, live.store.clone())
        };
        let me = self.clone();
        self.spawn(async move {
            // A song on the device plays from its file, with or without a line: no question to the
            // server, nothing to wait for.
            if let Some(route) = me.local_route(&source, store.as_deref(), &track.id) {
                if me.still_bound(&source) {
                    me.feed_intent(Intent::UrlResolved {
                        entry,
                        resolution: Resolution::path(path_of(route, None, track.duration_secs)),
                    });
                }
                return;
            }
            // No line and no file: the machine skips to the next song that is there.
            if connection == Connection::None {
                if me.still_bound(&source) {
                    me.feed_intent(Intent::UrlResolved {
                        entry,
                        resolution: Resolution::Unavailable,
                    });
                }
                return;
            }
            // Jellyfin negotiates with the server first; Subsonic has nothing to ask.
            // The line or the setting can change while the server answers: the address is for now.
            let mut max_kbps = me.max_kbps();
            loop {
                source.prepare(std::slice::from_ref(&track), max_kbps).await;
                if !me.still_bound(&source) {
                    return;
                }
                let wanted = me.max_kbps();
                if wanted == max_kbps {
                    break;
                }
                max_kbps = wanted;
            }
            let resolution = match source.play_route(&track, &session, max_kbps) {
                Some(route) => {
                    Resolution::path(path_of(route, Some(source.kind()), track.duration_secs))
                }
                None => Resolution::Unavailable,
            };
            me.feed_intent(Intent::UrlResolved { entry, resolution });
        });
    }

    /// The highest rate for the line of now, `None` = original.
    fn max_kbps(&self) -> Option<u32> {
        let connection = self.live().connection;
        self.shell.core.settings().part().max_kbps(connection)
    }

    /// The route to the file of a song that is on the device (what the download manager saved in
    /// the account's directory), else `None`. The paths of the directory are relative to the
    /// host's data directory.
    fn local_route(
        &self,
        source: &Arc<dyn MusicSource>,
        store: Option<&AccountStore>,
        track_id: &str,
    ) -> Option<PlayRoute> {
        // The directory is decoded once and kept (a library of 20 000 songs would cost a decode per
        // song that starts); only a song that is on the device copies it for the route.
        let directory = store?.offline_cached();
        if !directory.is_loaded(track_id) {
            return None;
        }
        let root = self.shell.core.inner().host.data_dir.to_string_lossy();
        Offline::new(&source.account(), (*directory).clone(), false).local_route(track_id, &root)
    }

    fn report(&self, report: Report) {
        let (source, track) = {
            let live = self.live();
            (live.source.clone(), live.track_or_bare(&report.item.id))
        };
        let Some(source) = source else {
            return;
        };
        let state = PlaybackState {
            track,
            position_secs: report.position,
            paused: report.paused,
            kind: match report.path_kind {
                Some(RuleKind::Converted) => RouteKind::Transcoded,
                _ => RouteKind::Direct,
            },
            session: report.session,
            shuffled: report.shuffled,
            queue: report.queue,
            index: report.index,
            repeat: report.repeat,
            volume: (report.volume.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted: report.muted,
        };
        let play_report = match report.kind {
            ReportKind::Start => PlayReport::Started(state),
            ReportKind::Progress => PlayReport::Progress(state),
            ReportKind::Stopped => PlayReport::Stopped(state),
        };
        self.outbox(Job::Report(source, play_report));
    }

    fn heard(&self, item: QueueItem, started: f64) {
        // "Report plays" off: nothing is counted for the server.
        if !self.shell.core.settings().part().scrobble {
            return;
        }
        let (source, store, track) = {
            let live = self.live();
            (
                live.source.clone(),
                live.store.clone(),
                live.track_or_bare(&item.id),
            )
        };
        if let Some(source) = source {
            self.outbox(Job::Heard {
                source,
                item,
                track,
                started,
                store,
            });
        }
    }

    /// "Report plays" is off: what still waited for a server is thrown away, for every account.
    fn forget_listens(&self) {
        let core = &self.shell.core;
        for account in core.account_list().iter().flat_map(|l| l.accounts()) {
            core.store_for(&swiftly_music::AccountEntry::account_key(account))
                .forget_pending();
        }
    }

    /// Keeps a listen for later, unless plays are not to be reported.
    fn keep_listen(&self, store: &AccountStore, listen: PendingListen) {
        if self.shell.core.settings().part().scrobble {
            store.remember_pending(listen);
        }
    }

    /// The server may be there again: what waited for it goes out.
    fn flush_pending(&self) {
        self.shell.core.flush_hearts();
        if !self.shell.core.settings().part().scrobble {
            return self.forget_listens();
        }
        if let Some((source, store)) = self.bound() {
            self.outbox(Job::Flush(source, store));
        }
    }

    fn store_pending(&self, item: &QueueItem, started: f64) {
        let (store, title) = {
            let live = self.live();
            (
                live.store.clone(),
                live.tracks
                    .get(&item.id)
                    .map(|t| t.title.clone())
                    .unwrap_or_default(),
            )
        };
        if let Some(store) = store {
            self.keep_listen(
                &store,
                PendingListen {
                    track_id: item.id.clone(),
                    title,
                    time: started,
                },
            );
        }
    }

    /// Puts a job at the end of the serial outbox and starts the worker if none runs.
    fn outbox(&self, job: Job) {
        {
            let mut live = self.live();
            live.outbox.push_back(job);
            if live.outbox_running {
                return;
            }
            live.outbox_running = true;
        }
        let me = self.clone();
        self.spawn(async move {
            loop {
                let job = {
                    let mut live = me.live();
                    let Some(job) = live.outbox.pop_front() else {
                        live.outbox_running = false;
                        return;
                    };
                    job
                };
                me.do_job(job).await;
            }
        });
    }

    async fn do_job(&self, job: Job) {
        match job {
            Job::Report(source, report) => source.report(report).await,
            Job::Heard {
                source,
                item,
                track,
                started,
                store,
            } => {
                if source
                    .scrobble(&track, (started * 1000.0) as i64, false)
                    .await
                    .is_err()
                {
                    if self.still_bound(&source) {
                        // Not sent: the machine asks to keep it for later.
                        self.feed_intent(Intent::ScrobbleFailed { item, started });
                    } else if let Some(store) = store {
                        self.keep_listen(
                            &store,
                            PendingListen {
                                track_id: item.id,
                                title: track.title,
                                time: started,
                            },
                        );
                    }
                } else {
                    // The server is there (again): what is kept goes along.
                    self.flush_pending();
                }
            }
            Job::Flush(source, store) => {
                for listen in store.load_pending().entries() {
                    // Turned off while the list goes out: the rest stays here.
                    if !self.shell.core.settings().part().scrobble {
                        break;
                    }
                    let track = Track::new(listen.track_id.clone(), listen.title.clone());
                    match source
                        .scrobble(&track, (listen.time * 1000.0) as i64, true)
                        .await
                    {
                        // A song the server does not have any more never gets there: the ones after it must not wait.
                        Ok(())
                        | Err(MusicError::NotFound | MusicError::Server { code: 70, .. }) => {
                            store.pending_done(listen);
                        }
                        Err(_) => break,
                    }
                }
            }
        }
    }

    fn radio(&self, entry: EntryId, seed: &QueueItem, count: usize) {
        let (source, track) = {
            let live = self.live();
            (live.source.clone(), live.tracks.get(&seed.id).cloned())
        };
        let (Some(source), Some(track)) = (source, track) else {
            return;
        };
        let whole_library = self.live().player.origin() == Some(radio::WHOLE_LIBRARY);
        let me = self.clone();
        self.spawn(async move {
            let found = if whole_library {
                source
                    .tracks(ListQuery {
                        count: SHUFFLE_SONGS,
                        ..ListQuery::new(TrackSort::Random)
                    })
                    .await
                    .map(|page| page.items)
            } else {
                source.instant_mix(&MixTarget::Track(track), count).await
            };
            let Ok(mut found) = found else {
                if me.still_bound(&source) {
                    me.feed_intent(Intent::RadioFailed { entry });
                }
                return;
            };
            me.shell.core.heart_overlay(&mut found);
            if !me.still_bound(&source) {
                return;
            }
            let account = source.account();
            let items: Vec<QueueItem> = found.iter().map(|t| t.queue_item(&account)).collect();
            {
                let mut live = me.live();
                for t in found {
                    live.tracks.entry(t.id.clone()).or_insert(t);
                }
                live.tracks_rev += 1;
            }
            me.feed_intent(Intent::RadioSuggestions { entry, items });
        });
    }

    // ---- the saved queue

    fn save_queue(&self, saved: &swiftly_queue::queue::SavedQueue) {
        let (store, account, tracks) = {
            let mut live = self.live();
            let (Some(store), Some(account)) = (
                live.store.clone(),
                live.source.as_ref().map(|s| s.account()),
            ) else {
                return;
            };
            // The place is saved every half minute, the details of the songs only when they
            // changed; and they are written outside the lock, a tap must not wait for it.
            let sig = SavedTracks {
                account: tracks_key(&account),
                tracks_rev: live.tracks_rev,
                hearts_rev: live.hearts_rev,
                ids: saved.queue.entries().iter().map(|e| e.id.0).collect(),
            };
            let tracks = (live.saved_tracks.as_ref() != Some(&sig)).then(|| {
                saved
                    .queue
                    .entries()
                    .iter()
                    .filter_map(|e| live.tracks.get(&e.item.id).cloned())
                    .collect::<Vec<Track>>()
            });
            if tracks.is_some() {
                live.saved_tracks = Some(sig);
            }
            (store, account, tracks)
        };
        let _ = store.save_queue(saved);
        if let Some(blob) = tracks.and_then(|t| serde_json::to_string(&t).ok()) {
            let key_value = &self.shell.core.inner().host.store;
            if key_value
                .set(&tracks_key(&account), Value::Str(blob))
                .is_err()
            {
                self.live().saved_tracks = None;
            }
        }
    }

    fn restore(&self) {
        // Listens of an earlier run: the network may have come back while the app was closed.
        self.flush_pending();
        let (store, account) = {
            let live = self.live();
            (
                live.store.clone(),
                live.source.as_ref().map(|s| s.account()),
            )
        };
        let (Some(store), Some(account)) = (store, account) else {
            return;
        };
        let Some(saved) = store.load_queue() else {
            return;
        };
        let stored: Vec<Track> = self
            .shell
            .core
            .inner()
            .host
            .store
            .get_string(&tracks_key(&account))
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // The running song must be drawable; without its metadata the saved queue is left alone.
        let Some(current) = saved.queue.current().map(|e| e.item.id.clone()) else {
            return;
        };
        if !stored.iter().any(|t| t.id == current) {
            return;
        }
        // The saved queue keeps the key only; the recent list still knows the name.
        let context = saved.origin.as_ref().and_then(|key| {
            let recent = store.load_recent();
            recent.into_iter().find(|c| c.key() == *key)
        });
        {
            let mut live = self.live();
            // The machine ignores a restore while a queue runs; its metadata must stay then.
            if !live.player.queue().entries().is_empty() {
                return;
            }
            live.tracks = stored.into_iter().map(|t| (t.id.clone(), t)).collect();
            live.tracks_rev += 1;
            live.context = context;
        }
        self.feed_intent(Intent::Restore(Box::new(saved)));
    }

    /// The account may be another one now. The change waits its turn in the inbox: what the player
    /// is doing at this moment still belongs to the account before.
    fn account_changed(&self) {
        self.live().inbox.push_back(Step::Switch { retire: false });
        self.pump();
    }

    /// One step of the inbox (nobody else is in the player): stops for the account before and takes
    /// the active one, or none.
    fn switch_account(&self, retire: bool) {
        let source = self.shell.core.active_source();
        let same = {
            let live = self.live();
            match (&live.source, &source) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
        };
        if same {
            return;
        }
        // Clear first: the stop report of the running song goes to the account it played on.
        let (commands, engine) = {
            let mut live = self.live();
            live.queue_replaced = true;
            let now = self.machine_now();
            let commands = live.player.handle(Input::from(Intent::Clear), now);
            (commands, Arc::clone(&live.engine))
        };
        self.run(commands, &engine);
        {
            let mut live = self.live();
            live.source = source.filter(|_| !retire);
            live.store = (!retire).then(|| self.shell.core.active_store()).flatten();
            live.tracks.clear();
            live.tracks_rev += 1;
            live.undo = Undo::default();
            live.lyrics.reset();
        }
        if !retire {
            self.restore();
        }
    }

    /// The host lets this player go, for example because it makes a new one per account: what still
    /// runs is stopped and reported to the account it played on, and nothing is taken up again. While
    /// the account is still the active one (the app closes) it stays as it is.
    pub fn retire(&self) {
        self.live().inbox.push_back(Step::Switch { retire: true });
        self.pump();
    }

    /// The account that plays. A player made before the first sign-in takes the account now, also
    /// when the host has not told it yet: a tap on a song is never lost without a word.
    fn bound_account(&self) -> Option<AccountKey> {
        let unbound = self.live().source.is_none();
        if unbound {
            self.account_changed();
        }
        let bound = self.live().source.clone();
        // Still none: another thread is in the player and does the change before the tap that follows.
        let source = bound.or_else(|| self.shell.core.active_source());
        source.map(|s| s.account())
    }

    // ---- hearts

    fn toggle_favourite(&self) {
        let (source, id, on) = {
            let mut live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            let Some(id) = live.now_part.track_id.clone() else {
                return;
            };
            let Some(track) = live.tracks.get(&id) else {
                return;
            };
            let on = !track.favourite;
            if !self.shell.core.begin_heart(&id, on) {
                return;
            }
            if let Some(track) = live.tracks.get_mut(&id) {
                track.favourite = on;
            }
            live.hearts_rev += 1;
            live.notice = None;
            (source, id, on)
        };
        self.refresh_and_ring();
        self.shell.core.announce_heart(&id, on);
        let me = self.clone();
        self.spawn(async move {
            let result = me
                .shell
                .core
                .send_heart(&source, &FavouriteTarget::Track(id.clone()), on)
                .await;
            {
                let mut live = me.live();
                me.shell.core.finish_heart(&id);
                if let Err(error) = &result {
                    if let Some(track) = live.tracks.get_mut(&id) {
                        track.favourite = !on;
                        live.hearts_rev += 1;
                    }
                    live.notice = Some(music_error_text(&me.translator(), error));
                }
            }
            me.refresh_and_ring();
            if result.is_err() {
                me.shell.core.announce_heart(&id, !on);
            }
        });
    }

    // ---- the menu of the running song

    /// The running song with its details, and its queue entry.
    fn running(&self) -> Option<(EntryId, Track)> {
        let live = self.live();
        let entry = live.player.queue().current()?;
        Some((entry.id, live.tracks.get(&entry.item.id).cloned()?))
    }

    fn download_running(&self, on: bool) {
        let track = self.running().map(|(_, track)| track);
        request_song_download(&self.shell.core, track, on);
    }

    /// Asks for songs like the running one. The answer takes the place of what is upcoming while
    /// that song still runs; after a song change it is dropped, so it never cuts off another song.
    fn song_mix(&self) {
        let Some((entry, track)) = self.running() else {
            return;
        };
        let Some((source, _)) = self.bound() else {
            return;
        };
        self.live().notice = None;
        self.refresh_and_ring();
        let me = self.clone();
        self.spawn(async move {
            let found = source.similar_songs(&track, SONG_MIX_SIZE).await;
            if !me.still_bound(&source) || me.live().player.current_entry() != Some(entry) {
                return;
            }
            let failed = match found {
                Ok(mut songs) => {
                    songs.retain(|t| t.id != track.id);
                    if songs.is_empty() {
                        me.translator().t("Zu diesem Song gibt es keinen Mix.")
                    } else {
                        let mix = song_mix_of(&me.translator(), &track);
                        {
                            let mut live = me.live();
                            live.player.set_origin(Some(mix.key()));
                            live.context = Some(mix);
                        }
                        // The mix takes the place of the rest: no undo of its own.
                        me.live().undo = Undo::default();
                        me.feed_intent(Intent::ClearUpcoming);
                        me.enqueue(songs, false);
                        let resting = !me.live().player.wants_play();
                        if resting {
                            me.send(PlayerIntent::Play);
                        }
                        return;
                    }
                }
                Err(error) => music_error_text(&me.translator(), &error),
            };
            me.live().notice = Some(failed);
            me.refresh_and_ring();
        });
    }

    // ---- timers

    fn arm(&self, live: &mut Live, mono: f64) {
        let mut due = live.player.next_deadline_from(mono);
        // The next lyrics line starting is a due time too, while the clock runs.
        let (position, rate) = live.lyrics_clock(mono);
        if rate > 0.0
            && let Some(gap) = live.lyrics.next_change_in(position)
        {
            let at = mono + gap / rate;
            due = Some(due.map_or(at, |d| d.min(at)));
        }
        let same = match (live.armed, due) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-3,
            (a, b) => a == b,
        };
        if same {
            return;
        }
        live.armed = due;
        live.timer_gen += 1;
        let Some(due) = due else {
            return;
        };
        let generation = live.timer_gen;
        let wait = (due - mono).max(MIN_SLEEP);
        let me = self.clone();
        self.spawn(async move {
            me.shell.sleeper.sleep(wait).await;
            {
                let mut live = me.live();
                if live.timer_gen != generation {
                    return;
                }
                live.armed = None;
            }
            me.feed_intent(Intent::Tick);
        });
    }

    // ---- the parts

    /// Rebuilds the parts and the timer; returns the bell indices that changed.
    fn refresh(&self, live: &mut Live) -> Vec<usize> {
        let now = self.machine_now();
        let mut rung = Vec::new();

        let entry = live.player.current_entry();
        let index = live.player.queue().position();
        if live.queue_replaced {
            live.queue_replaced = false;
            live.last_entry = None;
            live.last_index = None;
            live.step = None;
            live.undo = Undo::default();
        }
        if entry != live.last_entry {
            let count = live.player.queue().entries().len();
            let wrap = live.player.queue().repeat() != Repeat::Off;
            live.step = carousel_step(live.last_index, index, count, wrap);
            live.last_entry = entry;
            live.notice = None;
        }
        live.last_index = index;

        let mut now_part = self.build_now(live, now.mono);
        // A clock that still runs along the same line is not a change: without this `mono_at` would
        // differ on every refresh and ring `now` for each input.
        now_part.anchor = live.now_part.anchor.or_same_line(now_part.anchor);
        if *live.now_part != now_part {
            live.now_part = Arc::new(now_part);
            rung.push(NOW_INDEX);
        }

        let sig = QueueSig {
            ids: live
                .player
                .queue()
                .entries()
                .iter()
                .map(|e| e.id.0)
                .collect(),
            position: index,
            repeat: live.player.queue().repeat(),
            shuffle: live.player.queue().is_shuffled(),
            tracks_rev: live.tracks_rev,
            undo: live.undo.first().map(|e| (e.id.0, live.undo.count())),
        };
        if live.queue_sig.as_ref() != Some(&sig) {
            let known = live
                .queue_sig
                .as_ref()
                .is_some_and(|old| old.tracks_rev == sig.tracks_rev);
            let part = self.build_queue(live, known);
            live.queue_sig = Some(sig);
            if !part.is_same(&live.queue_part) {
                live.queue_part = Arc::new(part);
                rung.push(QUEUE_INDEX);
            }
        }

        let track = match &live.mirror {
            Some(mirror) => mirror.track.as_ref().map(|t| t.id.clone()),
            None => live.now_part.track_id.clone(),
        };
        let enabled = live.lyrics_enabled;
        if let Wanted::Fetch(id) = live.lyrics.follow(track.as_deref(), enabled) {
            live.lyrics_job = Some(id);
        }
        // The song after this one: its lyrics are fetched while this one plays.
        let next = live
            .player
            .queue()
            .next_entry()
            .map(|e| e.item.id.clone())
            .filter(|id| live.mirror.is_none() && live.tracks.contains_key(id));
        if let Some(id) = live.lyrics.prefetch_wanted(next.as_deref(), enabled) {
            live.lyrics_prefetch = Some(id);
        }
        let mut lyrics = live.lyrics.part(live.lyrics_clock(now.mono).0);
        lyrics.text = live.lyrics_part.text;
        if *live.lyrics_part != lyrics {
            if !lyrics.has_text_of(&live.lyrics_part) {
                lyrics.text += 1;
            }
            live.lyrics_part = Arc::new(lyrics);
            rung.push(LYRICS_INDEX);
        }

        let volume = VolumePart {
            volume: live.player.volume(),
            muted: live.player.is_muted(),
        };
        if live.volume_part != volume {
            live.volume_part = volume;
            rung.push(VOLUME_INDEX);
        }

        self.arm(live, now.mono);
        rung
    }

    fn build_now(&self, live: &Live, mono: f64) -> NowPart {
        let player = &live.player;
        let mut part = idle_now(live.output.clone());
        part.state = player.state();
        part.playing = player.wants_play();
        part.loading_visible = player.loading_visible(mono);
        part.repeat = player.queue().repeat();
        part.shuffle = player.queue().is_shuffled();
        part.step = live.step;
        part.anchor = PositionAnchor {
            pos: player.display_position(mono),
            rate: player.position_rate(),
            mono_at: mono,
        };
        if let PlayState::Failed(reason) = part.state {
            part.error = Some(failure_text(&self.translator(), reason));
        }
        part.notice = live.notice.clone().or_else(|| {
            let words = match player.silent_line(mono)? {
                FailReason::Offline => "Du bist offline.",
                _ => "Server ist abgetaucht",
            };
            Some(self.translator().t(words))
        });
        let Some(entry) = player.queue().current() else {
            return part;
        };
        part.entry = Some(entry.id.0);
        part.track_id = Some(entry.item.id.clone());
        part.download = Some(self.shell.core.downloads().song(&entry.item.id));
        part.duration = player.duration().or(entry.item.duration);
        let track = live.tracks.get(&entry.item.id);
        let tr = self.translator();
        part.quality = player
            .current_path()
            .and_then(|path| quality_of(path, track, &tr));
        part.context = live
            .context
            .as_ref()
            .filter(|c| !entry.by_itself && player.origin() == Some(c.key().as_str()))
            .and_then(|c| context_of(&tr, c));
        if let Some(track) = live.tracks.get(&entry.item.id) {
            part.album_id = track.album_id.clone();
            part.artist_id = track.artist_id.clone();
            part.artists = track.artist_links();
            part.title = track.title.clone();
            part.artist = track.artist.clone();
            part.album = track.album.clone();
            part.favourite = track.favourite;
            part.duration = part.duration.or(track.duration_secs);
            if let (Some(image), Some(source)) = (&track.image, &live.source) {
                part.cover = Some(ImageUrls::of(source.as_ref(), image));
                part.tint_key = tint_key(source.as_ref(), image);
                part.tint = part
                    .tint_key
                    .as_deref()
                    .and_then(|k| self.shell.core.tint(k));
            }
        }
        part
    }

    /// `known`: the details of the songs are those of the last build, so its rows are taken over.
    /// A song change in a queue of thousands then makes two rows, not all of them.
    fn build_queue(&self, live: &Live, known: bool) -> QueuePart {
        let queue = live.player.queue();
        let current = queue.position();
        let old: HashMap<u64, &Arc<QueueRow>> = if known {
            live.queue_part.rows.iter().map(|r| (r.entry, r)).collect()
        } else {
            HashMap::new()
        };
        let rows: Vec<Arc<QueueRow>> = queue
            .entries()
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let place = match current {
                    Some(c) if i == c => RowPlace::Current,
                    Some(c) if i < c => RowPlace::Played,
                    _ => RowPlace::Upcoming,
                };
                if let Some(row) = old.get(&e.id.0)
                    && row.track_id == e.item.id
                    && row.by_itself == e.by_itself
                    && row.duration == e.item.duration
                {
                    return if row.place == place {
                        Arc::clone(row)
                    } else {
                        Arc::new(QueueRow {
                            place,
                            ..QueueRow::clone(row)
                        })
                    };
                }
                let track = live.tracks.get(&e.item.id);
                Arc::new(QueueRow {
                    entry: e.id.0,
                    track_id: e.item.id.clone(),
                    title: track.map(|t| t.title.clone()).unwrap_or_default(),
                    artist: track.and_then(|t| t.artist.clone()),
                    album: track.and_then(|t| t.album.clone()),
                    duration: e.item.duration,
                    cover: track.and_then(|t| t.image.as_ref()).and_then(|image| {
                        live.source
                            .as_ref()
                            .map(|s| ImageUrls::of(s.as_ref(), image))
                    }),
                    place,
                    artists: track.map(|t| t.artist_links()).unwrap_or_default(),
                    by_itself: e.by_itself,
                })
            })
            .collect();
        let kept = same_rows(&rows, &live.queue_part.rows, QueueRow::is_same_song);
        QueuePart {
            version: live.queue_part.version + u64::from(!kept),
            rows,
            current,
            repeat: queue.repeat(),
            shuffle: queue.is_shuffled(),
            undo_title: live.undo.first().map(|e| {
                live.undo
                    .tracks
                    .iter()
                    .find(|t| t.id == e.item.id)
                    .or_else(|| live.tracks.get(&e.item.id))
                    .map(|t| t.title.clone())
                    .unwrap_or_default()
            }),
            undo_count: live.undo.count(),
        }
    }
}

/// The contexts of a play request that are no "collection" the start grid could open again: a
/// song picked from the library's song list or from a search.
const CONTEXTS_WITHOUT_PAGE: [&str; 3] = ["songs", SHUFFLED_SONGS, "search"];

impl<T: HttpTransport + 'static> PlayerVm<T> {
    /// Turns the request into a queue and plays it on this device: the tracks become the queue in the order the screen shows them;
    /// with `shuffle` they are shuffled (the chosen start song stays first).
    pub(crate) fn play_here(&self, request: PlayRequest) {
        self.shell.core.note_play();
        let Some(account) = self.bound_account() else {
            return;
        };
        self.remember_context(&request.collection);
        let items: Vec<QueueItem> = request
            .tracks
            .iter()
            .map(|t| t.queue_item(&account))
            .collect();
        {
            let mut live = self.live();
            live.context = Some(request.collection.clone());
            live.tracks = request
                .tracks
                .iter()
                .map(|t| (t.id.clone(), t.clone()))
                .collect();
            live.tracks_rev += 1;
        }
        let start = request.start.min(items.len() - 1);
        // An audiobook part continues where the server saved its place.
        let start_at = request
            .tracks
            .get(start)
            .filter(|t| t.is_audiobook_part && !request.shuffle)
            .and_then(|t| t.resume_secs);
        self.feed_intent(Intent::PlayQueue {
            items,
            start: (!(request.shuffle && start == 0)).then_some(start),
            shuffle: request.shuffle,
            album: request.collection.kind == swiftly_music::model::CollectionKind::Album,
            start_at,
            origin: Some(request.collection.key()),
        });
    }

    /// Puts the collection a queue was started from first in the device's recent list (the start
    /// grid reads it). Every way into the player passes here, so a playlist, Lieblingssongs, an
    /// artist or a genre is remembered like an album, whichever page started it.
    fn remember_context(&self, collection: &CollectionRef) {
        let id = collection.id.as_str();
        if CONTEXTS_WITHOUT_PAGE.contains(&id) || is_passing_mix(id) {
            return;
        }
        let store = self.live().store.clone();
        if let Some(store) = store {
            let list = store.remember_recent(collection.clone(), (self.shell.now)());
            self.shell.core.announce_recent();
            if collection.kind == CollectionKind::Artist
                && list
                    .first()
                    .is_some_and(|r| r.id == collection.id && r.image.is_none())
            {
                self.fetch_picture(store, collection.id.clone());
            }
        }
    }

    /// The top songs and the mix of an artist know only the name: the picture for the recent list
    /// is asked for. Without an answer the entry stays as it is.
    fn fetch_picture(&self, store: Arc<AccountStore>, artist_id: String) {
        let Some(source) = self.live().source.clone() else {
            return;
        };
        let core = self.shell.core.clone();
        self.spawn(async move {
            if let Ok(detail) = source.artist(&artist_id).await
                && store.refresh_recent(&[CollectionRef::from_artist(&detail.artist, None)])
            {
                core.announce_recent();
            }
        });
    }
}

impl<T: HttpTransport + 'static> PlaySink for PlayerVm<T> {
    /// Plays it on the device that is chosen: this one ([`PlayerVm::play_here`]) or another.
    fn play(&self, request: PlayRequest) {
        if request.tracks.is_empty() {
            return;
        }
        if self.goes_elsewhere(&request) {
            self.shell.core.note_play();
            self.remember_context(&request.collection);
            return;
        }
        self.play_here(request);
    }

    /// "Play next" / "Add to queue": the tracks join the running queue.
    fn enqueue(&self, tracks: Vec<swiftly_music::model::Track>, next: bool) {
        if tracks.is_empty() {
            return;
        }
        let elsewhere = self.live().elsewhere.clone();
        if elsewhere.is_some_and(|take| take(&tracks, next)) {
            return;
        }
        let Some(account) = self.bound_account() else {
            return;
        };
        let items: Vec<QueueItem> = tracks.iter().map(|t| t.queue_item(&account)).collect();
        {
            let mut live = self.live();
            live.tracks
                .extend(tracks.iter().map(|t| (t.id.clone(), t.clone())));
            live.tracks_rev += 1;
        }
        self.feed_intent(if next {
            Intent::PlayNext(items)
        } else {
            Intent::AddToEnd(items)
        });
    }
}

// ---------------------------------------------------------------- helpers

/// The key-value entry that keeps the track details of an account's saved queue.
pub(crate) fn tracks_key(account: &AccountKey) -> String {
    format!("musik.player.tracks.{}", account.key())
}

fn rule_format(format: &AudioFormat) -> RuleFormat {
    RuleFormat {
        codec: format.codec.clone(),
        container: format.container.clone(),
        bitrate: format.bitrate_kbps.map(i64::from),
        bit_depth: format.bit_depth.map(i64::from),
        sample_rate: format.sample_rate_hz.map(i64::from),
        channels: format.channels.map(i64::from),
        mime: format.mime.clone(),
    }
}

/// The source's route as the machine's play path.
/// The path for the machine. A converted stream from a server (no length, no ranges) is marked as
/// progressive, so the engine plays it while it arrives; `kind` says how a seek in it is served:
/// Subsonic takes a start time (`timeOffset`), Jellyfin's demo server ignored `StartTimeTicks`, so
/// there a seek decodes and drops (and starts again for a seek back).
fn path_of(
    route: PlayRoute,
    kind: Option<swiftly_music::model::SourceKind>,
    length_secs: Option<f64>,
) -> PlayPath {
    let address = match (route.kind, kind) {
        (RouteKind::Transcoded, Some(kind)) if route.address.starts_with("http") => {
            swiftly_queue::progressive::mark_with_length(
                &route.address,
                match kind {
                    swiftly_music::model::SourceKind::Subsonic => {
                        swiftly_queue::progressive::SeekMode::TimeOffset
                    }
                    swiftly_music::model::SourceKind::Jellyfin => {
                        swiftly_queue::progressive::SeekMode::Discard
                    }
                },
                length_secs.map(|s| (s * 1000.0).round() as u64),
            )
        }
        _ => route.address,
    };
    PlayPath {
        url: address,
        mime: route.mime,
        kind: match route.kind {
            RouteKind::Direct => RuleKind::Direct,
            RouteKind::Transcoded => RuleKind::Converted,
        },
        format: route.format.as_ref().map(rule_format),
        conversion: route.transcode.map(|t| Conversion {
            codec: t.codec,
            bitrate: i64::from(t.bitrate_kbps),
        }),
        session: route.session,
    }
}

#[cfg(test)]
mod progressive_path_tests {
    use super::*;
    use swiftly_music::model::SourceKind;
    use swiftly_queue::progressive::{SeekMode, parse};

    fn route(address: &str, kind: RouteKind) -> PlayRoute {
        PlayRoute {
            address: address.to_owned(),
            mime: None,
            kind,
            format: None,
            transcode: None,
            session: None,
        }
    }

    #[test]
    fn a_server_transcode_is_marked_progressive_with_the_seek_mode_of_its_server() {
        let url = "https://s/rest/stream.view?id=1&format=mp3";
        let sub = path_of(
            route(url, RouteKind::Transcoded),
            Some(SourceKind::Subsonic),
            Some(105.395),
        );
        assert_eq!(
            swiftly_queue::progressive::length_ms(&sub.url),
            Some(105_395)
        );
        assert_eq!(
            parse(&sub.url),
            Some((url.to_owned(), SeekMode::TimeOffset))
        );
        let jf = path_of(
            route(url, RouteKind::Transcoded),
            Some(SourceKind::Jellyfin),
            None,
        );
        assert_eq!(parse(&jf.url), Some((url.to_owned(), SeekMode::Discard)));
    }

    #[test]
    fn direct_files_and_device_files_keep_their_address() {
        let url = "https://s/rest/stream.view?id=1";
        assert_eq!(
            path_of(
                route(url, RouteKind::Direct),
                Some(SourceKind::Subsonic),
                None
            )
            .url,
            url
        );
        assert_eq!(
            path_of(route(url, RouteKind::Transcoded), None, None).url,
            url
        );
        let file = "file:///data/a.flac";
        assert_eq!(
            path_of(
                route(file, RouteKind::Transcoded),
                Some(SourceKind::Jellyfin),
                None
            )
            .url,
            file
        );
    }
}
