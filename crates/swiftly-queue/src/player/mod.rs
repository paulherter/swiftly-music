//! The audio player as one pure state machine, independent of any engine.
//!
//! Behaviour source: the old Swift player (`Spieler.swift`); the rule modules next to this one
//! (queue, radio, scrobble, loudness, position clock, network debounce, play rule, exact copy)
//! do the deciding, this module only wires them. No IO, no clock, no random source of its own:
//! the host feeds an [`Intent`] (what the user or the host wants, plus the answers to the
//! machine's questions) or an [`AudioEvent`] (what the engine did) together with the time
//! ([`Now`]) into [`Player::handle`] and carries out the returned [`Command`]s.
//!
//! All transitions live in `handle` (`Player::intent` and `Player::engine_event` behind it); the
//! state is the single enum [`State`]. What is not a state but a fact about the running item
//! (loaded, exact copy, open report run) sits in the item's own record and is only valid with
//! one.
//!
//! Rules carried over from the old player:
//! - the next entry is prepared behind the running one (gapless), except for "repeat one";
//! - "previous" restarts the song after 3 s, before that it goes to the previous one;
//! - a failing song is skipped, three in a row stop the player; when only the line failed the player
//!   stays at the song and tries again by itself (module `outage`), but a song that has not begun
//!   gives way to one on the device; a preloaded one that fails is not tried again before its turn,
//!   except after a while when it was the line; an unavailable song does not skip (online), offline it
//!   skips to the next playable one, never in a circle;
//! - the end of the queue stops with the last song ready from the start;
//! - reports to the server: start once the song really plays, progress every 10 s and at every
//!   change (pause, play, seek, volume), exactly one stop per run, the stop of a natural end at
//!   the full length; a listen counts after half the song or four minutes of real listening,
//!   offline it is stored for later;
//! - the radio tops the queue up once per song;
//! - every song gets its own loudness level, per album only for an album in its own order;
//! - a streamed FLAC file is swapped for its exact copy where it cannot be heard.
//!
//! Left out on purpose (shells): Connect and Sonos remote control, restarting a media service,
//! the lock-screen card, the level tap.

mod engine;
mod outage;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

pub use engine::{AudioEngine, AudioEvent, EngineCommand, FailKind};

use crate::item::QueueItem;
use crate::loudness;
use crate::network::{Connection, NetDebounce};
use crate::play_rule::{PlayKind, PlayPath};
use crate::position_clock::PositionClock;
use crate::queue::{
    EntryId, Queue, QueueEntry, Repeat, SavedQueue, ShuffleRng, SystemRandom, TakenOut,
};
use crate::scrobble::{self, ListenTime};
use crate::{exact_copy, radio};

/// "Previous" restarts the song when it ran longer than this.
pub const RESTART_AFTER: f64 = 3.0;
/// A jump never lands closer than this to the end.
pub const SEEK_END_MARGIN: f64 = 0.25;
/// Progress reports while playing.
pub const PROGRESS_EVERY: f64 = 10.0;
/// So many failures in a row stop the player.
pub const MAX_FAILURES: u32 = 3;
/// Changes are collected this long before the queue is saved.
pub const SAVE_DEBOUNCE: f64 = 2.0;
/// While playing the queue is saved this often: an app that is ended loses no more of its place.
pub const SAVE_EVERY: f64 = 5.0;
/// A queue of more songs than [`LONG_QUEUE`] is saved this often: every time the whole of it is written.
pub const SAVE_LONG_EVERY: f64 = 30.0;
pub const LONG_QUEUE: usize = 300;
/// Waiting shows only after this long (the play button does not flicker).
pub const LOADING_THRESHOLD: f64 = 0.4;
/// After this many seconds of waiting the listener is told that the server does not answer; the player goes on trying.
pub const SILENT_AFTER: f64 = 8.0;
/// A song that stopped because the line was gone goes on by itself within this many seconds: the player tries again, and
/// at once when a network is reported. Later the listener has turned to something else, and music out of nowhere would startle.
pub const RESUME_ON_LINE: f64 = 120.0;
/// Beyond this many seconds between the engine report and the shown spot, resume seeks the engine.
const RESUME_RESYNC: f64 = 0.3;
/// For so many seconds after a pause of our own, the engine's word "paused" is the answer to it, not a pause by itself.
const PAUSE_ANSWER: f64 = 1.0;
/// After a jump, engine reports are stale until one lands this close to the target (plus the
/// time run since) or the jump is this old.
const SEEK_LANDING_TOLERANCE: f64 = 1.0;
const SEEK_LANDING_WINDOW: f64 = 1.5;
/// So many suggestions the radio asks for (of which [`radio::DEFAULT_COUNT`] are used).
pub const RADIO_REQUEST: usize = 50;
/// How long after a failed draw from the library the next one is tried (seconds).
pub const RADIO_AGAIN: f64 = 15.0;

/// The time of an input: a monotonic clock for tickers and timers, Unix seconds for what is
/// reported to a server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    pub mono: f64,
    pub unix: f64,
}

impl Now {
    pub fn new(mono: f64, unix: f64) -> Self {
        Self { mono, unix }
    }
}

/// Why the player stands in [`State::Failed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    /// No network and nothing playable left in the queue.
    Offline,
    /// The source has no way to play this song.
    Unplayable,
    /// The engine failed three times in a row, on the last song, or the server cannot be reached.
    Engine(FailKind),
}

/// Where the player is. The one state of the whole machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing in the queue.
    Idle,
    /// The running entry is being resolved or loaded. `autoplay`: it plays as soon as it is
    /// ready (else it waits paused: "next" in a pause stays in the pause).
    Loading {
        autoplay: bool,
    },
    Playing,
    Paused,
    /// Playing, but the engine waits for data.
    Buffering,
    /// The queue played to its end; the last song waits at the start.
    Ended,
    Failed(FailReason),
}

/// Settings the player reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Top the queue up with similar songs.
    pub radio: bool,
    /// Level every song (loudness).
    pub level_loudness: bool,
    /// Data saver mode: no exact copy of FLAC streams.
    pub saver: bool,
    /// Load the exact copy of streamed FLAC files on the side and swap to it (the old app's
    /// way, see [`exact_copy`]). Off by default: a host whose engine seeks exactly in a stream
    /// does not need it and never gets a [`Command::FetchExactCopy`].
    pub exact_copy: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            radio: false,
            level_loudness: true,
            saver: false,
            exact_copy: false,
        }
    }
}

/// The answer to [`Command::ResolveUrl`].
#[derive(Debug, Clone, PartialEq)]
pub enum Resolution {
    Path(Box<PlayPath>),
    /// The source has no way to play it (offline and not downloaded, no access).
    Unavailable,
}

impl Resolution {
    /// The way to play it.
    pub fn path(path: PlayPath) -> Self {
        Resolution::Path(Box::new(path))
    }
}

/// Everything the host feeds besides engine events: wishes, settings, answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// Play a new queue. `start`: the chosen song; `None` with `shuffle` means "shuffle all".
    /// `album`: the queue is an album in its own order (loudness per album). `start_at`: seconds
    /// into the first song (audiobook resume point).
    PlayQueue {
        items: Vec<QueueItem>,
        start: Option<usize>,
        shuffle: bool,
        album: bool,
        start_at: Option<f64>,
        origin: Option<String>,
    },
    /// Put a stored queue back, paused, at its place.
    Restore(Box<SavedQueue>),
    /// Toggles (the button). Media keys and remote commands with a fixed meaning use `Play`
    /// and `Pause`.
    PlayPause,
    Play,
    Pause,
    /// Pause and close the run for the server (a stop from outside); play begins a new run.
    Stop,
    Next,
    Previous,
    Seek(f64),
    SetRepeat(Repeat),
    SetShuffle(bool),
    /// Queue edits, done by the queue module.
    PlayNext(Vec<QueueItem>),
    AddToEnd(Vec<QueueItem>),
    Remove(EntryId),
    MoveEntry {
        id: EntryId,
        to: i64,
    },
    ClearUpcoming,
    /// Puts back what was taken out of the queue, given in the order it was taken out. The last
    /// goes back first, so each finds the neighbours it had.
    PutBack(Vec<TakenOut>),
    JumpTo(EntryId),
    /// The sound comes from another output from now on (back from a speaker): loads the running song again, or `entry`
    /// when the speaker is already there, at `at` seconds. The queue stays exactly as it is.
    GoOnHere {
        entry: Option<EntryId>,
        at: f64,
        play: bool,
    },
    /// Stop and empty everything.
    Clear,
    /// User volume 0..1.
    SetVolume(f64),
    SetMuted(bool),
    SetSettings(Settings),
    /// What the system reports about the line (debounced here).
    NetworkChanged(Connection),
    /// The quality the user wants changed: the prepared song is asked for again.
    QualityChanged,
    /// Time passes: timers (progress, network debounce, saving) are checked.
    Tick,
    /// A call or alarm: pause, and remember whether it ran.
    InterruptionBegan,
    InterruptionEnded {
        should_resume: bool,
    },
    /// Headphones pulled: pause.
    OutputLost,
    /// The answer to [`Command::ResolveUrl`].
    UrlResolved {
        entry: EntryId,
        resolution: Resolution,
    },
    /// The exact copy of a streamed FLAC file lies in the cache ([`Command::FetchExactCopy`]).
    ExactCopyReady {
        entry: EntryId,
        url: String,
    },
    /// The answer to [`Command::RequestRadio`].
    RadioSuggestions {
        entry: EntryId,
        items: Vec<QueueItem>,
    },
    /// The answer to [`Command::RequestRadio`] did not come. A draw from the library is asked for again after a while.
    RadioFailed {
        entry: EntryId,
    },
    /// Sending a heard song failed: it is stored for later.
    ScrobbleFailed {
        item: QueueItem,
        started: f64,
    },
    /// The song `entry` failed with [`FailKind::Unreachable`]; `on_device` are the ids of the queue
    /// that play without the server.
    ServerUnreachable {
        entry: EntryId,
        on_device: Vec<String>,
    },
    /// The file of `entry` could not be decoded ([`FailKind::Decode`]); `path` is the same song as the
    /// server converts it. Used once per song: a conversion that fails too counts as the failure.
    PlayConverted {
        entry: EntryId,
        path: Box<PlayPath>,
    },
}

/// One input of the machine.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Intent(Box<Intent>),
    Engine(AudioEvent),
}

impl From<Intent> for Input {
    fn from(i: Intent) -> Self {
        Input::Intent(Box::new(i))
    }
}

impl From<AudioEvent> for Input {
    fn from(e: AudioEvent) -> Self {
        Input::Engine(e)
    }
}

/// What a resolved address is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlRole {
    /// The running entry: loaded as soon as the answer comes.
    Current,
    /// The next entry: prepared behind the running one.
    Preload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Start,
    Progress,
    Stopped,
}

/// A play report for a server with sessions (Jellyfin: `Sessions/Playing`, `/Progress`,
/// `/Stopped`). The host routes it by `item.source`; sources without sessions ignore it.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub kind: ReportKind,
    pub entry: EntryId,
    pub item: QueueItem,
    pub position: f64,
    pub paused: bool,
    /// Direct or converted, when the address is known.
    pub path_kind: Option<PlayKind>,
    /// The server's play session of the address (Jellyfin `PlaySessionId`).
    pub session: Option<String>,
    pub shuffled: bool,
    pub repeat: Repeat,
    /// Ids of the whole queue and the place in it.
    pub queue: Vec<String>,
    pub index: Option<usize>,
    pub volume: f64,
    pub muted: bool,
}

/// A listen for a server that counts listens (Subsonic `scrobble`). `started`: Unix seconds
/// when the run began.
#[derive(Debug, Clone, PartialEq)]
pub enum Scrobble {
    NowPlaying { item: QueueItem, started: f64 },
    Heard { item: QueueItem, started: f64 },
}

/// What the host has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Engine(EngineCommand),
    Report(Report),
    Scrobble(Scrobble),
    /// A listen that could not be sent (no network): keep it for [`Command::FlushPending`].
    StorePending {
        item: QueueItem,
        started: f64,
    },
    /// The network is back: send what was stored.
    FlushPending,
    /// Fetch similar songs for `seed`, or more of the library when the queue's origin is [`radio::WHOLE_LIBRARY`], and answer
    /// with [`Intent::RadioSuggestions`].
    RequestRadio {
        entry: EntryId,
        seed: QueueItem,
        count: usize,
    },
    /// Store the queue and the place in it (debounced here already).
    SaveQueue(Box<SavedQueue>),
    /// Find the way to play `item` on the given line and answer with [`Intent::UrlResolved`].
    ResolveUrl {
        entry: EntryId,
        item: QueueItem,
        network: Connection,
        role: UrlRole,
    },
    /// Load the file of a streamed FLAC song into the cache and answer with
    /// [`Intent::ExactCopyReady`] (only on Wi-Fi, see [`exact_copy::may_load`]).
    FetchExactCopy {
        entry: EntryId,
        url: String,
    },
}

/// The running entry and the facts that only hold for it.
#[derive(Debug, Clone)]
struct Current {
    entry: EntryId,
    item: QueueItem,
    /// `None` while the address is being resolved.
    path: Option<PlayPath>,
    /// The engine has the item ready.
    loaded: bool,
    /// The engine reported sound for it.
    engine_playing: bool,
    /// It plays from the exact copy of the file.
    exact: bool,
    /// The exact copy is there, but not swapped in yet.
    copy: Option<String>,
    /// A jump landed inexactly in the stream: sound and display are apart.
    slipped: bool,
}

impl Current {
    /// The entry before anything is known about it.
    fn fresh(entry: &QueueEntry) -> Self {
        Self {
            entry: entry.id,
            item: entry.item.clone(),
            path: None,
            loaded: false,
            engine_playing: false,
            exact: false,
            copy: None,
            slipped: false,
        }
    }
}

/// The entry prepared behind the running one.
#[derive(Debug, Clone)]
struct Preload {
    entry: EntryId,
    path: Option<PlayPath>,
    copy: Option<String>,
}

/// One run of the running song for the server: from the first sound to the stop.
#[derive(Debug, Clone, Copy)]
struct Run {
    /// Unix seconds.
    started: f64,
    heard_sent: bool,
    /// Monotonic.
    last_progress: f64,
}

/// The audio player. See the module docs.
pub struct Player<R: ShuffleRng = SystemRandom> {
    rng: R,
    settings: Settings,
    queue: Queue,
    origin: Option<String>,
    /// The queue is an album played in its own order.
    album_order: bool,
    state: State,
    current: Option<Current>,
    preload: Option<Preload>,
    /// Entries whose preload failed: no new try before their turn.
    failed_preload: HashSet<EntryId>,
    failures: u32,
    /// Songs passed over in a row offline because they are not on the device (no failure: the
    /// queue is walked at most once).
    skips: usize,
    /// The song and position the walk over missing songs began at: without a song that is there the
    /// player stands at it again.
    walk_from: Option<(EntryId, f64)>,
    position: f64,
    duration: Option<f64>,
    clock: PositionClock,
    listen: ListenTime,
    run: Option<Run>,
    net: NetDebounce,
    connection: Connection,
    volume: f64,
    muted: bool,
    radio_for: Option<EntryId>,
    /// When a draw from the library that failed is asked for again (monotonic).
    radio_again: Option<f64>,
    /// When the engine was last told to pause.
    pause_sent: Option<f64>,
    /// Since when the player waits while it should play (monotonic).
    waiting_since: Option<f64>,
    /// A call ran over playing music.
    resume_after_interruption: bool,
    /// The line went away under playing music: when (Unix seconds, they also count while the app sleeps).
    line_lost: Option<f64>,
    /// The running song waits for its line, or has only just got it back.
    outage: Option<outage::Outage>,
    /// The next song is prepared once more after a failure of the line.
    prepare_again: Option<outage::PrepareAgain>,
    /// There was sound since the listener chose this queue.
    sounded: bool,
    save_due: Option<f64>,
    /// When the queue was last saved; `None` until the first sound.
    last_save: Option<f64>,
    /// A jump the engine has not confirmed yet: reports from before it are stale.
    landing: Option<Landing>,
}

/// A jump sent to the engine, waiting for the first report from its target.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Landing {
    target: f64,
    since: f64,
}

impl Landing {
    /// A report from the target onwards (plus what ran since) landed the jump; a report from
    /// before the jump is stale. After the window every report counts again.
    fn accepts(&self, p: f64, now: f64) -> bool {
        let elapsed = (now - self.since).max(0.0);
        elapsed > SEEK_LANDING_WINDOW
            || (p >= self.target - SEEK_LANDING_TOLERANCE
                && p <= self.target + elapsed + SEEK_LANDING_TOLERANCE)
    }
}

impl Player<SystemRandom> {
    pub fn with_system_random(settings: Settings) -> Self {
        Self::new(settings, SystemRandom::new())
    }
}

impl<R: ShuffleRng> Player<R> {
    pub fn new(settings: Settings, rng: R) -> Self {
        Self {
            rng,
            settings,
            queue: Queue::new(),
            origin: None,
            album_order: false,
            state: State::Idle,
            current: None,
            preload: None,
            failed_preload: HashSet::new(),
            failures: 0,
            skips: 0,
            walk_from: None,
            position: 0.0,
            duration: None,
            clock: PositionClock::new(),
            listen: ListenTime::new(),
            run: None,
            net: NetDebounce::new(),
            // Until the host says otherwise the device counts as online.
            connection: Connection::Wifi,
            volume: 1.0,
            muted: false,
            radio_for: None,
            radio_again: None,
            pause_sent: None,
            waiting_since: None,
            resume_after_interruption: false,
            line_lost: None,
            outage: None,
            prepare_again: None,
            sounded: false,
            save_due: None,
            last_save: None,
            landing: None,
        }
    }

    // MARK: read

    pub fn state(&self) -> State {
        self.state
    }

    /// The listener's volume, 0..1, whatever the loudness level or mute makes of it.
    pub fn volume(&self) -> f64 {
        self.volume
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn connection(&self) -> Connection {
        self.connection
    }

    /// The entry the player holds right now (the queue's current one while not idle).
    pub fn current_entry(&self) -> Option<EntryId> {
        self.current.as_ref().map(|c| c.entry)
    }

    /// Where the queue came from (the key of the collection), as it was given with the queue.
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    /// What comes after the running song is of something else from now on; stored with the next
    /// change of the queue.
    pub fn set_origin(&mut self, origin: Option<String>) {
        self.origin = origin;
    }

    /// How the running song comes, once that is known.
    pub fn current_path(&self) -> Option<&PlayPath> {
        self.current.as_ref()?.path.as_ref()
    }

    /// The last reported or jumped-to position in seconds.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// The position to draw now: between reports it runs on, small deviations glide.
    pub fn display_position(&self, now: f64) -> f64 {
        self.clock.position(now)
    }

    pub fn duration(&self) -> Option<f64> {
        self.duration
    }

    /// Whether the play button shows "play" as the wish (also while loading).
    pub fn wants_play(&self) -> bool {
        match self.state {
            State::Playing | State::Buffering => true,
            State::Loading { autoplay } => autoplay,
            _ => false,
        }
    }

    /// Whether a loading indicator is due: waiting while playing is meant lasts longer than
    /// [`LOADING_THRESHOLD`].
    pub fn loading_visible(&self, now: f64) -> bool {
        self.waiting_since
            .is_some_and(|s| now - s >= LOADING_THRESHOLD)
    }

    /// Why the music has been waiting for [`SILENT_AFTER`] or longer: no network, or a server that
    /// gives no answer. `None` as soon as it sounds, stands or was given up.
    pub fn silent_line(&self, now: f64) -> Option<FailReason> {
        self.waiting_since
            .filter(|s| now - s >= SILENT_AFTER)
            .map(|_| self.line_reason())
    }

    /// When a word about the waiting is due: the indicator, then why.
    fn waiting_due(&self, now: f64) -> Option<f64> {
        let since = self.waiting_since?;
        [LOADING_THRESHOLD, SILENT_AFTER]
            .into_iter()
            .map(|wait| since + wait)
            .find(|due| *due > now)
    }

    fn save_every(&self) -> f64 {
        if self.queue.entries().len() > LONG_QUEUE {
            SAVE_LONG_EVERY
        } else {
            SAVE_EVERY
        }
    }

    /// When the next [`Intent::Tick`] is needed (monotonic), `None` when no timer runs.
    pub fn next_deadline(&self) -> Option<f64> {
        let mut due = [
            self.net.due(),
            self.run.map(|r| r.last_progress + PROGRESS_EVERY),
            self.save_due,
            self.last_save
                .filter(|_| self.state == State::Playing)
                .map(|l| l + self.save_every()),
            self.waiting_since.map(|s| s + LOADING_THRESHOLD),
            self.radio_again,
            self.try_due(),
            self.prepare_due(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        due.sort_by(f64::total_cmp);
        due.first().copied()
    }

    /// The rate the position clock runs at: 0 while standing or waiting, else the playback
    /// rate. With [`Player::display_position`] it is the anchor a screen draws from per frame.
    pub fn position_rate(&self) -> f64 {
        self.clock.rate()
    }

    /// Like [`Player::next_deadline`], but without the timers of the waiting that have passed
    /// (they are not consumed by a tick: waiting goes on), so a host that sleeps to the deadline
    /// does not wake again at once.
    pub fn next_deadline_from(&self, now: f64) -> Option<f64> {
        let mut due = [
            self.net.due(),
            self.run.map(|r| r.last_progress + PROGRESS_EVERY),
            self.save_due,
            self.last_save
                .filter(|_| self.state == State::Playing)
                .map(|l| l + self.save_every()),
            self.waiting_due(now),
            self.radio_again,
            self.try_due(),
            self.prepare_due(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        due.sort_by(f64::total_cmp);
        due.first().copied()
    }

    /// The queue as it is stored.
    pub fn saved_queue(&self, now: Now) -> Option<SavedQueue> {
        self.queue.current()?;
        Some(SavedQueue {
            queue: self.queue.clone(),
            position_secs: self.position,
            origin: self.origin.clone(),
            time: now.unix,
        })
    }

    // MARK: the one place for transitions

    /// Feeds one input and returns what the host has to do, in order.
    pub fn handle(&mut self, input: impl Into<Input>, now: Now) -> Vec<Command> {
        let mut out = Vec::new();
        match input.into() {
            Input::Intent(intent) => self.intent(*intent, now, &mut out),
            Input::Engine(event) => self.engine_event(event, now, &mut out),
        }
        self.reconcile(&mut out);
        out
    }

    fn intent(&mut self, intent: Intent, now: Now, out: &mut Vec<Command>) {
        let structural = !matches!(
            intent,
            Intent::Tick
                | Intent::NetworkChanged(_)
                | Intent::QualityChanged
                | Intent::ScrobbleFailed { .. }
                | Intent::RadioFailed { .. }
                | Intent::ExactCopyReady { .. }
                | Intent::SetVolume(_)
                | Intent::SetMuted(_)
        );
        match intent {
            Intent::PlayQueue {
                items,
                start,
                shuffle,
                album,
                start_at,
                origin,
            } => self.play_queue(items, start, shuffle, album, start_at, origin, now, out),
            Intent::Restore(saved) => self.restore(*saved, now, out),
            Intent::PlayPause => self.play_pause(now, out),
            Intent::Play => self.play(now, out),
            Intent::Pause => self.pause_now(now, out),
            Intent::Stop => self.stop(now, out),
            Intent::Next => self.next(now, out),
            Intent::Previous => self.previous(now, out),
            Intent::Seek(s) => self.seek(s, now, out),
            Intent::SetRepeat(r) => {
                self.queue.set_repeat(r);
                if r == Repeat::All {
                    self.drop_similar();
                }
            }
            Intent::SetShuffle(on) => {
                self.queue.set_shuffle(on, &mut self.rng);
                self.apply_gain(out);
            }
            Intent::PlayNext(items) => {
                let was_empty = self.queue.is_empty();
                self.queue.play_next(&items);
                self.started_by_edit(was_empty, now, out);
            }
            Intent::AddToEnd(items) => {
                let was_empty = self.queue.is_empty();
                self.queue.add_to_end(&items);
                self.started_by_edit(was_empty, now, out);
            }
            Intent::Remove(id) => {
                self.queue.remove(id);
            }
            Intent::MoveEntry { id, to } => self.queue.move_entry(id, to),
            Intent::ClearUpcoming => {
                self.queue.clear_upcoming();
                // Whoever empties the list wants no more of the library after this song.
                if self.draws_from_the_library() {
                    self.origin = None;
                    // Nor what is on its way already.
                    self.radio_for = None;
                }
            }
            Intent::PutBack(taken) => {
                for taken in taken.into_iter().rev() {
                    match taken {
                        TakenOut::One(removed) => self.queue.reinsert(removed),
                        TakenOut::Upcoming(cleared) => self.queue.put_back(cleared),
                    }
                }
            }
            Intent::JumpTo(id) => self.jump_to(id, now, out),
            Intent::GoOnHere { entry, at, play } => {
                self.end_run(false, out);
                if let Some(entry) = entry {
                    self.queue.jump_to(entry);
                }
                self.failures = 0;
                self.skips = 0;
                self.failed_preload.clear();
                let at = if at.is_finite() { at.max(0.0) } else { 0.0 };
                self.begin(at, play, now, out);
            }
            Intent::Clear => self.clear(out),
            Intent::SetVolume(v) => {
                self.volume = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.apply_gain(out);
                self.emit_progress(now, out);
            }
            Intent::SetMuted(m) => {
                self.muted = m;
                self.apply_gain(out);
                self.emit_progress(now, out);
            }
            Intent::SetSettings(s) => {
                let radio_ends = self.settings.radio && !s.radio;
                self.settings = s;
                if radio_ends {
                    self.drop_similar();
                }
                self.apply_gain(out);
            }
            Intent::NetworkChanged(c) => {
                if self.goes_on_with(c, now) {
                    self.net.settle(c);
                    self.apply_connection(c, out);
                    if self.outage.is_some() {
                        self.try_on_new_line(now, out);
                    } else {
                        self.play(now, out);
                    }
                } else if let Some(held) = self.net.report(c, now.mono) {
                    self.apply_connection(held, out);
                }
            }
            Intent::QualityChanged => self.drop_prepared(out),
            Intent::Tick => self.tick(now, out),
            Intent::InterruptionBegan => {
                self.resume_after_interruption = self.wants_play();
                self.pause_now(now, out);
            }
            Intent::InterruptionEnded { should_resume } => {
                if should_resume && self.resume_after_interruption {
                    if self.lost_the_line() {
                        // The call came while the song waited for its line.
                        self.play(now, out);
                    } else {
                        self.resume(now, out);
                    }
                }
                self.resume_after_interruption = false;
            }
            Intent::OutputLost => {
                // Also during a call: afterwards nothing goes on by itself, from the speaker.
                self.resume_after_interruption = false;
                self.pause_now(now, out);
            }
            Intent::UrlResolved { entry, resolution } => {
                self.url_resolved(entry, resolution, now, out)
            }
            Intent::ExactCopyReady { entry, url } => self.copy_ready(entry, url, out),
            Intent::RadioSuggestions { entry, items } => {
                let current = self.current.as_ref().map(|c| c.entry);
                if current == Some(entry) && self.radio_for == Some(entry) {
                    if self.draws_from_the_library() {
                        let fresh = radio::selection(&items, &self.queue, items.len());
                        self.queue.add_to_end(&fresh);
                    } else if self.settings.radio && self.queue.repeat() == Repeat::Off {
                        let fresh = radio::selection(&items, &self.queue, radio::DEFAULT_COUNT);
                        self.queue.add_by_itself(&fresh);
                    }
                }
            }
            Intent::RadioFailed { entry } => {
                if self.radio_for == Some(entry) && self.draws_from_the_library() {
                    self.radio_again = Some(now.mono + RADIO_AGAIN);
                }
            }
            Intent::ScrobbleFailed { item, started } => {
                out.push(Command::StorePending { item, started });
            }
            Intent::ServerUnreachable { entry, on_device } => {
                if self.current.as_ref().is_some_and(|c| c.entry == entry) {
                    self.on_unreachable(&on_device, now, out);
                }
            }
            Intent::PlayConverted { entry, path } => {
                if self.current.as_ref().is_some_and(|c| c.entry == entry) {
                    self.on_undecodable(*path, now, out);
                }
            }
        }
        if structural {
            self.dirty(now);
        }
    }

    fn engine_event(&mut self, event: AudioEvent, now: Now, out: &mut Vec<Command>) {
        match event {
            AudioEvent::Loaded { duration } => self.on_loaded(duration, out),
            AudioEvent::Playing => self.on_playing(now, out),
            // Pause and play in quick succession: this answers the pause, the music runs again.
            AudioEvent::Paused
                if matches!(self.state, State::Playing | State::Buffering)
                    && self
                        .pause_sent
                        .is_some_and(|at| now.mono - at < PAUSE_ANSWER) => {}
            AudioEvent::Paused => {
                if let Some(c) = self.current.as_mut() {
                    c.engine_playing = false;
                }
                if matches!(self.state, State::Playing | State::Buffering) {
                    // The engine stood by itself (the system paused it): follow it.
                    self.state = State::Paused;
                    self.waiting_since = None;
                    self.clock.stop(now.mono);
                    self.emit_progress(now, out);
                    self.try_swap(out);
                }
            }
            AudioEvent::Buffering => {
                if self.state == State::Playing {
                    self.state = State::Buffering;
                    self.waiting_since = Some(now.mono);
                    self.clock.stop(now.mono);
                }
            }
            AudioEvent::Position(p) => self.on_position(p, now, out),
            AudioEvent::ItemEnded => self.on_item_ended(now, out),
            AudioEvent::AdvancedToPreloaded => self.on_advanced(now, out),
            // A host that knows what is on the device sends `Intent::ServerUnreachable` instead.
            AudioEvent::Failed(FailKind::Unreachable) => self.on_unreachable(&[], now, out),
            AudioEvent::Failed(kind) => self.on_failed(kind, now, out),
            AudioEvent::PreloadFailed(kind) => self.preload_failed(kind, now),
        }
        if !matches!(event, AudioEvent::Position(_) | AudioEvent::Buffering) {
            self.dirty(now);
        }
    }

    // MARK: starting items

    #[allow(clippy::too_many_arguments)]
    fn play_queue(
        &mut self,
        items: Vec<QueueItem>,
        start: Option<usize>,
        shuffle: bool,
        album: bool,
        start_at: Option<f64>,
        origin: Option<String>,
        now: Now,
        out: &mut Vec<Command>,
    ) {
        if items.is_empty() {
            return;
        }
        self.end_run(false, out);
        self.queue.set(&items, start, shuffle, &mut self.rng);
        self.album_order = album;
        self.origin = origin;
        self.sounded = false;
        self.failures = 0;
        self.skips = 0;
        self.failed_preload.clear();
        self.radio_for = None;
        let at = start_at
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(0.0);
        self.begin(at, true, now, out);
    }

    fn restore(&mut self, saved: SavedQueue, now: Now, out: &mut Vec<Command>) {
        if !saved.is_restorable() || !self.queue.is_empty() {
            return;
        }
        let at = saved.resume_at();
        self.queue = saved.queue;
        // An album stays an album over a restart: its songs keep their level towards each other.
        self.album_order = saved
            .origin
            .as_deref()
            .is_some_and(|o| o.starts_with("album:"));
        self.origin = saved.origin;
        self.failures = 0;
        self.skips = 0;
        self.failed_preload.clear();
        self.radio_for = None;
        self.begin(at, false, now, out);
    }

    /// Makes the queue's current entry the running one and asks for its address (or uses the one
    /// the preload already has). The caller has closed the run of the old one.
    fn begin(&mut self, start_at: f64, autoplay: bool, now: Now, out: &mut Vec<Command>) {
        let Some(entry) = self.queue.current().cloned() else {
            self.go_idle();
            return;
        };
        let reuse = self.preload.take().filter(|p| p.entry == entry.id);
        self.failed_preload.remove(&entry.id);
        self.run = None;
        self.outage = None;
        self.landing = None;
        self.position = start_at;
        self.duration = entry.item.duration;
        self.clock.set(start_at, 0.0, now.mono);
        self.listen = ListenTime::new();
        self.listen.jumped_to(start_at);
        self.state = State::Loading { autoplay };
        self.waiting_since = autoplay.then_some(now.mono);
        let mut cur = Current::fresh(&entry);
        match reuse.and_then(|p| p.path.map(|path| (path, p.copy))) {
            Some((path, copy)) => {
                // The next entry was prepared: the engine may take it from its buffer.
                let url = copy.clone().unwrap_or_else(|| path.url.clone());
                cur.exact = copy.is_some();
                cur.path = Some(path);
                self.current = Some(cur);
                self.push_load(url, start_at, out);
            }
            None => {
                self.current = Some(cur);
                out.push(Command::ResolveUrl {
                    entry: entry.id,
                    item: entry.item,
                    network: self.connection,
                    role: UrlRole::Current,
                });
            }
        }
    }

    fn push_load(&mut self, url: String, start_s: f64, out: &mut Vec<Command>) {
        let gain = self
            .current
            .as_ref()
            .map_or(1.0, |c| self.gain_for(&c.item));
        out.push(Command::Engine(EngineCommand::Load { url, start_s, gain }));
    }

    fn go_idle(&mut self) {
        self.outage = None;
        self.current = None;
        self.preload = None;
        self.run = None;
        self.state = State::Idle;
        self.position = 0.0;
        self.duration = None;
        self.waiting_since = None;
    }

    fn url_resolved(
        &mut self,
        entry: EntryId,
        resolution: Resolution,
        now: Now,
        out: &mut Vec<Command>,
    ) {
        let awaiting = matches!(self.state, State::Loading { .. })
            && self
                .current
                .as_ref()
                .is_some_and(|c| c.entry == entry && c.path.is_none());
        if awaiting {
            match resolution {
                Resolution::Path(path) => {
                    let path = *path;
                    let start = self.position;
                    let url = path.url.clone();
                    let fetch = self.copy_wanted(&path, false);
                    if let Some(c) = self.current.as_mut() {
                        c.path = Some(path);
                    }
                    self.push_load(url.clone(), start, out);
                    if fetch {
                        out.push(Command::FetchExactCopy { entry, url });
                    }
                }
                Resolution::Unavailable => self.unavailable(now, out),
            }
            return;
        }
        if self
            .preload
            .as_ref()
            .is_some_and(|p| p.entry == entry && p.path.is_none())
        {
            match resolution {
                Resolution::Path(path) => {
                    let path = *path;
                    let url = path.url.clone();
                    let fetch = self.copy_wanted(&path, false);
                    let gain = self
                        .queue
                        .entries()
                        .iter()
                        .find(|e| e.id == entry)
                        .map_or(1.0, |e| self.gain_for(&e.item));
                    if let Some(p) = self.preload.as_mut() {
                        p.path = Some(path);
                    }
                    out.push(Command::Engine(EngineCommand::PreloadNext {
                        url: url.clone(),
                        gain,
                    }));
                    if fetch {
                        out.push(Command::FetchExactCopy { entry, url });
                    }
                }
                Resolution::Unavailable => {
                    self.preload = None;
                    self.failed_preload.insert(entry);
                }
            }
        }
        // Anything else is an answer to a question that no longer matters.
    }

    /// The running entry cannot be played. Online that stops the player (a queue full of such
    /// songs must not run through in one chain); offline it goes to the next song that is
    /// there, until the queue is walked once.
    fn unavailable(&mut self, now: Now, out: &mut Vec<Command>) {
        if !self.no_line() {
            self.fail(FailReason::Unplayable, false, now, out);
            return;
        }
        if self.outage.is_some() {
            // It played a moment ago: no walk to other songs, its line may come back.
            self.line_failed(now, out);
            return;
        }
        let wish = self.wants_play();
        self.end_run(false, out);
        if self.skips == 0 {
            self.walk_from = self.current.as_ref().map(|c| (c.entry, self.position));
        }
        // A song that is simply not on the device is no failure: the next song that is there
        // follows, however many are missing in between; the queue is walked once at most.
        self.skips += 1;
        if self.skips < self.queue.entries().len() && self.step_forward() {
            self.begin(0.0, wish, now, out);
        } else {
            self.back_to_walk_start(now);
            self.fail(FailReason::Offline, wish, now, out);
        }
    }

    /// No network: it holds, or the system has just said so (the debounce is for what hangs on the
    /// line for long, not for the reason of a failure).
    fn no_line(&self) -> bool {
        self.connection == Connection::None || self.net.candidate() == Some(Connection::None)
    }

    /// Nothing in the queue is there: the song the user wanted stands ready again, so that play goes
    /// on with it once the network is back.
    fn back_to_walk_start(&mut self, now: Now) {
        let Some((id, position)) = self.walk_from.take() else {
            return;
        };
        let Some(entry) = self.queue.jump_to(id).cloned() else {
            return;
        };
        self.position = position;
        self.duration = entry.item.duration;
        self.clock.set(position, 0.0, now.mono);
        self.current = Some(Current::fresh(&entry));
    }

    /// Moves the queue on: the next entry, or offline the next playable one.
    fn step_forward(&mut self) -> bool {
        if self.connection == Connection::None {
            self.queue.advance_to_playable(|i| i.playable).is_some()
        } else {
            self.queue.advance().is_some()
        }
    }

    /// `wish`: music should have gone on.
    fn fail(&mut self, reason: FailReason, wish: bool, now: Now, out: &mut Vec<Command>) {
        self.line_lost = (wish && self.sounded).then_some(now.unix);
        self.outage = None;
        self.end_run(false, out);
        out.push(Command::Engine(EngineCommand::Stop));
        self.preload = None;
        if let Some(c) = self.current.as_mut() {
            c.loaded = false;
            c.engine_playing = false;
            c.copy = None;
        }
        self.state = State::Failed(reason);
        self.waiting_since = None;
        self.clock.stop(now.mono);
    }

    // MARK: engine events

    fn on_loaded(&mut self, duration: Option<f64>, out: &mut Vec<Command>) {
        let State::Loading { autoplay } = self.state else {
            return;
        };
        let Some(c) = self.current.as_mut() else {
            return;
        };
        if c.path.is_none() || c.loaded {
            return;
        }
        c.loaded = true;
        if let Some(o) = self.outage.as_mut() {
            o.next = None;
        }
        if self.duration.is_none() {
            self.duration = duration.filter(|d| d.is_finite() && *d > 0.0);
        }
        if autoplay {
            out.push(Command::Engine(EngineCommand::Play));
            self.state = State::Playing;
        } else {
            self.state = State::Paused;
            self.waiting_since = None;
        }
        self.try_swap(out);
    }

    fn on_playing(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.state == (State::Loading { autoplay: true }) {
            // The engine did not announce the load first.
            self.on_loaded(None, out);
        }
        match self.state {
            State::Playing | State::Buffering => {}
            _ => return,
        }
        let Some(c) = self.current.as_mut() else {
            return;
        };
        if !c.loaded {
            return;
        }
        c.engine_playing = true;
        self.state = State::Playing;
        self.sounded = true;
        self.failures = 0;
        self.skips = 0;
        self.waiting_since = None;
        self.last_save.get_or_insert(now.mono);
        self.clock.report(self.position, 1.0, now.mono);
        self.maybe_start_run(now, out);
    }

    fn on_position(&mut self, p: f64, now: Now, out: &mut Vec<Command>) {
        if !p.is_finite() || p < 0.0 || self.current.is_none() {
            return;
        }
        if self.pausing() {
            // A speaker took the song over while it waited here, and plays it.
            self.on_playing(now, out);
        }
        let playing = match self.state {
            State::Playing => true,
            State::Buffering => false,
            // A paused display stands where the screen showed it; a late or stale engine
            // report must not move it (seeks set the clock themselves).
            _ => return,
        };
        if let Some(l) = self.landing {
            // The engine reports from before the jump for a moment after it: a stale report
            // would put a just restarted song back past RESTART_AFTER, so the next Previous
            // restarts again instead of going back (measured on the iPhone).
            if !l.accepts(p, now.mono) {
                return;
            }
            self.landing = None;
        }
        self.position = p;
        self.outage_heard(p);
        self.clock
            .report(p, if playing { 1.0 } else { 0.0 }, now.mono);
        self.listen.measure(p, playing);
        self.check_heard(out);
        self.progress_due(now, out);
    }

    fn on_item_ended(&mut self, now: Now, out: &mut Vec<Command>) {
        let playing = match self.state {
            State::Playing | State::Buffering => true,
            State::Paused => false,
            _ => return,
        };
        if self.current.is_none() {
            return;
        }
        self.failures = 0;
        self.skips = 0;
        if self.queue.repeats_current() {
            // The same song once more: for the server it ended and begins anew.
            self.end_run(true, out);
            self.outage = None;
            self.position = 0.0;
            self.clock
                .set(0.0, if playing { 1.0 } else { 0.0 }, now.mono);
            self.listen = ListenTime::new();
            self.landing = Some(Landing {
                target: 0.0,
                since: now.mono,
            });
            out.push(Command::Engine(EngineCommand::Seek(0.0)));
            if playing {
                out.push(Command::Engine(EngineCommand::Play));
            }
            self.maybe_start_run(now, out);
            return;
        }
        self.end_run(true, out);
        if self.queue.advance().is_some() {
            self.begin(0.0, playing, now, out);
        } else {
            // The queue is over: stand, the last song ready from the start.
            out.push(Command::Engine(EngineCommand::Stop));
            self.preload = None;
            if let Some(c) = self.current.as_mut() {
                c.loaded = false;
                c.engine_playing = false;
                c.copy = None;
            }
            self.position = 0.0;
            self.clock.set(0.0, 0.0, now.mono);
            self.state = State::Ended;
            self.waiting_since = None;
        }
    }

    fn on_advanced(&mut self, now: Now, out: &mut Vec<Command>) {
        if !matches!(
            self.state,
            State::Playing | State::Buffering | State::Paused
        ) {
            return;
        }
        let expected = self.preload.as_ref().is_some_and(|p| {
            p.path.is_some() && self.queue.next_entry().map(|e| e.id) == Some(p.entry)
        });
        if !expected {
            // The queue changed in the very moment of the change: the song is over, and what follows is the queue's word.
            self.on_item_ended(now, out);
            return;
        }
        self.end_run(true, out);
        let Some(p) = self.preload.take() else {
            return;
        };
        let Some(entry) = self.queue.advance().cloned() else {
            return;
        };
        self.failures = 0;
        self.skips = 0;
        self.outage = None;
        self.failed_preload.remove(&entry.id);
        self.position = 0.0;
        self.duration = entry.item.duration;
        self.listen = ListenTime::new();
        self.current = Some(Current {
            entry: entry.id,
            item: entry.item,
            path: p.path,
            loaded: true,
            engine_playing: self.state != State::Paused,
            exact: p.copy.is_some(),
            copy: None,
            slipped: false,
        });
        let playing = self.state != State::Paused;
        self.clock
            .set(0.0, if playing { 1.0 } else { 0.0 }, now.mono);
        self.apply_gain(out);
        self.maybe_start_run(now, out);
    }

    /// Whether a failure can belong to the running item.
    fn can_fail(&self) -> bool {
        matches!(
            self.state,
            State::Loading { .. } | State::Playing | State::Buffering | State::Paused
        ) && !self.pausing()
            && self.current.as_ref().is_some_and(|c| c.path.is_some())
    }

    /// The server gave no answer. A song that has begun is waited for at its place; one that has not gives
    /// way to the next song on the device.
    fn on_unreachable(&mut self, on_device: &[String], now: Now, out: &mut Vec<Command>) {
        if self.can_fail() && !self.gives_way(on_device, now, out) {
            self.line_failed(now, out);
        }
    }

    /// The line failed before the song began: the next song `on_device` plays instead, if there is one.
    fn gives_way(&mut self, on_device: &[String], now: Now, out: &mut Vec<Command>) -> bool {
        if self.position > 0.0 || self.queue.repeats_current() || self.failures + 1 >= MAX_FAILURES
        {
            return false;
        }
        let wish = self.wants_play();
        let mut ahead = self.queue.clone();
        let next = ahead.advance_to_playable(|i| on_device.contains(&i.id));
        let Some(next) = next.map(|e| e.id) else {
            return false;
        };
        self.end_run(false, out);
        self.failures += 1;
        self.queue.jump_to(next);
        self.begin(0.0, wish, now, out);
        true
    }

    /// The song goes on at its place, converted by the server.
    fn on_undecodable(&mut self, converted: PlayPath, now: Now, out: &mut Vec<Command>) {
        if !self.can_fail() {
            return;
        }
        let direct = self
            .current
            .as_ref()
            .and_then(|c| c.path.as_ref())
            .is_some_and(|p| p.kind == PlayKind::Direct);
        if !direct {
            self.on_failed(FailKind::Decode, now, out);
            return;
        }
        let wish = self.wants_play();
        self.end_run(false, out);
        self.preload = None;
        self.landing = None;
        self.clock.set(self.position, 0.0, now.mono);
        self.state = State::Loading { autoplay: wish };
        self.waiting_since = wish.then_some(now.mono);
        let url = converted.url.clone();
        if let Some(c) = self.current.as_mut() {
            c.path = Some(converted);
            c.loaded = false;
            c.engine_playing = false;
            c.exact = false;
            c.copy = None;
            c.slipped = false;
        }
        self.push_load(url, self.position, out);
    }

    fn on_failed(&mut self, kind: FailKind, now: Now, out: &mut Vec<Command>) {
        if !self.can_fail() {
            return;
        }
        let wish = self.wants_play();
        self.end_run(false, out);
        self.failures += 1;
        if self.failures < MAX_FAILURES && self.step_forward() {
            self.begin(0.0, wish, now, out);
        } else {
            self.fail(FailReason::Engine(kind), wish, now, out);
        }
    }

    // MARK: user intents

    fn play_pause(&mut self, now: Now, out: &mut Vec<Command>) {
        match self.state {
            State::Idle => {}
            State::Loading { autoplay: true } if self.pausing() => self.pause_now(now, out),
            State::Loading { autoplay } => {
                self.state = State::Loading {
                    autoplay: !autoplay,
                };
                self.waiting_since = (!autoplay).then_some(now.mono);
            }
            State::Playing | State::Buffering => self.pause_now(now, out),
            State::Paused | State::Ended | State::Failed(_) => self.play(now, out),
        }
    }

    /// Plays: resumes a pause, or loads a finished or failed song anew (play must never do
    /// nothing).
    fn play(&mut self, now: Now, out: &mut Vec<Command>) {
        match self.state {
            State::Paused | State::Loading { autoplay: false } => self.resume(now, out),
            State::Ended | State::Failed(_) => {
                self.failures = 0;
                self.skips = 0;
                self.failed_preload.clear();
                // The line was the reason, not the song: it goes on where it stood.
                let same =
                    self.queue.current().map(|e| e.id) == self.current.as_ref().map(|c| c.entry);
                let from = if same && self.lost_the_line() {
                    self.position
                } else {
                    0.0
                };
                self.begin(from, true, now, out);
            }
            State::Loading { autoplay: true } if self.pausing() => self.try_again(now, out),
            _ => {}
        }
    }

    /// Whether this report is the line that stopped music waits for.
    fn goes_on_with(&self, new: Connection, now: Now) -> bool {
        new != Connection::None
            && (self.outage_ends_with(new, now)
                || (self.lost_the_line()
                    && self
                        .line_lost
                        .is_some_and(|at| (0.0..=RESUME_ON_LINE).contains(&(now.unix - at)))))
    }

    /// The player stands because the server could not be reached, not because of the song.
    fn lost_the_line(&self) -> bool {
        matches!(
            self.state,
            State::Failed(
                FailReason::Offline | FailReason::Engine(FailKind::Network | FailKind::Unreachable)
            )
        )
    }

    fn pause_now(&mut self, now: Now, out: &mut Vec<Command>) {
        self.line_lost = None;
        match self.state {
            State::Playing | State::Buffering => {
                out.push(Command::Engine(EngineCommand::Pause));
                self.pause_sent = Some(now.mono);
                self.state = State::Paused;
                self.waiting_since = None;
                self.clock.stop(now.mono);
                self.position = self.clock.anchor();
                self.emit_progress(now, out);
                self.try_swap(out);
            }
            State::Loading { autoplay: true } if self.pausing() => self.stop_waiting(now, out),
            State::Loading { autoplay: true } => {
                self.state = State::Loading { autoplay: false };
                self.waiting_since = None;
            }
            _ => {}
        }
    }

    fn resume(&mut self, now: Now, out: &mut Vec<Command>) {
        match self.state {
            State::Paused => {
                // The screen showed the clock, not the last engine report (which can be
                // stale): continue from the shown spot and bring the engine there too.
                let shown = self.clock.position(now.mono);
                if (shown - self.position).abs() > RESUME_RESYNC {
                    out.push(Command::Engine(EngineCommand::Seek(shown)));
                    self.landing = Some(Landing {
                        target: shown,
                        since: now.mono,
                    });
                }
                self.position = shown;
                out.push(Command::Engine(EngineCommand::Play));
                self.state = State::Playing;
                self.clock.set(shown, 1.0, now.mono);
                self.emit_progress(now, out);
            }
            State::Loading { autoplay: false } => {
                self.state = State::Loading { autoplay: true };
                self.waiting_since = Some(now.mono);
            }
            _ => {}
        }
    }

    fn stop(&mut self, now: Now, out: &mut Vec<Command>) {
        if matches!(
            self.state,
            State::Playing | State::Buffering | State::Paused
        ) {
            out.push(Command::Engine(EngineCommand::Pause));
            self.pause_sent = Some(now.mono);
            self.state = State::Paused;
            self.clock.stop(now.mono);
        } else if self.pausing() {
            self.stop_waiting(now, out);
        } else if let State::Loading { .. } = self.state {
            self.state = State::Loading { autoplay: false };
        }
        self.waiting_since = None;
        self.end_run(false, out);
    }

    fn next(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.queue.next_entry().is_none() || self.current.is_none() {
            return;
        }
        self.skips = 0;
        // "Next" in a pause stays in the pause.
        let wish = self.wants_play();
        self.end_run(false, out);
        if self.queue.advance().is_some() {
            self.begin(0.0, wish, now, out);
        }
    }

    fn previous(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.current.is_none() {
            return;
        }
        // The rule judges what the listener sees: the clock runs on between engine reports, so a
        // missing or late report must not make a played song look like it just began.
        let shown = self.position.max(self.clock.position(now.mono));
        self.skips = 0;
        if shown <= RESTART_AFTER && self.queue.previous_entry().is_some() {
            let wish = self.wants_play();
            self.end_run(false, out);
            if self.queue.go_back().is_some() {
                self.begin(0.0, wish, now, out);
            }
        } else {
            self.seek(0.0, now, out);
        }
    }

    fn jump_to(&mut self, id: EntryId, now: Now, out: &mut Vec<Command>) {
        if self.current.as_ref().is_some_and(|c| c.entry == id) {
            // The running song goes on; one that ended, failed or waits for its line is played.
            if matches!(self.state, State::Ended | State::Failed(_)) || self.pausing() {
                self.play(now, out);
            }
            return;
        }
        if !self.queue.entries().iter().any(|e| e.id == id) {
            return;
        }
        self.end_run(false, out);
        if self.queue.jump_to(id).is_some() {
            self.failures = 0;
            self.skips = 0;
            self.begin(0.0, true, now, out);
        }
    }

    fn clear(&mut self, out: &mut Vec<Command>) {
        self.end_run(false, out);
        if self.current.is_some() {
            out.push(Command::Engine(EngineCommand::Stop));
        }
        self.queue.set(&[], None, false, &mut self.rng);
        self.origin = None;
        self.failed_preload.clear();
        self.radio_for = None;
        self.go_idle();
    }

    /// "Play next" or "add" on an empty queue starts playing, like the old player.
    fn started_by_edit(&mut self, was_empty: bool, now: Now, out: &mut Vec<Command>) {
        if was_empty && !self.queue.is_empty() {
            self.failures = 0;
            self.skips = 0;
            self.begin(0.0, true, now, out);
        }
    }

    fn seek(&mut self, seconds: f64, now: Now, out: &mut Vec<Command>) {
        if matches!(self.state, State::Failed(_)) && seconds.is_finite() {
            // Nothing is loaded: play starts from here, a broken song from its beginning.
            let end = self.duration.unwrap_or(seconds) - SEEK_END_MARGIN;
            let target = if self.lost_the_line() { seconds } else { 0.0 };
            self.position = target.min(end).max(0.0);
            self.clock.set(self.position, 0.0, now.mono);
            return;
        }
        if seconds.is_finite()
            && self.outage.is_some()
            && matches!(self.state, State::Loading { .. })
        {
            self.seek_in_outage(seconds, now, out);
            return;
        }
        if !seconds.is_finite()
            || !matches!(
                self.state,
                State::Playing | State::Buffering | State::Paused
            )
        {
            return;
        }
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let end = self.duration.unwrap_or(seconds) - SEEK_END_MARGIN;
        let target = seconds.min(end).max(0.0);
        self.position = target;
        if let Some(o) = self.outage.as_mut() {
            o.from = target;
        }
        let rate = if self.state == State::Playing {
            1.0
        } else {
            0.0
        };
        self.clock.set(target, rate, now.mono);
        self.listen.jumped_to(target);
        self.landing = Some(Landing {
            target,
            since: now.mono,
        });
        let applies = c.path.as_ref().is_some_and(exact_copy::applies);
        match c.copy.clone() {
            Some(file) if !c.exact => self.swap_to(file, target, out),
            _ => {
                // A jump in a streamed FLAC lands next to the place: sound and display are
                // apart until the exact copy brings the sound over.
                if target > 0.5 && applies && !c.exact {
                    c.slipped = true;
                }
                out.push(Command::Engine(EngineCommand::Seek(target)));
            }
        }
        self.emit_progress(now, out);
    }

    // MARK: exact copy

    /// Whether to fetch the exact copy for a resolved address.
    fn copy_wanted(&self, path: &PlayPath, already_exact: bool) -> bool {
        self.settings.exact_copy
            && exact_copy::should_preload(path, already_exact, self.connection, self.settings.saver)
    }

    fn copy_ready(&mut self, entry: EntryId, url: String, out: &mut Vec<Command>) {
        if let Some(c) = self.current.as_mut()
            && c.entry == entry
            && !c.exact
        {
            c.copy = Some(url);
            self.try_swap(out);
            return;
        }
        if let Some(p) = self.preload.as_mut()
            && p.entry == entry
        {
            p.copy = Some(url.clone());
            if p.path.is_some() {
                let gain = self
                    .queue
                    .entries()
                    .iter()
                    .find(|e| e.id == entry)
                    .map_or(1.0, |e| self.gain_for(&e.item));
                out.push(Command::Engine(EngineCommand::PreloadNext { url, gain }));
            }
        }
    }

    /// Swaps the running item for its exact copy where it cannot be heard (see
    /// [`exact_copy::swap`]): in a pause at once, while playing only after a slipped jump.
    fn try_swap(&mut self, out: &mut Vec<Command>) {
        if !matches!(
            self.state,
            State::Playing | State::Buffering | State::Paused
        ) {
            return;
        }
        let playing = self.state == State::Playing;
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let Some(file) = c.copy.clone() else {
            return;
        };
        if c.exact {
            c.copy = None;
            return;
        }
        match exact_copy::swap(
            self.position,
            self.duration,
            false,
            c.loaded,
            playing,
            c.slipped,
        ) {
            exact_copy::Swap::Now => {
                let at = self.position + exact_copy::lead(playing);
                self.swap_to(file, at, out);
            }
            exact_copy::Swap::Later => {}
            exact_copy::Swap::Not => c.copy = None,
        }
    }

    fn swap_to(&mut self, file: String, start: f64, out: &mut Vec<Command>) {
        let wish = self.wants_play();
        if let Some(c) = self.current.as_mut() {
            c.exact = true;
            c.copy = None;
            c.slipped = false;
            c.loaded = false;
            c.engine_playing = false;
        }
        // `load` drops what the engine had prepared.
        self.preload = None;
        self.state = State::Loading { autoplay: wish };
        self.push_load(file, start, out);
    }

    // MARK: reports and scrobbling

    fn maybe_start_run(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.run.is_some() || self.state != State::Playing {
            return;
        }
        let Some(c) = self.current.as_ref() else {
            return;
        };
        if !(c.loaded && c.engine_playing) {
            return;
        }
        let item = c.item.clone();
        self.run = Some(Run {
            started: now.unix,
            heard_sent: false,
            last_progress: now.mono,
        });
        self.listen = ListenTime::new();
        self.listen.jumped_to(self.position);
        if let Some(r) = self.report(ReportKind::Start, self.position) {
            out.push(Command::Report(r));
        }
        out.push(Command::Scrobble(Scrobble::NowPlaying {
            item,
            started: now.unix,
        }));
    }

    /// The one stop of a run, with the place before the change; a natural end counts as the
    /// full length.
    fn end_run(&mut self, until_end: bool, out: &mut Vec<Command>) {
        if self.run.take().is_none() {
            return;
        }
        let position = match (&self.current, until_end) {
            (Some(c), true) => c.item.duration.or(self.duration).unwrap_or(self.position),
            _ => self.position,
        };
        if let Some(r) = self.report(ReportKind::Stopped, position) {
            out.push(Command::Report(r));
        }
    }

    fn emit_progress(&mut self, now: Now, out: &mut Vec<Command>) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        run.last_progress = now.mono;
        if let Some(r) = self.report(ReportKind::Progress, self.position) {
            out.push(Command::Report(r));
        }
    }

    fn progress_due(&mut self, now: Now, out: &mut Vec<Command>) {
        if self
            .run
            .is_some_and(|r| now.mono - r.last_progress >= PROGRESS_EVERY)
        {
            self.emit_progress(now, out);
        }
    }

    fn report(&self, kind: ReportKind, position: f64) -> Option<Report> {
        let c = self.current.as_ref()?;
        Some(Report {
            kind,
            entry: c.entry,
            item: c.item.clone(),
            position,
            paused: !self.wants_play(),
            path_kind: c.path.as_ref().map(|p| p.kind),
            session: c.path.as_ref().and_then(|p| p.session.clone()),
            shuffled: self.queue.is_shuffled(),
            repeat: self.queue.repeat(),
            queue: self
                .queue
                .entries()
                .iter()
                .map(|e| e.item.id.clone())
                .collect(),
            index: self.queue.position(),
            volume: self.volume,
            muted: self.muted,
        })
    }

    /// Half the song or four minutes of real listening: once per run; offline it is kept.
    fn check_heard(&mut self, out: &mut Vec<Command>) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let Some(c) = self.current.as_ref() else {
            return;
        };
        if run.heard_sent
            || !scrobble::reached(self.listen.heard(), c.item.duration.or(self.duration))
        {
            return;
        }
        run.heard_sent = true;
        let item = c.item.clone();
        let started = run.started;
        out.push(if self.connection == Connection::None {
            Command::StorePending { item, started }
        } else {
            Command::Scrobble(Scrobble::Heard { item, started })
        });
    }

    // MARK: network, timers

    /// Forgets the prepared item; the reconcile after every input asks for it anew.
    fn drop_prepared(&mut self, out: &mut Vec<Command>) {
        if let Some(p) = self.preload.take()
            && p.path.is_some()
        {
            out.push(Command::Engine(EngineCommand::ClearPreload));
        }
    }

    fn apply_connection(&mut self, new: Connection, out: &mut Vec<Command>) {
        let old = self.connection;
        if old == new {
            return;
        }
        self.connection = new;
        if new != Connection::None {
            // What the old line could not prepare, the new one may.
            self.failed_preload.clear();
        }
        // The prepared item was asked for the old line: ask again for the new one.
        self.drop_prepared(out);
        if old == Connection::None {
            out.push(Command::FlushPending);
        }
        // Wi-Fi again: the exact copy of the running song can be loaded now.
        if self.settings.exact_copy
            && let Some(c) = self.current.as_ref()
            && !c.exact
            && c.copy.is_none()
            && let Some(path) = c.path.as_ref()
            && exact_copy::may_load(new, self.settings.saver)
            && exact_copy::applies(path)
        {
            out.push(Command::FetchExactCopy {
                entry: c.entry,
                url: path.url.clone(),
            });
        }
    }

    fn tick(&mut self, now: Now, out: &mut Vec<Command>) {
        if let Some(held) = self.net.check(now.mono) {
            self.apply_connection(held, out);
        }
        self.outage_tick(now, out);
        self.prepare_tick(now);
        if self.radio_again.is_some_and(|at| now.mono >= at) {
            self.radio_again = None;
            self.radio_for = None;
        }
        self.progress_due(now, out);
        let playing = self.state == State::Playing;
        let periodic = playing
            && self
                .last_save
                .is_some_and(|l| now.mono - l >= self.save_every());
        let debounced = self.save_due.is_some_and(|d| now.mono >= d);
        if debounced || periodic {
            self.save_due = None;
            self.last_save = Some(now.mono);
            if let Some(saved) = self.saved_queue(now) {
                out.push(Command::SaveQueue(Box::new(saved)));
            }
        }
    }

    fn dirty(&mut self, now: Now) {
        if self.save_due.is_none() {
            self.save_due = Some(now.mono + SAVE_DEBOUNCE);
        }
    }

    // MARK: loudness

    /// The player volume of an item: its loudness level (per album only for an album in its own
    /// order) times the user volume.
    fn gain_for(&self, item: &QueueItem) -> f32 {
        let user = if self.muted { 0.0 } else { self.volume };
        let level = if self.settings.level_loudness {
            let by_album = self.album_order && !self.queue.is_shuffled();
            loudness::volume(item.gain.as_ref(), by_album)
        } else {
            1.0
        };
        (f64::from(level) * user) as f32
    }

    fn apply_gain(&mut self, out: &mut Vec<Command>) {
        if let Some(c) = self.current.as_ref()
            && matches!(
                self.state,
                State::Playing | State::Buffering | State::Paused
            )
        {
            let gain = self.gain_for(&c.item);
            out.push(Command::Engine(EngineCommand::SetGain(gain)));
        }
    }

    // MARK: reconciling

    /// After every input: the prepared entry is the next one of the queue, and the radio tops up
    /// where the queue runs out. Both idempotent.
    fn reconcile(&mut self, out: &mut Vec<Command>) {
        self.sync_preload(out);
        self.radio_check(out);
    }

    fn sync_preload(&mut self, out: &mut Vec<Command>) {
        if matches!(self.state, State::Loading { .. }) {
            return;
        }
        let active = matches!(
            self.state,
            State::Playing | State::Buffering | State::Paused
        ) && self.current.as_ref().is_some_and(|c| c.loaded);
        let want = if active && !self.queue.repeats_current() {
            self.queue
                .next_entry()
                .filter(|e| !self.failed_preload.contains(&e.id))
                .map(|e| (e.id, e.item.clone()))
        } else {
            None
        };
        match (&self.preload, &want) {
            (Some(p), Some((id, _))) if p.entry == *id => return,
            (None, None) => return,
            _ => {}
        }
        if let Some(p) = self.preload.take()
            && p.path.is_some()
        {
            out.push(Command::Engine(EngineCommand::ClearPreload));
        }
        if let Some((entry, item)) = want {
            self.preload = Some(Preload {
                entry,
                path: None,
                copy: None,
            });
            out.push(Command::ResolveUrl {
                entry,
                item,
                network: self.connection,
                role: UrlRole::Preload,
            });
        }
    }

    /// The queue is "shuffle everything" and goes on as long as the library has songs.
    fn draws_from_the_library(&self) -> bool {
        self.origin.as_deref() == Some(radio::WHOLE_LIBRARY)
    }

    /// Repeat or "autoplay off" chosen after similar songs were added: nobody wants them any more. The one that plays
    /// goes on to its end. When the end is open again later, the radio asks anew.
    fn drop_similar(&mut self) {
        self.queue.drop_upcoming_by_itself();
        self.radio_for = None;
    }

    fn radio_check(&mut self, out: &mut Vec<Command>) {
        if !(self.settings.radio || self.draws_from_the_library())
            || self.connection == Connection::None
            || matches!(self.state, State::Idle | State::Ended | State::Failed(_))
        {
            return;
        }
        let Some(c) = self.current.as_ref() else {
            return;
        };
        if self.radio_for == Some(c.entry) || !radio::needs_refill(&self.queue, true) {
            return;
        }
        self.radio_for = Some(c.entry);
        self.radio_again = None;
        out.push(Command::RequestRadio {
            entry: c.entry,
            seed: c.item.clone(),
            count: RADIO_REQUEST,
        });
    }
}
