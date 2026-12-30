//! **Connect: see other devices, send music over, control it, take it back, be controlled.** One
//! state machine; no IO, no clock of its own. The host feeds [`Event`]s with the time (unix
//! seconds) into [`Connect::handle`] and carries out the returned [`Command`]s (HTTP calls, the
//! local player's intents). Ported from the app glue `Fernmodell.swift`; the parts that can be
//! tested alone live next to it ([`super::view`], [`super::devices`], [`super::order`]).
//!
//! Only with Jellyfin; Navidrome has no channel for it.
//!
//! **When to ask.** The device list only while the sheet is open (every 3 s) or while playback runs
//! over there (every 2 s, the view must follow). Jellyfin offers a way to order session changes over
//! the socket (`SessionsStart`) only to administrators; the pace works for every account. One poll
//! at a time: the pace and "try again" must not overtake each other, or the older answer
//! overwrites the newer.
//!
//! **One device plays per profile.** When music starts here, the other Swiftly devices of the profile
//! that play a song are paused ([`Event::Plays`], [`Event::Others`]). While nothing plays here and the
//! app is in front, it looks every 10 s whether another Swiftly Music plays and mirrors it; a device
//! that was let go is left alone until it stops. Mirroring by itself never sends a queue anywhere.
//!
//! **Every start goes to the chosen device.** While another device is controlled (or is being connected), an album, a song or a
//! mix started here plays there ([`Event::Start`]); this device plays again only once it is chosen itself. If the chosen device
//! refuses or does not report the song within [`START_GRACE`], the user is told and it plays here ([`Command::StartHere`]).
//!
//! **One controller at a time.** [`State`] holds at most one controlled device. While one is
//! controlled the local player is paused, and orders from outside that would pause or skip are
//! ignored (nothing plays here that they could act on); only an order that wants music *here*
//! ends the remote control first.

use swiftly_queue::item::QueueItem;
use swiftly_queue::player::Intent;
use swiftly_queue::poll_watchdog::{PollWatchdog, State as WatchdogState};

use super::action::RemoteAction;
use super::devices::{
    HandoverKind, MAX_QUEUE, SWIFTLY_PROGRAMS, active_there, choose_music, handover_kind,
    index_after_gap, others_playing, runs_elsewhere, window,
};
use super::order::{Order, Placement};
use super::session::{Session, Song};
use super::view::{AFTER_COMMAND_LAG, Change, PollMark, RemoteView, Sequence};

/// Pace of the device poll while the sheet is open (seconds).
pub const SHEET_POLL_EVERY: f64 = 3.0;

/// Pace of the poll while playback runs over there (seconds).
pub const REMOTE_POLL_EVERY: f64 = 2.0;

/// Pace of the look at the other devices while nothing plays here and the app is in front (seconds).
pub const IDLE_POLL_EVERY: f64 = 10.0;

/// After another device paused this one: so long until it has told the server what it plays (seconds).
pub const LOOK_AFTER_PAUSE: f64 = 1.5;

/// A session that reported no song but checked in this recently (seconds) may stand between two
/// songs: it is asked once more.
pub const BETWEEN_SONGS: f64 = 12.0;

/// How long to wait before that second question (seconds).
pub const ASK_AGAIN_AFTER: f64 = 1.5;

/// So long a device has to report the song that was started on it (seconds); after that it plays here.
pub const START_GRACE: f64 = 8.0;

/// The window of a queue that is read back or shown: more than goes over (500 instead of 200).
pub const TAKE_BACK_WINDOW: usize = 500;

/// Seconds `FastForward` goes ahead (as in Jellyfin Web).
pub const FORWARD_STEP: f64 = 30.0;

/// Seconds `Rewind` goes back.
pub const BACK_STEP: f64 = 10.0;

/// What the local player does right now; handed in with the events that need it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocalView {
    /// A song plays.
    pub plays: bool,
    /// The queue here.
    pub queue: Vec<Song>,
    /// Where the running song stands in it.
    pub at: Option<usize>,
    /// Seconds into the running song.
    pub position: f64,
    /// Muted.
    pub muted: bool,
}

/// Music started on this device while another one is chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    /// The queue, at most [`MAX_QUEUE`] songs.
    pub songs: Vec<Song>,
    /// The song to start with.
    pub at: usize,
    /// Seconds into it.
    pub position: f64,
    /// What comes after it is to be shuffled over there.
    pub shuffle: bool,
}

/// A start the device has not reported yet.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    number: u32,
    ids: Vec<String>,
    shuffle: bool,
    until: f64,
}

/// A controlled device with its command bookkeeping.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// How the device looks.
    pub view: RemoteView,
    commands: Sequence,
    /// Since when it is the current device: a poll that began earlier does not know it, and its
    /// answer may be older than the fresh session it was connected with.
    since: f64,
    /// The song started on it from here, until it reports it.
    pending: Option<Pending>,
}

/// A tap, waiting for the fresh session.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolving {
    device: Session,
    first: Option<Session>,
    previous: Option<Held>,
    local: LocalView,
    asked_again: bool,
    /// Nobody tapped: only what plays there is mirrored, no queue goes over.
    by_itself: bool,
    /// Started here meanwhile: it plays there instead of the queue.
    start: Option<Start>,
}

/// The queue went over; waiting for the device to take it.
#[derive(Debug, Clone, PartialEq)]
pub struct Handing {
    prepared: RemoteView,
    previous: Option<Held>,
    /// Started here meanwhile: it follows once the queue is there.
    start: Option<Start>,
}

/// Where a take-back stands.
#[derive(Debug, Clone, PartialEq)]
pub enum TakeBackStage {
    /// Asking for the fresh state over there.
    Fresh,
    /// Loading the songs of the queue.
    Loading {
        /// The ids asked for.
        ids: Vec<String>,
        /// Where the running song stands among them.
        at: usize,
        /// Position at the time the queue was read.
        position: f64,
    },
    /// The songs are here; the device is told to stop.
    Stopping {
        /// The songs.
        items: Vec<QueueItem>,
        /// Where to start among them.
        start: usize,
    },
}

/// A take-back in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeBack {
    held: Held,
    /// The device is gone: the queue is put ready here, paused, instead of "continue here".
    gone: bool,
    stage: TakeBackStage,
}

/// The one state of Connect.
// One value lives in the machine; boxing the stages would only add indirection to every access.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Nothing is controlled; the player here is the player.
    Idle,
    /// A tap on a device: its fresh session is awaited.
    Resolving(Resolving),
    /// The queue went over to a device.
    Handing(Handing),
    /// A device is controlled.
    Controlling(Held),
    /// "Continue listening here", or the device vanished.
    TakeBack(TakeBack),
}

/// A play order from outside whose songs are still being loaded.
#[derive(Debug, Clone, PartialEq)]
pub enum Inbox {
    /// Nothing waits.
    Empty,
    /// The songs of a `Play` order are being loaded.
    Loading {
        /// The ids asked for.
        ids: Vec<String>,
        /// Where to start among them.
        at: usize,
        /// Seconds into the first song.
        position: Option<f64>,
        /// How they join the queue.
        how: Placement,
    },
}

/// Why songs are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The queue of a device that is taken back (or was lost).
    TakeBack,
    /// A `Play` order from outside.
    Order,
}

/// Which request a `Remote` command is; the answer comes back as [`Event::Sent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendKind {
    /// The queue goes over.
    Handover,
    /// A button.
    Button,
    /// The device is stopped for a take-back.
    TakeBackStop,
    /// The old device is stopped after a move; the answer does not matter.
    Fire,
}

/// A notice for the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Hint {
    /// "‹Device› did not react."
    NotResponding(String),
    /// "‹Device› did not react. It plays here."
    PlaysHere(String),
    /// "‹Device› is not there any more. The music is ready here."
    GoneQueueReady(String),
    /// "The queue of ‹device› could not be loaded."
    QueueNotLoaded(String),
}

/// What happens.
// A short-lived message: it is built, handed to `handle` and dropped.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Signed in with Jellyfin: report the capabilities.
    SignedIn,
    /// Signed out: everything is off.
    SignedOut,
    /// The app was opened: look once at what the other sessions play. If one of them plays a song
    /// and nothing plays here, it is mirrored (the same as a tap on it).
    Launch {
        /// The player here.
        local: LocalView,
    },
    /// The device sheet opened or closed.
    SheetOpen(bool),
    /// The app came to the front or went to the background.
    Foreground(bool),
    /// Music started (`true`) or stopped here, by whatever way.
    Plays(bool),
    /// The answer to [`Command::FindOthers`].
    Others(Option<Vec<Session>>),
    /// The player here as it is now, handed in right before [`Event::FreshSession`]: the queue goes
    /// over from where the song stands then, not from where it stood at the tap.
    Here(LocalView),
    /// Time passes.
    Tick,
    /// The answer to [`Command::Poll`]: all sessions of the answer, unfiltered.
    Polled(Vec<Session>),
    /// A poll failed; `cancelled` for one that was abandoned (sheet closed, background): that is no
    /// miss, or every switch away mid-poll would count as "device missing".
    PollFailed {
        /// Abandoned, not failed.
        cancelled: bool,
    },
    /// A tap on a device of the list.
    Tap {
        /// The session id.
        device: String,
        /// The player here.
        local: LocalView,
    },
    /// The answer to [`Command::FetchSession`].
    FreshSession(Option<Session>),
    /// The answer to [`Command::FetchSessions`].
    FreshSessions(Option<Vec<Session>>),
    /// The answer to a [`Command::Remote`].
    Sent {
        /// Which one.
        send: SendKind,
        /// It reached the device.
        ok: bool,
    },
    /// A button over there.
    Button(RemoteAction),
    /// A tap on row `at` of the shown queue over there, which showed `track_id`
    /// ([`RemoteView::jump`]).
    Jump {
        /// The row.
        at: usize,
        /// The song the row showed.
        track_id: String,
    },
    /// "Continue listening here".
    TakeBack,
    /// Only this device lets go: nothing is asked or sent any more, the music runs on over there.
    Release,
    /// Music is started on this device while another one is (or is being) controlled: it plays there. Without such a device it comes
    /// back as [`Command::StartHere`].
    Start(Start),
    /// Music of its own starts on this device: it wins over everything that is under way, and the other device stops.
    LocalPlay,
    /// The answer to [`Command::ResolveSongs`]; `None` if loading failed.
    SongsResolved {
        /// What it was for.
        purpose: Purpose,
        /// The songs in the order of the ids, those that exist.
        items: Option<Vec<QueueItem>>,
    },
    /// An order from another device (socket).
    Incoming {
        /// The order.
        order: Order,
        /// The player here.
        local: LocalView,
    },
}

/// What the host has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `POST Sessions/Capabilities/Full`.
    ReportCapabilities,
    /// `GET Sessions`; the answer is [`Event::Polled`] or [`Event::PollFailed`].
    Poll,
    /// One fresh session after `after` seconds; the answer is [`Event::FreshSession`].
    FetchSession {
        /// Session id.
        id: String,
        /// Delay in seconds.
        after: f64,
    },
    /// `GET Sessions`, answered by [`Event::FreshSessions`].
    FetchSessions,
    /// `GET Sessions`, answered by [`Event::Others`]: which other devices of the profile play.
    FindOthers,
    /// Send a command to a session; the answer is [`Event::Sent`].
    Remote {
        /// Session id.
        session: String,
        /// The command (`RemoteAction::request` gives the wire form).
        action: RemoteAction,
        /// Which request it is.
        send: SendKind,
    },
    /// Load the songs of these ids (in this order; missing ones may be left out).
    ResolveSongs {
        /// The ids.
        ids: Vec<String>,
        /// Why.
        purpose: Purpose,
    },
    /// An intent for the local player.
    Player(Intent),
    /// Start an instant mix from this song (the model's own feature).
    StartInstantMix {
        /// The seed.
        seed: QueueItem,
    },
    /// The last [`Event::Start`] plays here after all.
    StartHere,
    /// The mirror of the other device changed (state, queue or end of control): read
    /// [`Connect::remote`].
    Mirror,
    /// Tell the user.
    Hint(Hint),
}

#[derive(Debug, Clone, PartialEq)]
struct PollInFlight {
    began: f64,
    mark: Option<(String, PollMark)>,
}

/// The Connect machine.
#[derive(Debug, Clone)]
pub struct Connect {
    own_device_id: String,
    own_user_id: String,
    signed_in: bool,
    foreground: bool,
    sheet_open: bool,
    state: State,
    inbox: Inbox,
    devices: Vec<Session>,
    watchdog: PollWatchdog,
    poll: Option<PollInFlight>,
    next_poll: f64,
    launch: Option<LocalView>,
    /// Whether music plays here; `None` until the host said so.
    plays_here: Option<bool>,
    /// The device the user let go of: it is not mirrored again by itself while it plays on.
    let_go: Option<String>,
    /// The session a queue is still on its way to although a song started here since.
    unwanted: Option<String>,
}

impl Connect {
    /// For the account and device this app runs on (the device id keeps the device from offering
    /// itself).
    pub fn new(own_device_id: &str, own_user_id: &str) -> Self {
        Self {
            own_device_id: own_device_id.to_owned(),
            own_user_id: own_user_id.to_owned(),
            signed_in: false,
            foreground: true,
            sheet_open: false,
            state: State::Idle,
            inbox: Inbox::Empty,
            devices: Vec::new(),
            watchdog: PollWatchdog::new(),
            poll: None,
            next_poll: 0.0,
            launch: None,
            plays_here: None,
            let_go: None,
            unwanted: None,
        }
    }

    /// The state.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The waiting play order.
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    /// The devices of the list, what plays first.
    pub fn devices(&self) -> &[Session] {
        &self.devices
    }

    /// Whether the list is there, still coming, or not coming.
    pub fn watchdog_state(&self) -> WatchdogState {
        self.watchdog.state()
    }

    /// The controlled device, as the sheet shows it.
    pub fn remote(&self) -> Option<&RemoteView> {
        match &self.state {
            State::Controlling(h) => Some(&h.view),
            State::TakeBack(t) => Some(&t.held.view),
            _ => None,
        }
    }

    /// The device a tap or a hand-over is on its way to.
    pub fn switching_to(&self) -> Option<&str> {
        match &self.state {
            State::Resolving(r) => Some(&r.device.device_name),
            State::Handing(h) => Some(&h.prepared.device_name),
            _ => None,
        }
    }

    /// How many devices are controlled: 0 or 1, by construction.
    pub fn controllers(&self) -> usize {
        usize::from(self.remote().is_some())
    }

    // The states are taken only if they are the wanted one; any other stays as it is.
    fn take_resolving(&mut self) -> Option<Resolving> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Resolving(r) => Some(r),
            other => {
                self.state = other;
                None
            }
        }
    }

    fn take_handing(&mut self) -> Option<Handing> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Handing(h) => Some(h),
            other => {
                self.state = other;
                None
            }
        }
    }

    fn take_controlling(&mut self) -> Option<Held> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Controlling(h) => Some(h),
            other => {
                self.state = other;
                None
            }
        }
    }

    fn take_take_back(&mut self) -> Option<TakeBack> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::TakeBack(t) => Some(t),
            other => {
                self.state = other;
                None
            }
        }
    }

    /// Whether another device is (or, during a move from one to the next, still is) controlled:
    /// then nothing plays here that a command could act on.
    pub fn is_remote_active(&self) -> bool {
        match &self.state {
            State::Controlling(_) | State::TakeBack(_) => true,
            State::Resolving(r) => r.previous.is_some(),
            State::Handing(h) => h.previous.is_some(),
            State::Idle => false,
        }
    }

    fn wants_polling(&self) -> bool {
        if !self.signed_in || !self.foreground {
            return false;
        }
        let sheet = self.sheet_open && self.watchdog.state() != WatchdogState::Disturbed;
        sheet || self.launch.is_some() || self.remote().is_some() || self.looks_around()
    }

    /// Nothing plays here and nothing is under way: another device may be mirrored by itself.
    fn looks_around(&self) -> bool {
        self.signed_in
            && self.foreground
            && self.plays_here == Some(false)
            && matches!(self.state, State::Idle)
            && self.inbox == Inbox::Empty
    }

    fn poll_every(&self) -> f64 {
        if self.remote().is_some() {
            REMOTE_POLL_EVERY
        } else if self.sheet_open {
            SHEET_POLL_EVERY
        } else {
            IDLE_POLL_EVERY
        }
    }

    /// When [`Event::Tick`] is next needed, if at all.
    pub fn next_deadline(&self) -> Option<f64> {
        (self.wants_polling() && self.poll.is_none()).then_some(self.next_poll)
    }

    /// Feeds one event at time `now` (unix seconds) and returns what the host has to do.
    pub fn handle(&mut self, event: Event, now: f64) -> Vec<Command> {
        let mut out = Vec::new();
        match event {
            Event::SignedIn => {
                self.signed_in = true;
                out.push(Command::ReportCapabilities);
            }
            Event::SignedOut => self.reset(&mut out),
            Event::Launch { local } => {
                if self.signed_in {
                    self.launch = Some(local);
                    self.next_poll = now;
                }
            }
            Event::SheetOpen(open) => {
                if open && !self.sheet_open && self.watchdog.state() == WatchdogState::Disturbed {
                    // A new look gets a new deadline.
                    self.watchdog.restart();
                }
                self.sheet_open = open;
                if open {
                    self.next_poll = now;
                }
            }
            Event::Foreground(front) => {
                self.foreground = front;
                if front {
                    self.next_poll = now;
                } else {
                    self.poll = None;
                    // Nobody looks from here on: what is found on the way back says nothing about the start.
                    if let State::Controlling(held) = &mut self.state {
                        held.pending = None;
                    }
                }
            }
            Event::Tick => {
                if self.wants_polling() && self.poll.is_none() && now >= self.next_poll {
                    let mark = match &self.state {
                        State::Controlling(h) => {
                            Some((h.view.session_id.clone(), h.view.mark(now)))
                        }
                        _ => None,
                    };
                    self.poll = Some(PollInFlight { began: now, mark });
                    out.push(Command::Poll);
                }
            }
            Event::Polled(all) => self.polled(&all, now, &mut out),
            Event::PollFailed { cancelled } => self.poll_failed(cancelled, now, &mut out),
            Event::Plays(on) => self.plays(on, now, &mut out),
            Event::Others(all) => self.others(&all.unwrap_or_default(), &mut out),
            Event::Here(local) => {
                if let State::Resolving(r) = &mut self.state {
                    r.local = local;
                }
            }
            Event::Tap { device, local } => self.tap(&device, local, false, &mut out),
            Event::FreshSession(session) => self.fresh_session(session, now, &mut out),
            Event::FreshSessions(all) => self.fresh_sessions(all, now, &mut out),
            Event::Sent { send, ok } => self.sent(send, ok, now, &mut out),
            Event::Button(action) => self.button(&action, now, &mut out),
            Event::Jump { at, track_id } => self.jump(at, &track_id, now, &mut out),
            Event::TakeBack => self.take_back(&mut out),
            Event::Release => {
                if let Some(held) = self.take_controlling() {
                    self.let_go = Some(held.view.session_id);
                    out.push(Command::Mirror);
                }
            }
            Event::Start(start) => self.start(start, now, &mut out),
            Event::LocalPlay => self.local_play(&mut out),
            Event::SongsResolved { purpose, items } => match purpose {
                Purpose::TakeBack => self.songs_for_take_back(items, &mut out),
                Purpose::Order => self.songs_for_order(items, &mut out),
            },
            Event::Incoming { order, local } => self.incoming(order, &local, now, &mut out),
        }
        out
    }

    fn reset(&mut self, out: &mut Vec<Command>) {
        let was = self.remote().is_some();
        self.signed_in = false;
        self.sheet_open = false;
        self.state = State::Idle;
        self.inbox = Inbox::Empty;
        self.launch = None;
        self.let_go = None;
        self.unwanted = None;
        self.devices.clear();
        self.watchdog = PollWatchdog::new();
        self.poll = None;
        if was {
            out.push(Command::Mirror);
        }
    }

    // ---- polling --------------------------------------------------------------------------

    fn polled(&mut self, all: &[Session], now: f64, out: &mut Vec<Command>) {
        let flight = self.poll.take();
        self.devices = choose_music(all, &self.own_device_id, &self.own_user_id);
        self.watchdog.answered();
        self.next_poll = now + self.poll_every();
        if let Some(id) = &self.let_go
            && !all.iter().any(|s| s.id == *id && s.playing())
        {
            self.let_go = None;
        }
        // At launch whatever plays; later only another Swiftly Music.
        let music: &[&str] = &SWIFTLY_PROGRAMS;
        let programs = match self.launch.take() {
            Some(local) => (!local.plays && matches!(self.state, State::Idle)).then_some(None),
            None => self.looks_around().then_some(Some(music)),
        };
        if let Some(programs) = programs
            && let Some(playing) = runs_elsewhere(
                &self.devices,
                &self.own_device_id,
                &self.own_user_id,
                programs,
                now,
            )
            && self.let_go.as_deref() != Some(playing.id.as_str())
        {
            // Music plays on another device and not here: show it.
            self.tap(&playing.id, LocalView::default(), true, out);
        }
        let began = flight.as_ref().map_or(now, |f| f.began);
        let State::Controlling(held) = &mut self.state else {
            return;
        };
        if began < held.since {
            return;
        }
        let mark = flight
            .and_then(|f| f.mark)
            .filter(|(id, _)| *id == held.view.session_id)
            .map(|(_, m)| m);
        let change = held.view.poll(&self.devices, mark, now);
        if let Some(pending) = &held.pending {
            let there = self.devices.iter().find(|s| s.id == held.view.session_id);
            let took = there.is_some_and(|s| {
                s.song
                    .as_ref()
                    .is_some_and(|song| pending.ids.contains(&song.id))
            });
            if took {
                let shuffle = pending.shuffle && there.is_some_and(|s| !s.shuffled);
                held.pending = None;
                if shuffle {
                    // Only now: sent along with the queue it would meet the old one.
                    Self::send_button(held, RemoteAction::Shuffle(true), now, out);
                }
            } else if change == Change::Gone || now >= pending.until {
                return self.start_failed(change != Change::Gone, out);
            }
        }
        match change {
            Change::Same => {}
            Change::State | Change::Queue => out.push(Command::Mirror),
            Change::Gone => self.lost(now, out),
        }
    }

    fn poll_failed(&mut self, cancelled: bool, now: f64, out: &mut Vec<Command>) {
        let flight = self.poll.take();
        self.next_poll = now + self.poll_every();
        if cancelled {
            return;
        }
        // One look at launch; a failed one is not repeated.
        self.launch = None;
        self.watchdog.failed();
        let began = flight.map_or(now, |f| f.began);
        let State::Controlling(held) = &mut self.state else {
            return;
        };
        if began < held.since {
            return;
        }
        if held.view.poll(&[], None, now) == Change::Gone {
            if held.pending.is_some() {
                self.start_failed(false, out);
            } else {
                self.lost(now, out);
            }
        }
    }

    /// The device is gone: the queue stands ready here, paused.
    fn lost(&mut self, now: f64, out: &mut Vec<Command>) {
        let Some(held) = self.take_controlling() else {
            return;
        };
        out.push(Command::Hint(Hint::GoneQueueReady(
            held.view.device_name.clone(),
        )));
        match held.view.recall(now) {
            None => out.push(Command::Mirror),
            Some(r) => {
                let (ids, at) = window(&r.ids, r.at, TAKE_BACK_WINDOW);
                out.push(Command::ResolveSongs {
                    ids: ids.clone(),
                    purpose: Purpose::TakeBack,
                });
                self.state = State::TakeBack(TakeBack {
                    held,
                    gone: true,
                    stage: TakeBackStage::Loading {
                        ids,
                        at,
                        position: r.position,
                    },
                });
            }
        }
    }

    // ---- a tap on a device ----------------------------------------------------------------

    fn tap(&mut self, device: &str, local: LocalView, by_itself: bool, out: &mut Vec<Command>) {
        if !by_itself {
            // The user's tap wins over a look the app took by itself.
            if matches!(&self.state, State::Resolving(r) if r.by_itself) {
                self.state = State::Idle;
            }
            self.let_go = None;
        }
        let previous = match &self.state {
            State::Idle => None,
            State::Controlling(h) if h.view.session_id != device => Some(h.clone()),
            // The same device again, or a handover/take-back already running: no second one.
            _ => return,
        };
        let Some(shown) = self.devices.iter().find(|d| d.id == device).cloned() else {
            return;
        };
        out.push(Command::FetchSession {
            id: shown.id.clone(),
            after: 0.0,
        });
        self.state = State::Resolving(Resolving {
            device: shown,
            first: None,
            previous,
            local,
            asked_again: false,
            by_itself,
            start: None,
        });
    }

    fn fresh_session(&mut self, answer: Option<Session>, now: f64, out: &mut Vec<Command>) {
        let Some(mut r) = self.take_resolving() else {
            return;
        };
        let session = match (answer, r.first.clone()) {
            (Some(a), _) => a,
            (None, Some(first)) => first,
            (None, None) => r.device.clone(),
        };
        if let Some(start) = r.start.take() {
            if r.by_itself && !session.playing() {
                // What was to be mirrored has stopped, and nobody chose that device.
                out.push(Command::StartHere);
                return;
            }
            if let Some(prev) = r.previous.filter(|p| p.view.session_id != session.id) {
                out.push(Self::stop_there(prev.view.session_id));
            }
            self.control(RemoteView::new(&session, now), now, out);
            self.start(start, now, out);
            return;
        }
        // **Ask what is there afresh.** The row in the sheet is up to three seconds old, an offer
        // minutes; and on it hangs whether the queue goes over and replaces what plays there. A
        // session that reports no song but checked in just now may stand between two songs: one
        // more question.
        let between = session.song.is_none()
            && session
                .last_check_in
                .is_some_and(|m| session.polled_at.unwrap_or(now) - m < BETWEEN_SONGS);
        if !r.asked_again && between {
            r.asked_again = true;
            r.first = Some(session);
            out.push(Command::FetchSession {
                id: r.device.id.clone(),
                after: ASK_AGAIN_AFTER,
            });
            self.state = State::Resolving(r);
            return;
        }
        if r.by_itself && !session.playing() {
            // It stopped meanwhile: nothing to show, and nobody asked for the queue here to go there.
            return;
        }
        let local = if r.by_itself {
            LocalView::default()
        } else {
            r.local
        };
        self.connect_to(&session, r.previous, &local, now, out);
    }

    /// Hand over or only control (`Fernmodell.verbinden`).
    fn connect_to(
        &mut self,
        s: &Session,
        previous: Option<Held>,
        local: &LocalView,
        now: f64,
        out: &mut Vec<Command>,
    ) {
        let here = previous.is_none();
        // On another device its queue counts as "here".
        let source: Option<(Vec<Song>, Vec<String>, usize, f64)> = match (&previous, local.at) {
            (None, Some(at)) => Some((
                local.queue.clone(),
                local.queue.iter().map(|x| x.id.clone()).collect(),
                at,
                local.position,
            )),
            (Some(p), _) => p.view.recall(now).map(|r| {
                let songs = if p.view.queue_songs().iter().map(|x| &x.id).eq(r.ids.iter()) {
                    p.view.queue_songs().to_vec()
                } else {
                    Vec::new()
                };
                (songs, r.ids, r.at, r.position)
            }),
            (None, None) => None,
        };
        let here_plays = if here {
            local.plays
        } else {
            previous
                .as_ref()
                .is_some_and(|p| p.view.song().is_some() && !p.view.paused())
        };
        let kind = handover_kind(here_plays, source.is_some(), active_there(s, now));

        if let (HandoverKind::Handover, Some((songs, ids, at, position))) = (kind, source) {
            let (part, start) = window(&ids, at, MAX_QUEUE);
            // The device as it will be once it has taken the queue.
            let song = songs.get(at).cloned();
            let mut faked = Session::new(&s.id, &s.device_name);
            faked.user_id.clone_from(&s.user_id);
            faked.device_id.clone_from(&s.device_id);
            faked.program.clone_from(&s.program);
            faked.takes_commands = s.takes_commands;
            faked.plays_music = s.plays_music;
            faked.song = song.clone();
            faked.position = position;
            faked.entries = (0..part.len())
                .map(|i| format!("playlistItem{i}"))
                .collect();
            faked.entry_id = Some(format!("playlistItem{start}"));
            faked.queue = part.clone();
            faked.last_check_in = Some(now);
            let mut prepared = RemoteView::new(&faked, now);
            if let Some(song) = &song {
                // Until the device reports the new song, its old answer does not count.
                prepared.expect(&song.id, now);
            }
            out.push(Command::Remote {
                session: s.id.clone(),
                action: RemoteAction::Play {
                    ids: part,
                    at: start,
                    position,
                },
                send: SendKind::Handover,
            });
            self.state = State::Handing(Handing {
                prepared,
                previous,
                start: None,
            });
            return;
        }
        self.control(RemoteView::new(s, now), now, out);
    }

    /// The device is controlled from now on. The player here ends where the other one begins.
    fn control(&mut self, view: RemoteView, now: f64, out: &mut Vec<Command>) {
        out.push(Command::Player(Intent::Pause));
        self.state = State::Controlling(Held {
            view,
            commands: Sequence::new(),
            since: now,
            pending: None,
        });
        self.next_poll = now + REMOTE_POLL_EVERY;
        out.push(Command::Mirror);
    }

    /// **Music started here plays on the chosen device.** One that is just being connected gets it as soon as it is there.
    fn start(&mut self, start: Start, now: f64, out: &mut Vec<Command>) {
        match &mut self.state {
            _ if start.at >= start.songs.len() => {}
            State::Resolving(r) => r.start = Some(start),
            State::Handing(h) => h.start = Some(start),
            State::Controlling(held) => {
                let number =
                    held.view
                        .start(&start.songs, start.at, start.position, start.shuffle, now);
                let ids: Vec<String> = start.songs.iter().map(|s| s.id.clone()).collect();
                held.pending = Some(Pending {
                    number,
                    ids: ids.clone(),
                    shuffle: start.shuffle,
                    until: now + START_GRACE,
                });
                held.commands.restart(
                    RemoteAction::Play {
                        ids,
                        at: start.at,
                        position: start.position,
                    },
                    number,
                );
                out.push(Command::Mirror);
                Self::pump(held, out);
            }
            State::Idle | State::TakeBack(_) => {
                self.local_play(out);
                out.push(Command::StartHere);
            }
        }
    }

    /// The chosen device did not take what was started on it: say so and play it here. `stop`: it may still take it, late.
    fn start_failed(&mut self, stop: bool, out: &mut Vec<Command>) {
        let Some(held) = self.take_controlling() else {
            return;
        };
        if stop {
            out.push(Self::stop_there(held.view.session_id));
        }
        out.push(Command::Hint(Hint::PlaysHere(held.view.device_name)));
        out.push(Command::Mirror);
        out.push(Command::StartHere);
    }

    fn sent(&mut self, send: SendKind, ok: bool, now: f64, out: &mut Vec<Command>) {
        match send {
            SendKind::Fire => {}
            SendKind::Handover => self.handed(ok, now, out),
            SendKind::Button => self.button_answered(ok, now, out),
            SendKind::TakeBackStop => self.stopped(ok, now, out),
        }
    }

    // ---- one device per profile -------------------------------------------------------------

    /// Music started here: the other devices of the profile are to stop. It stopped: soon look around.
    fn plays(&mut self, on: bool, now: f64, out: &mut Vec<Command>) {
        self.plays_here = Some(on);
        if !on {
            if self.launch.is_none() {
                self.next_poll = self.next_poll.max(now + LOOK_AFTER_PAUSE);
            }
            return;
        }
        if matches!(&self.state, State::Resolving(r) if r.by_itself) {
            self.state = State::Idle;
        }
        self.launch = None;
        self.let_go = None;
        if self.signed_in && matches!(self.state, State::Idle) {
            out.push(Command::FindOthers);
        }
    }

    fn others(&mut self, all: &[Session], out: &mut Vec<Command>) {
        // The music may have moved on or stopped while the server was asked.
        if self.plays_here != Some(true) || !matches!(self.state, State::Idle) {
            return;
        }
        for s in others_playing(all, &self.own_device_id, &self.own_user_id) {
            out.push(Command::Remote {
                session: s.id.clone(),
                action: RemoteAction::Pause,
                send: SendKind::Fire,
            });
        }
    }

    /// The last tap wins: whatever is still asked or fetched comes to nothing, its answer finds no state to go on from.
    fn local_play(&mut self, out: &mut Vec<Command>) {
        self.launch = None;
        let held = match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => return,
            State::Resolving(r) => r.previous,
            State::Handing(h) => {
                // The queue is on its way there: that device is stopped once it has it.
                self.unwanted = Some(h.prepared.session_id.clone());
                h.previous
            }
            State::Controlling(held) => Some(held),
            State::TakeBack(t) if t.gone || matches!(t.stage, TakeBackStage::Stopping { .. }) => {
                None
            }
            State::TakeBack(t) => Some(t.held),
        };
        if let Some(held) = held {
            out.push(Self::stop_there(held.view.session_id));
        }
        out.push(Command::Mirror);
    }

    fn stop_there(session: String) -> Command {
        Command::Remote {
            session,
            action: RemoteAction::Stop,
            send: SendKind::Fire,
        }
    }

    fn handed(&mut self, ok: bool, now: f64, out: &mut Vec<Command>) {
        if let Some(session) = self.unwanted.take() {
            // The answer to a handover that a song started here has overtaken.
            let again =
                matches!(&self.state, State::Handing(h) if h.prepared.session_id == session);
            if ok && !again {
                out.push(Self::stop_there(session));
            }
            return;
        }
        let Some(h) = self.take_handing() else {
            return;
        };
        if !ok {
            let previous = h.previous.is_some();
            let name = h.prepared.device_name.clone();
            out.push(Command::Hint(if h.start.is_some() && !previous {
                Hint::PlaysHere(name)
            } else {
                Hint::NotResponding(name)
            }));
            self.state = h.previous.map_or(State::Idle, State::Controlling);
            if let Some(start) = h.start {
                self.start(start, now, out);
            }
            return;
        }
        // From one device to the other: the first one stops.
        if let Some(prev) = &h.previous
            && prev.view.session_id != h.prepared.session_id
        {
            out.push(Command::Remote {
                session: prev.view.session_id.clone(),
                action: RemoteAction::Stop,
                send: SendKind::Fire,
            });
        }
        self.control(h.prepared, now, out);
        if let Some(start) = h.start {
            self.start(start, now, out);
        }
    }

    // ---- commands to the device -----------------------------------------------------------

    /// **A button over there**: the view follows at once, the commands go one after the other,
    /// and the poll afterwards confirms it.
    fn button(&mut self, action: &RemoteAction, now: f64, out: &mut Vec<Command>) {
        let State::Controlling(held) = &mut self.state else {
            return;
        };
        let Some(wanted) = held.view.resolve(action, now) else {
            return;
        };
        Self::send_button(held, wanted, now, out);
    }

    /// **A row of the queue over there**: the queue plays there from that row.
    fn jump(&mut self, at: usize, track_id: &str, now: f64, out: &mut Vec<Command>) {
        let State::Controlling(held) = &mut self.state else {
            return;
        };
        let Some(wanted) = held.view.jump(at, track_id) else {
            return;
        };
        Self::send_button(held, wanted, now, out);
    }

    fn send_button(held: &mut Held, wanted: RemoteAction, now: f64, out: &mut Vec<Command>) {
        let number = held.view.note(&wanted, now);
        held.commands.enqueue(wanted, number);
        out.push(Command::Mirror);
        Self::pump(held, out);
    }

    fn pump(held: &mut Held, out: &mut Vec<Command>) {
        if let Some(next) = held.commands.start_next() {
            out.push(Command::Remote {
                session: held.view.session_id.clone(),
                action: next.action,
                send: SendKind::Button,
            });
        }
    }

    fn button_answered(&mut self, ok: bool, now: f64, out: &mut Vec<Command>) {
        let State::Controlling(held) = &mut self.state else {
            return;
        };
        if let Some(done) = held.commands.finish() {
            held.view.done(done.number, now);
            if !ok
                && held
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.number == done.number)
            {
                return self.start_failed(false, out);
            }
        }
        if !ok {
            out.push(Command::Hint(Hint::NotResponding(
                held.view.device_name.clone(),
            )));
        }
        Self::pump(held, out);
        if held.commands.is_empty() {
            // After the last command look as soon as the device can have carried it out, instead
            // of waiting for the next beat.
            self.next_poll = now + AFTER_COMMAND_LAG + 0.1;
        }
    }

    // ---- taking back ----------------------------------------------------------------------

    /// **"Continue listening here"**: stop over there, continue here with the same queue from the
    /// same position. First the songs, then stop over there: the other way round, an error would
    /// leave no music anywhere.
    fn take_back(&mut self, out: &mut Vec<Command>) {
        let Some(held) = self.take_controlling() else {
            // Not controlling: nothing to take back; keep whatever was.
            return;
        };
        out.push(Command::FetchSessions);
        self.state = State::TakeBack(TakeBack {
            held,
            gone: false,
            stage: TakeBackStage::Fresh,
        });
    }

    fn fresh_sessions(&mut self, all: Option<Vec<Session>>, now: f64, out: &mut Vec<Command>) {
        let Some(mut t) = self.take_take_back() else {
            return;
        };
        if t.stage != TakeBackStage::Fresh {
            self.state = State::TakeBack(t);
            return;
        }
        // The fresh state, not the one of the last beat: an own command the device has not
        // confirmed yet keeps counting.
        if let Some(all) = &all
            && all.iter().any(|s| s.id == t.held.view.session_id)
        {
            t.held.view.poll(all, None, now);
        }
        let Some(r) = t.held.view.recall(now) else {
            // Nothing played over there: only the connection is let go.
            out.push(Command::Mirror);
            return;
        };
        let (ids, at) = window(&r.ids, r.at, TAKE_BACK_WINDOW);
        out.push(Command::ResolveSongs {
            ids: ids.clone(),
            purpose: Purpose::TakeBack,
        });
        t.stage = TakeBackStage::Loading {
            ids,
            at,
            position: r.position,
        };
        self.state = State::TakeBack(t);
    }

    fn songs_for_take_back(&mut self, items: Option<Vec<QueueItem>>, out: &mut Vec<Command>) {
        let Some(mut t) = self.take_take_back() else {
            return;
        };
        let TakeBackStage::Loading { ids, at, position } = t.stage.clone() else {
            self.state = State::TakeBack(t);
            return;
        };
        let items = items.unwrap_or_default();
        if items.is_empty() {
            if t.gone {
                // Nothing to put ready; the device is gone anyway.
                out.push(Command::Mirror);
            } else {
                out.push(Command::Hint(Hint::QueueNotLoaded(
                    t.held.view.device_name.clone(),
                )));
                self.state = State::Controlling(t.held);
            }
            return;
        }
        let found: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let start = index_after_gap(at, &ids, &found);
        if t.gone {
            self.finish_take_back(&items, start, position, false, out);
            return;
        }
        out.push(Command::Remote {
            session: t.held.view.session_id.clone(),
            action: RemoteAction::Stop,
            send: SendKind::TakeBackStop,
        });
        t.stage = TakeBackStage::Stopping { items, start };
        self.state = State::TakeBack(t);
    }

    fn stopped(&mut self, ok: bool, now: f64, out: &mut Vec<Command>) {
        let Some(t) = self.take_take_back() else {
            return;
        };
        let TakeBackStage::Stopping { items, start } = t.stage.clone() else {
            self.state = State::TakeBack(t);
            return;
        };
        // If the device is not there any more, there is nothing to stop over there.
        if !ok && self.devices.iter().any(|d| d.id == t.held.view.session_id) {
            out.push(Command::Hint(Hint::NotResponding(
                t.held.view.device_name.clone(),
            )));
            self.state = State::Controlling(t.held);
            return;
        }
        // The position now, after the stop: not before the loading.
        let position = t.held.view.position(now);
        self.finish_take_back(&items, start, position, true, out);
    }

    /// The queue goes to the local player: playing (`play`), or ready and paused.
    fn finish_take_back(
        &mut self,
        items: &[QueueItem],
        start: usize,
        position: f64,
        play: bool,
        out: &mut Vec<Command>,
    ) {
        self.state = State::Idle;
        out.push(Command::Player(Intent::PlayQueue {
            items: items.to_vec(),
            start: Some(start),
            shuffle: false,
            album: false,
            start_at: Some(position.max(0.0)),
            origin: None,
        }));
        if !play {
            out.push(Command::Player(Intent::Pause));
        }
        out.push(Command::Mirror);
    }

    // ---- what other devices want from us --------------------------------------------------

    fn incoming(&mut self, order: Order, local: &LocalView, now: f64, out: &mut Vec<Command>) {
        if let Order::Play {
            ids,
            at,
            position,
            how,
        } = order
        {
            out.push(Command::ResolveSongs {
                ids: ids.clone(),
                purpose: Purpose::Order,
            });
            self.inbox = Inbox::Loading {
                ids,
                at,
                position,
                how,
            };
            return;
        }
        // Controlling another device, nothing plays here that a command could pause or skip.
        if self.is_remote_active() {
            return;
        }
        if matches!(order, Order::Pause | Order::Stop) {
            // Perhaps the music plays on another device now.
            self.next_poll = now + LOOK_AFTER_PAUSE;
        }
        let intent = match order {
            Order::Play { .. } => return,
            Order::Pause => Intent::Pause,
            Order::Proceed => Intent::Play,
            Order::Toggle => Intent::PlayPause,
            Order::Stop => Intent::Stop,
            Order::Next => Intent::Next,
            Order::Previous => Intent::Previous,
            Order::Seek(s) => Intent::Seek(s.max(0.0)),
            // The same jumps as Jellyfin Web: 30 ahead, 10 back.
            Order::Forward => Intent::Seek((local.position + FORWARD_STEP).max(0.0)),
            Order::Back => Intent::Seek((local.position - BACK_STEP).max(0.0)),
            Order::Volume(v) => Intent::SetVolume(v.clamp(0, 100) as f64 / 100.0),
            Order::Mute(Some(on)) => Intent::SetMuted(on),
            Order::Mute(None) => Intent::SetMuted(!local.muted),
            Order::Repeat(r) => Intent::SetRepeat(r),
            Order::Shuffle(on) => Intent::SetShuffle(on),
        };
        out.push(Command::Player(intent));
    }

    /// Somebody sent us a queue ("Play on …" in Jellyfin Web).
    fn songs_for_order(&mut self, items: Option<Vec<QueueItem>>, out: &mut Vec<Command>) {
        let Inbox::Loading {
            ids,
            at,
            position,
            how,
        } = std::mem::replace(&mut self.inbox, Inbox::Empty)
        else {
            return;
        };
        let items = items.unwrap_or_default();
        if items.is_empty() {
            return;
        }
        let found: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let start = index_after_gap(at, &ids, &found);
        match how {
            Placement::Now | Placement::Shuffled | Placement::Mix => {
                // Whoever sends us something wants to hear it here, even if we control another
                // device right now.
                if !matches!(self.state, State::Idle) {
                    self.state = State::Idle;
                    out.push(Command::Mirror);
                }
                match how {
                    Placement::Mix => out.push(Command::StartInstantMix {
                        seed: items[start].clone(),
                    }),
                    Placement::Shuffled => out.push(Command::Player(Intent::PlayQueue {
                        items,
                        start: None,
                        shuffle: true,
                        album: false,
                        start_at: None,
                        origin: None,
                    })),
                    _ => out.push(Command::Player(Intent::PlayQueue {
                        items,
                        start: Some(start),
                        shuffle: false,
                        album: false,
                        start_at: position,
                        origin: None,
                    })),
                }
            }
            Placement::Next => {
                if !self.is_remote_active() {
                    out.push(Command::Player(Intent::PlayNext(items)));
                }
            }
            Placement::Last => {
                if !self.is_remote_active() {
                    out.push(Command::Player(Intent::AddToEnd(items)));
                }
            }
        }
    }
}
