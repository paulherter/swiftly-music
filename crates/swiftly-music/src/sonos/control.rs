//! **Playback on a Sonos group as one state machine** (`Sonossteuerung` and the glue of
//! `Sonosmodell`). No IO and no clock of its own: the host feeds [`Event`]s, carries out the
//! [`Command::Send`]s (SOAP calls, see [`super::client::drive`]) and answers each with an
//! [`Event::Answer`]; what the app must hear comes out as [`Command::Tell`].
//!
//! * **Every playback command goes to the coordinator** of the group and nowhere else. The
//!   machine holds the coordinator; a coordinator change is its own job ([`Event::Delegate`]).
//! * **One call at a time**, in the order the events came: the machine works like the actor per
//!   speaker of the old app. A poll that arrives while something is going on is dropped, and one
//!   second after a command it is too ([`QUIET_AFTER_COMMAND`]): its answer would not know the
//!   command yet.
//! * **The queue lies in the Sonos queue**, at most [`MAX_QUEUE`] songs around the running one,
//!   and the speaker plays it through by itself, also when the phone sleeps. Our queue stays the
//!   source: what changes here is matched behind the running song ([`Event::Follow`]), and a poll
//!   reads back through the track number where the speaker stands.
//! * **Fallback** if the speaker refuses the queue: single addresses, the running song and the
//!   next one (`SetNextAVTransportURI`). The phone is then needed for every further song.

use std::collections::VecDeque;

use swiftly_queue::queue::{EntryId, Repeat};

use super::calls;
use super::rules::{
    BATCH, MAX_QUEUE, Reconcile, Sent, SonosQueue, Status, Verdict, verdict_queue, verdict_single,
    window_range,
};
use super::soap::{Reply, Request, SonosError};
use super::topology::Speaker;
use super::watch::StartWatch;

/// Names one call that was sent, so its answer finds its way back.
pub type Token = u64;

/// How many polls in a row may fail before the speaker counts as gone.
pub const PATIENCE: u32 = 3;

/// How many polls in a row must see something else playing before we let go (a transition must
/// not count).
pub const FOREIGN_POLLS: u32 = 2;

/// After a command, polls that began earlier do not count for this long (seconds).
pub const QUIET_AFTER_COMMAND: f64 = 1.0;

/// A song, ready for the speaker: the entry in our queue, the address at the server and the
/// metadata (`Sonosspur`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The entry in our queue.
    pub entry: EntryId,
    /// The address the speaker fetches the audio from.
    pub url: String,
    /// DIDL-Lite for it ([`super::rules::didl`]).
    pub didl: String,
}

/// What lies on the speaker and what we know about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Attached, nothing sent yet (or forgotten).
    Empty,
    /// The queue lies in the Sonos queue.
    Queue(SonosQueue),
    /// Fallback: the running and the next song as single addresses.
    Single(Sent),
}

/// The coordinator we send to and what lies there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The coordinator of the group; the only speaker a playback command goes to.
    pub coordinator: Speaker,
    /// What lies there.
    pub mode: Mode,
}

/// **Taking over**: the songs into the Sonos queue, start at `at`, at the position, and play if
/// wanted.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    /// The coordinator of the group that takes the music.
    pub coordinator: Speaker,
    /// The songs; at most [`MAX_QUEUE`], see [`Take::new`].
    pub tracks: Vec<Track>,
    /// The running one among them.
    pub at: usize,
    /// Seconds into it.
    pub position: f64,
    /// Whether it plays (else it stands ready paused).
    pub play: bool,
    /// The repeat mode of our queue.
    pub repeat: Repeat,
    single: bool,
    next: Option<Track>,
}

impl Take {
    /// A hand-over of a whole queue: **the window of 200 around `at` is cut here**, so the Sonos
    /// queue can never get more.
    pub fn new(
        coordinator: Speaker,
        tracks: &[Track],
        at: usize,
        position: f64,
        play: bool,
        repeat: Repeat,
    ) -> Self {
        let (tracks, at) = match window_range(tracks.len(), at) {
            Some((range, at)) => (tracks[range].to_vec(), at),
            None => (Vec::new(), 0),
        };
        let next = match repeat {
            Repeat::One => tracks.get(at).cloned(),
            _ => tracks.get(at + 1).cloned().or_else(|| {
                (repeat == Repeat::All && tracks.len() > 1)
                    .then(|| tracks.first().cloned())
                    .flatten()
            }),
        };
        Self {
            coordinator,
            tracks,
            at,
            position,
            play,
            repeat,
            single: false,
            next,
        }
    }

    /// Loads one song as a single address (the fallback path, `laden`), with the next one behind.
    pub fn load(
        coordinator: Speaker,
        track: Track,
        next: Option<Track>,
        position: f64,
        play: bool,
    ) -> Self {
        Self {
            coordinator,
            tracks: vec![track],
            at: 0,
            position,
            play,
            repeat: Repeat::Off,
            single: true,
            next,
        }
    }
}

/// What the machine is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Hand the music to a group (replaces what lay on another one).
    Take(Take),
    /// Play.
    Play {
        /// Seconds, for the start timeout.
        now: f64,
    },
    /// Pause.
    Pause,
    /// Stop.
    Stop,
    /// Seek in the running song.
    Seek(f64),
    /// Go to another song of our queue; if it does not lie in the Sonos queue the answer is
    /// [`Notice::NotInQueue`] and the host takes over anew.
    Jump {
        /// The entry.
        entry: EntryId,
        /// Seconds into it.
        position: f64,
        /// Play after the jump.
        play: bool,
    },
    /// Match what comes after the running song to our queue (after a change here, or after the
    /// speaker went on). `next` is the same for the fallback.
    Follow {
        /// The entry that runs here; if the speaker has another, the jump comes first.
        current: EntryId,
        /// What comes after it in our queue, cut to the window.
        upcoming: Vec<Track>,
        /// The next song for the fallback.
        next: Option<Track>,
        /// The repeat mode.
        repeat: Repeat,
    },
    /// Time to ask the speaker (the host's timer: [`super::watch::poll_every`]).
    Poll {
        /// Seconds.
        now: f64,
    },
    /// Read where it stands and pause it, if it is our music there: back to the phone.
    HandBack,
    /// **The coordinator goes out of the group**: hand the group to `to` first, so queue and
    /// position move along.
    Delegate {
        /// The new coordinator, a member of the group.
        to: Speaker,
    },
    /// Forget what was sent, send nothing more.
    Release,
    /// The answer to a [`Command::Send`].
    Answer {
        /// Which call.
        token: Token,
        /// What came back.
        result: Result<Reply, SonosError>,
        /// Seconds.
        now: f64,
    },
}

/// Why the speaker was let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    /// Did not answer [`PATIENCE`] times.
    Gone,
    /// Something else played [`FOREIGN_POLLS`] times in a row.
    Foreign,
}

/// What the host should hear.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// The music lies on the speaker now.
    TakenOver {
        /// In the Sonos queue (else single addresses).
        with_queue: bool,
    },
    /// A command failed.
    Failed(SonosError),
    /// What a poll found.
    Polled {
        /// The status.
        status: Status,
        /// How it fits.
        verdict: Verdict,
        /// After `Same` and `Advanced`: the entry that runs now.
        entry: Option<EntryId>,
    },
    /// A jump to an entry that does not lie in the Sonos queue.
    NotInQueue(EntryId),
    /// Back on the phone: song, position, and whether it played (then it goes on here, else it
    /// stands paused).
    HandedBack {
        /// The entry that ran there.
        entry: Option<EntryId>,
        /// Seconds.
        position: f64,
        /// Whether it played.
        was_playing: bool,
    },
    /// Nothing of ours runs there: the remembered state counts and the foreign music goes on.
    NotOurs,
    /// The group has a new coordinator.
    CoordinatorChanged(Speaker),
    /// The speaker was let go.
    Lost(Loss),
    /// It does not play after [`super::watch::START_TIMEOUT`]: it cannot reach the server.
    StartFailed,
}

/// What the machine asks of the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Send this call to this speaker and answer with [`Event::Answer`].
    Send {
        /// Names the call.
        token: Token,
        /// The speaker; for a playback command always the coordinator.
        to: Speaker,
        /// The call.
        request: Request,
    },
    /// Tell the app.
    Tell(Notice),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fail {
    /// Stop the job.
    Abort,
    /// Go on.
    Ignore,
    /// While taking over: a speaker that does not know a queue goes on with single addresses.
    Fallback,
}

#[derive(Debug, Clone, PartialEq)]
enum Then {
    Nothing,
    Gather,
    Link(Mode),
    Appended(Vec<(EntryId, String)>),
    Truncated(usize),
    DroppedHead(usize),
    Repeat(Repeat),
    Current(usize),
    Next(Option<(EntryId, String)>),
    Started,
    Ended,
}

#[derive(Debug, Clone, PartialEq)]
struct Step {
    request: Request,
    fail: Fail,
    then: Then,
    /// Steps that replace this one if the speaker refuses it (a batch, then one by one).
    on_refused: Vec<Step>,
}

impl Step {
    fn new(request: Request, fail: Fail, then: Then) -> Self {
        Self {
            request,
            fail,
            then,
            on_refused: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Job {
    Take,
    Send,
    Follow,
    Jump,
    Poll,
    HandBack,
    Delegate(Speaker),
}

/// A job under way: the steps left and the one in the air.
#[derive(Debug, Clone, PartialEq)]
pub struct Busy {
    link: Link,
    job: Job,
    steps: VecDeque<Step>,
    flight: Option<(Token, Step)>,
    gathered: Vec<Reply>,
    take: Option<Take>,
    notice: Option<Notice>,
    judged: bool,
}

/// The one state of playback on Sonos.
// One value lives in the machine; the box keeps the idle states small.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Nothing is handed to Sonos.
    Idle,
    /// Attached to a coordinator, nothing under way.
    Linked(Link),
    /// A job is under way, one call at a time.
    Busy(Box<Busy>),
}

/// The machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    state: State,
    backlog: VecDeque<Event>,
    next_token: Token,
    watch: StartWatch,
    misses: u32,
    foreign_seen: u32,
    quiet_until: f64,
}

impl Default for Control {
    fn default() -> Self {
        Self::new()
    }
}

fn add_steps(items: &[Track], fail: Fail, track: bool) -> Vec<Step> {
    items
        .chunks(BATCH)
        .map(|chunk| {
            let pairs: Vec<(String, String)> = chunk
                .iter()
                .map(|t| (t.url.clone(), t.didl.clone()))
                .collect();
            let then = |t: &[Track]| {
                if track {
                    Then::Appended(t.iter().map(|t| (t.entry, t.url.clone())).collect())
                } else {
                    Then::Nothing
                }
            };
            let mut step = Step::new(calls::add_multiple(&pairs), fail, then(chunk));
            step.on_refused = chunk
                .iter()
                .map(|t| {
                    Step::new(
                        calls::add_one(&t.url, &t.didl),
                        fail,
                        then(std::slice::from_ref(t)),
                    )
                })
                .collect();
            step
        })
        .collect()
}

/// Appends `new` behind a queue of `len` entries with `current` running. **A queue never gets
/// over [`MAX_QUEUE`]**: if the new ones do not fit, played songs before the running one go from
/// the front first.
fn append_steps(len: usize, current: usize, new: &[Track]) -> Vec<Step> {
    let room = MAX_QUEUE.saturating_sub(len);
    let (drop, take) = if new.len() <= room {
        (0, new.len())
    } else {
        let d = current.min(new.len() - room);
        (d, new.len().min(room + d))
    };
    let mut steps = Vec::new();
    if drop > 0 {
        steps.push(Step::new(
            calls::remove_range(1, drop),
            Fail::Abort,
            Then::DroppedHead(drop),
        ));
    }
    steps.extend(add_steps(&new[..take], Fail::Abort, true));
    steps
}

fn tail_steps(position: f64, play: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    if position > 1.0 {
        steps.push(Step::new(
            calls::seek_time(position),
            Fail::Ignore,
            Then::Nothing,
        ));
    }
    if play {
        steps.push(Step::new(calls::play(), Fail::Abort, Then::Started));
    }
    steps
}

/// The fallback and the direct load: the running song, the next one behind, the position, play.
/// The position goes after loading, before it there is nothing to jump in and Sonos refuses.
fn single_steps(t: &Take) -> Vec<Step> {
    let Some(track) = t.tracks.get(t.at) else {
        return Vec::new();
    };
    let mut steps = vec![
        Step::new(
            calls::set_play_mode(Repeat::Off),
            Fail::Ignore,
            Then::Nothing,
        ),
        Step::new(
            calls::load(&track.url, &track.didl),
            Fail::Abort,
            Then::Link(Mode::Single(Sent::new(track.url.clone(), track.entry))),
        ),
    ];
    if let Some(n) = &t.next {
        steps.push(Step::new(
            calls::set_next(&n.url, &n.didl),
            Fail::Abort,
            Then::Next(Some((n.entry, n.url.clone()))),
        ));
    }
    steps.extend(tail_steps(t.position, t.play));
    steps
}

fn take_steps(t: &Take) -> Vec<Step> {
    if t.single {
        return single_steps(t);
    }
    let queue = SonosQueue {
        order: t.tracks.iter().map(|x| x.entry).collect(),
        urls: t.tracks.iter().map(|x| x.url.clone()).collect(),
        current: t.at,
        repeat: t.repeat,
    };
    let mut steps = vec![Step::new(
        calls::clear_queue(),
        Fail::Fallback,
        Then::Nothing,
    )];
    steps.extend(add_steps(&t.tracks, Fail::Fallback, false));
    steps.push(Step::new(
        calls::select_queue(&t.coordinator.id),
        Fail::Fallback,
        Then::Nothing,
    ));
    steps.push(Step::new(
        calls::set_play_mode(t.repeat),
        Fail::Ignore,
        Then::Nothing,
    ));
    steps.push(Step::new(
        calls::seek_track(t.at + 1),
        Fail::Fallback,
        Then::Link(Mode::Queue(queue)),
    ));
    steps.extend(tail_steps(t.position, t.play));
    steps
}

impl Control {
    /// A machine attached to nothing.
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            backlog: VecDeque::new(),
            next_token: 1,
            watch: StartWatch::new(),
            misses: 0,
            foreign_seen: 0,
            quiet_until: f64::NEG_INFINITY,
        }
    }

    /// The state.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// What lies on the coordinator and who it is, while attached.
    pub fn link(&self) -> Option<&Link> {
        match &self.state {
            State::Idle => None,
            State::Linked(l) => Some(l),
            State::Busy(b) => Some(&b.link),
        }
    }

    /// The coordinator that playback commands go to.
    pub fn coordinator(&self) -> Option<&Speaker> {
        self.link().map(|l| &l.coordinator)
    }

    /// Whether the music lies in the Sonos queue (else single addresses).
    pub fn with_queue(&self) -> bool {
        matches!(self.link().map(|l| &l.mode), Some(Mode::Queue(_)))
    }

    /// Whether a job is under way.
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Busy(_))
    }

    /// The start watch: whether it waits for the speaker to play.
    pub fn watch(&self) -> &StartWatch {
        &self.watch
    }

    /// Feeds one event and returns what to do.
    pub fn handle(&mut self, event: Event) -> Vec<Command> {
        let mut out = Vec::new();
        match event {
            Event::Answer { token, result, now } => self.answer(token, result, now, &mut out),
            Event::Release => self.release(),
            Event::Take(take) => {
                // A hand-over replaces everything; a late answer of the old one finds no token.
                self.release();
                self.begin_take(take, &mut out);
            }
            Event::Poll { now } => {
                if matches!(self.state, State::Linked(_))
                    && self.backlog.is_empty()
                    && now >= self.quiet_until
                {
                    self.begin(Event::Poll { now }, &mut out);
                }
            }
            other => self.backlog.push_back(other),
        }
        self.pump(&mut out);
        out
    }

    fn release(&mut self) {
        self.state = State::Idle;
        self.backlog.clear();
        self.watch.end();
        self.misses = 0;
        self.foreign_seen = 0;
    }

    fn pump(&mut self, out: &mut Vec<Command>) {
        while !matches!(self.state, State::Busy(_)) {
            let Some(event) = self.backlog.pop_front() else {
                break;
            };
            self.begin(event, out);
        }
    }

    fn begin_take(&mut self, take: Take, out: &mut Vec<Command>) {
        if take.tracks.get(take.at).is_none() {
            return;
        }
        let steps = take_steps(&take);
        let link = Link {
            coordinator: take.coordinator.clone(),
            mode: Mode::Empty,
        };
        self.start(link, Job::Take, steps, Some(take), 0.0, out);
    }

    /// Starts the work of one event on the linked coordinator.
    fn begin(&mut self, event: Event, out: &mut Vec<Command>) {
        let State::Linked(link) = std::mem::replace(&mut self.state, State::Idle) else {
            // Nothing attached: there is nothing to send to.
            return;
        };
        let (job, steps) = match (event, &link.mode) {
            // The start watch begins when the answer to `Play` comes.
            (Event::Play { .. }, _) => (
                Job::Send,
                vec![Step::new(calls::play(), Fail::Abort, Then::Started)],
            ),
            (Event::Pause, _) => (
                Job::Send,
                vec![Step::new(calls::pause(), Fail::Abort, Then::Ended)],
            ),
            (Event::Stop, _) => (
                Job::Send,
                vec![Step::new(calls::stop(), Fail::Abort, Then::Ended)],
            ),
            (Event::Seek(s), _) => (
                Job::Send,
                vec![Step::new(calls::seek_time(s), Fail::Abort, Then::Nothing)],
            ),
            (
                Event::Jump {
                    entry,
                    position,
                    play,
                },
                Mode::Queue(q),
            ) => match q.order.iter().position(|e| *e == entry) {
                Some(i) => {
                    let mut steps = vec![Step::new(
                        calls::seek_track(i + 1),
                        Fail::Abort,
                        Then::Current(i),
                    )];
                    steps.extend(tail_steps(position, play));
                    (Job::Jump, steps)
                }
                None => {
                    out.push(Command::Tell(Notice::NotInQueue(entry)));
                    self.state = State::Linked(link);
                    return;
                }
            },
            (Event::Jump { entry, .. }, _) => {
                out.push(Command::Tell(Notice::NotInQueue(entry)));
                self.state = State::Linked(link);
                return;
            }
            (
                Event::Follow {
                    current,
                    upcoming,
                    repeat,
                    ..
                },
                Mode::Queue(q),
            ) => {
                // The speaker runs another song than we think: the jump comes first.
                let steps = if q.entry() == Some(current) {
                    follow_steps(q, &upcoming, repeat)
                } else {
                    Vec::new()
                };
                (Job::Follow, steps)
            }
            (Event::Follow { next, .. }, Mode::Single(sent)) => {
                let wanted = next.as_ref().map(|n| (n.entry, n.url.clone()));
                let have = sent.next_entry.zip(sent.next_url.clone());
                let steps = if wanted == have {
                    Vec::new()
                } else {
                    let (url, didl) = next.as_ref().map_or((String::new(), String::new()), |n| {
                        (n.url.clone(), n.didl.clone())
                    });
                    vec![Step::new(
                        calls::set_next(&url, &didl),
                        Fail::Abort,
                        Then::Next(wanted),
                    )]
                };
                (Job::Follow, steps)
            }
            (Event::Follow { .. }, Mode::Empty) => (Job::Follow, Vec::new()),
            (Event::Poll { .. }, _) => (Job::Poll, status_steps()),
            (Event::HandBack, _) => (Job::HandBack, status_steps()),
            (Event::Delegate { to }, _) => (
                Job::Delegate(to.clone()),
                vec![Step::new(
                    calls::delegate(&to.id),
                    Fail::Abort,
                    Then::Nothing,
                )],
            ),
            // Handled before `begin` or answers: nothing to do here.
            (Event::Take(_) | Event::Release | Event::Answer { .. }, _) => {
                self.state = State::Linked(link);
                return;
            }
        };
        self.start(link, job, steps, None, 0.0, out);
    }

    fn start(
        &mut self,
        link: Link,
        job: Job,
        steps: Vec<Step>,
        take: Option<Take>,
        now: f64,
        out: &mut Vec<Command>,
    ) {
        if matches!(job, Job::Take) {
            self.misses = 0;
            self.foreign_seen = 0;
            self.watch.end();
        }
        let busy = Busy {
            link,
            job,
            steps: steps.into(),
            flight: None,
            gathered: Vec::new(),
            take,
            notice: None,
            judged: false,
        };
        self.advance(busy, now, out);
    }

    fn answer(
        &mut self,
        token: Token,
        result: Result<Reply, SonosError>,
        now: f64,
        out: &mut Vec<Command>,
    ) {
        let State::Busy(busy) = &self.state else {
            return;
        };
        if busy.flight.as_ref().map(|f| f.0) != Some(token) {
            return;
        }
        let State::Busy(mut busy) = std::mem::replace(&mut self.state, State::Idle) else {
            return;
        };
        let Some((_, step)) = busy.flight.take() else {
            return;
        };
        match result {
            Ok(reply) => self.apply(&mut busy, step.then, reply, now),
            Err(error) => {
                if !self.failed(&mut busy, step, error, now, out) {
                    return;
                }
            }
        }
        self.advance(*busy, now, out);
    }

    /// Handles a failed call; `true` if the job goes on.
    fn failed(
        &mut self,
        busy: &mut Busy,
        step: Step,
        error: SonosError,
        now: f64,
        out: &mut Vec<Command>,
    ) -> bool {
        if !step.on_refused.is_empty() && matches!(error, SonosError::Refused { .. }) {
            for s in step.on_refused.into_iter().rev() {
                busy.steps.push_front(s);
            }
            return true;
        }
        if step.fail == Fail::Ignore {
            return true;
        }
        if step.fail == Fail::Fallback
            && error.queue_unsupported()
            && let Some(take) = busy.take.as_mut()
        {
            take.single = true;
            busy.steps = single_steps(take).into();
            busy.link.mode = Mode::Empty;
            return true;
        }
        match busy.job {
            Job::Poll | Job::HandBack => {
                self.misses += 1;
                if self.misses >= PATIENCE && busy.job == Job::Poll {
                    self.release();
                    out.push(Command::Tell(Notice::Lost(Loss::Gone)));
                } else {
                    self.state = State::Linked(busy.link.clone());
                    if busy.job == Job::HandBack {
                        out.push(Command::Tell(Notice::Failed(error)));
                    }
                }
            }
            Job::Take => {
                self.release();
                out.push(Command::Tell(Notice::Failed(error)));
            }
            _ => {
                self.quiet_until = now + QUIET_AFTER_COMMAND;
                self.state = State::Linked(busy.link.clone());
                out.push(Command::Tell(Notice::Failed(error)));
            }
        }
        false
    }

    fn apply(&mut self, busy: &mut Busy, then: Then, reply: Reply, now: f64) {
        let queue = match &mut busy.link.mode {
            Mode::Queue(q) => Some(q),
            _ => None,
        };
        match then {
            Then::Nothing => {}
            Then::Gather => busy.gathered.push(reply),
            Then::Link(mode) => busy.link.mode = mode,
            Then::Appended(items) => {
                if let Some(q) = queue {
                    for (entry, url) in items {
                        q.order.push(entry);
                        q.urls.push(url);
                    }
                }
            }
            Then::Truncated(n) => {
                if let Some(q) = queue {
                    q.order.truncate(q.order.len().saturating_sub(n));
                    q.urls.truncate(q.urls.len().saturating_sub(n));
                }
            }
            Then::DroppedHead(n) => {
                if let Some(q) = queue {
                    let n = n.min(q.order.len());
                    q.order.drain(..n);
                    q.urls.drain(..n);
                    q.current = q.current.saturating_sub(n);
                }
            }
            Then::Repeat(r) => {
                if let Some(q) = queue {
                    q.repeat = r;
                }
            }
            Then::Current(i) => {
                if let Some(q) = queue {
                    q.current = i;
                }
            }
            Then::Next(next) => {
                if let Mode::Single(sent) = &mut busy.link.mode {
                    sent.next_entry = next.as_ref().map(|n| n.0);
                    sent.next_url = next.map(|n| n.1);
                }
            }
            Then::Started => self.watch.started(now),
            Then::Ended => self.watch.end(),
        }
    }

    /// Sends the next step or finishes the job.
    fn advance(&mut self, mut busy: Busy, now: f64, out: &mut Vec<Command>) {
        loop {
            if let Some(step) = busy.steps.pop_front() {
                let token = self.next_token;
                self.next_token += 1;
                out.push(Command::Send {
                    token,
                    to: busy.link.coordinator.clone(),
                    request: step.request.clone(),
                });
                busy.flight = Some((token, step));
                self.state = State::Busy(Box::new(busy));
                return;
            }
            if matches!(busy.job, Job::Poll | Job::HandBack) && !busy.judged {
                busy.judged = true;
                if !self.judge(&mut busy, now, out) {
                    return;
                }
                continue;
            }
            break;
        }
        if let Job::Delegate(to) = &busy.job {
            busy.link.coordinator = to.clone();
            out.push(Command::Tell(Notice::CoordinatorChanged(to.clone())));
        }
        if matches!(busy.job, Job::Take) {
            out.push(Command::Tell(Notice::TakenOver {
                with_queue: matches!(busy.link.mode, Mode::Queue(_)),
            }));
        }
        if let Some(notice) = busy.notice.take() {
            out.push(Command::Tell(notice));
        }
        if !matches!(busy.job, Job::Poll) {
            self.quiet_until = now + QUIET_AFTER_COMMAND;
        }
        self.state = State::Linked(busy.link);
    }

    /// Reads the three answers of a poll. `false` if the speaker was let go.
    fn judge(&mut self, busy: &mut Busy, now: f64, out: &mut Vec<Command>) -> bool {
        let [transport, position, media] = &busy.gathered[..] else {
            return true;
        };
        let status = Status::from_replies(transport, position, media);
        self.misses = 0;
        let coordinator = busy.link.coordinator.id.clone();
        let (verdict, entry) = match &mut busy.link.mode {
            Mode::Queue(q) => {
                let (verdict, index) = verdict_queue(&status, q, &coordinator);
                if let Some(i) = index {
                    q.current = i;
                }
                (verdict, index.map(|i| q.order[i]))
            }
            Mode::Single(sent) => {
                let verdict = verdict_single(&status, sent);
                match (verdict, sent.next_url.clone(), sent.next_entry) {
                    (Verdict::Advanced, Some(url), Some(next)) => {
                        *sent = Sent::new(url, next);
                        (verdict, Some(next))
                    }
                    (Verdict::Same, _, _) => (verdict, Some(sent.entry)),
                    _ => (verdict, None),
                }
            }
            Mode::Empty => (Verdict::Foreign, None),
        };
        if busy.job == Job::HandBack {
            // Read first, then pause: the position after `Pause` is the same, but the state would
            // always be "paused".
            if matches!(verdict, Verdict::Same | Verdict::Advanced) {
                busy.notice = Some(Notice::HandedBack {
                    entry,
                    position: status.position,
                    was_playing: status.running(),
                });
                if status.running() {
                    busy.steps
                        .push_back(Step::new(calls::pause(), Fail::Abort, Then::Ended));
                } else {
                    self.watch.end();
                }
            } else {
                busy.notice = Some(Notice::NotOurs);
            }
            return true;
        }
        if verdict == Verdict::Foreign {
            self.foreign_seen += 1;
            if self.foreign_seen >= FOREIGN_POLLS {
                self.release();
                out.push(Command::Tell(Notice::Lost(Loss::Foreign)));
                return false;
            }
        } else {
            self.foreign_seen = 0;
        }
        if self.watch.failed(&status, now) {
            out.push(Command::Tell(Notice::StartFailed));
        }
        out.push(Command::Tell(Notice::Polled {
            status,
            verdict,
            entry,
        }));
        true
    }
}

fn status_steps() -> Vec<Step> {
    vec![
        Step::new(calls::transport_info(), Fail::Abort, Then::Gather),
        Step::new(calls::position_info(), Fail::Abort, Then::Gather),
        Step::new(calls::media_info(), Fail::Abort, Then::Gather),
    ]
}

fn follow_steps(q: &SonosQueue, upcoming: &[Track], repeat: Repeat) -> Vec<Step> {
    let mut steps = Vec::new();
    // Waiting changes `current` only through answers; this is the state at the time of planning.
    if q.repeat != repeat {
        steps.push(Step::new(
            calls::set_play_mode(repeat),
            Fail::Abort,
            Then::Repeat(repeat),
        ));
    }
    let wanted: Vec<EntryId> = upcoming.iter().map(|t| t.entry).collect();
    match q.reconcile(&wanted) {
        Reconcile::Nothing => {}
        Reconcile::Append { from } => {
            steps.extend(append_steps(q.order.len(), q.current, &upcoming[from..]));
        }
        Reconcile::Replace { from, count } => {
            if count > 0 {
                steps.push(Step::new(
                    calls::remove_range(from, count),
                    Fail::Abort,
                    Then::Truncated(count),
                ));
            }
            steps.extend(append_steps(q.order.len() - count, q.current, upcoming));
        }
    }
    steps
}
