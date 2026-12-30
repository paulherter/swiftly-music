//! **The state of another device as the sheet and the mini player show it** (`Fernstand`), and the
//! commands to it one after the other (`Fernbefehlsfolge`).
//!
//! Four things make it more than a copy of the last poll:
//!
//! 1. **The position runs on, from the poll, not from the report.** Jellyfin Web reports only every
//!    10 seconds, but the server counts `PositionTicks` itself in between, one per full second
//!    (`SessionInfo.StartAutomaticProgress`), without touching `LastPlaybackCheckIn`. Adding the
//!    same seconds again from the report put the display up to 10 s too far ahead and made it jump
//!    back at every real report ("hin und her springen"). The position counts as of the poll plus
//!    the fraction of the second begun (`lag_fraction`); a deviation under [`TOLERANCE`] does not
//!    reset the own calculation, and a poll that repeats the same raw position said nothing new.
//! 2. **An own command counts at once, and no poll overtakes it.** Tapping pause shows play at
//!    once. Every command gets a number; a poll may set running, position and switches again only if
//!    it **began after** the last done command and its lag ([`PollMark`]). A time limit alone did not
//!    do: with five quick taps the answer to the third came after the limit of the first and
//!    switched the button back.
//! 3. **The queue counts only if the running song stands in it** ([`Session::index`]); otherwise it
//!    is an old one and the view knows only the running song.
//! 4. **A device that briefly reports nothing does not lose its song.** Jellyfin Web reports no
//!    `NowPlayingItem` for a beat when switching and after a stop. The song then stays, paused
//!    ([`Phase::Stopped`]); play starts the queue over there anew.

use super::action::RemoteAction;
use super::session::{Session, Song};
use swiftly_queue::queue::Repeat;

/// After a done command: so long the device needs until the server knows its new state. The
/// server passes the command on over the socket, the device carries it out and reports only then.
pub const AFTER_COMMAND_LAG: f64 = 2.0;

/// At most this long after the last command it counts more than the poll, even if its answer
/// never came.
pub const PRIORITY: f64 = 8.0;

/// So often the session may be missing in a poll before it counts as gone: a single hiccup of the
/// server must not cut the connection.
pub const PATIENCE: u32 = 3;

/// The position does not run on beyond a poll for longer than this (seconds).
pub const MAX_AGE: f64 = 60.0;

/// So far a poll may deviate from the own calculation without the display jumping; the estimate
/// itself lies below.
pub const TOLERANCE: f64 = 0.75;

/// After a handover the device may still report its old song for this long (seconds).
pub const HANDOVER_GRACE: f64 = 8.0;

/// What the view says about playback. One enum instead of `paused` and `stopped` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A song runs.
    Playing,
    /// A song is paused.
    Paused,
    /// The device reports no song any more; the last one is shown, paused. `clock_running` is true
    /// for the beat in which an own command still holds against the poll: the display clock keeps
    /// running until the next poll decides.
    Stopped {
        /// Whether the display clock still advances.
        clock_running: bool,
    },
}

impl Phase {
    fn is_paused(self) -> bool {
        match self {
            Self::Playing => false,
            Self::Paused => true,
            Self::Stopped { clock_running } => !clock_running,
        }
    }

    fn is_stopped(self) -> bool {
        matches!(self, Self::Stopped { .. })
    }

    fn with_paused(self, paused: bool) -> Self {
        match self {
            Self::Stopped { .. } => Self::Stopped {
                clock_running: !paused,
            },
            _ if paused => Self::Paused,
            _ => Self::Playing,
        }
    }

    fn with_stopped(self, stopped: bool) -> Self {
        let paused = self.is_paused();
        if stopped {
            Self::Stopped {
                clock_running: !paused,
            }
        } else if paused {
            Self::Paused
        } else {
            Self::Playing
        }
    }
}

/// What a new poll changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing.
    Same,
    /// State, position or switches.
    State,
    /// Another song or another queue.
    Queue,
    /// The session is gone ([`PATIENCE`] polls in a row).
    Gone,
}

/// When a poll began: with it the view decides whether the poll can already know the last own
/// command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollMark {
    number: u32,
    /// All commands up to `number` were done and their lag is over.
    free: bool,
}

/// After a handover: this song should play over there.
#[derive(Debug, Clone, PartialEq)]
struct Expectation {
    song: String,
    until: f64,
}

/// What "continue listening here" needs: the queue, where it stands in it, and the position.
#[derive(Debug, Clone, PartialEq)]
pub struct Recall {
    /// The queue as ids.
    pub ids: Vec<String>,
    /// Where the running song stands.
    pub at: usize,
    /// Seconds into it.
    pub position: f64,
}

/// The state of another device.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteView {
    /// The session over there.
    pub session_id: String,
    /// Its name.
    pub device_name: String,
    /// Which kind of device.
    pub kind: super::session::DeviceKind,
    song: Option<Song>,
    phase: Phase,
    repeat: Repeat,
    shuffled: bool,
    ids: Vec<String>,
    index: Option<usize>,
    queue_full: Vec<Song>,
    /// The number of the last own command.
    command_number: u32,
    at_ref: f64,
    ref_time: f64,
    /// Up to which number the commands reached the server.
    done_up_to: u32,
    /// After the last done command: until then the device may still report the old state.
    rest_until: Option<f64>,
    last_command: Option<f64>,
    /// How often in a row the session was missing from a poll.
    missing: u32,
    expecting: Option<Expectation>,
    /// The last reported position, raw: if it comes again, the device said nothing new.
    reported: Option<f64>,
}

/// How far the position is beyond `PositionTicks`: the server counts only full seconds after the
/// last report; what of the second begun is already over is missing. Paused, without a report
/// time, without a song or from a server that counts exactly: nothing.
fn lag_fraction(s: &Session, now: f64) -> f64 {
    if s.paused || s.song.is_none() || s.exact_position {
        return 0.0;
    }
    let Some(report) = s.last_check_in else {
        return 0.0;
    };
    let age = s.polled_at.unwrap_or(now) - report;
    if !age.is_finite() {
        return 0.0;
    }
    age - age.floor()
}

/// **The queue that counts**: the reported one if the running song stands at its entry; otherwise
/// only the song itself. Without a song (stopped) the reported one, it came with the stop report.
fn queue_of(s: &Session) -> (Vec<String>, Option<usize>, Vec<Song>) {
    let Some(song) = &s.song else {
        return (s.queue.clone(), s.index(), s.queue_full.clone());
    };
    let index = s.index().filter(|_| !s.queue.is_empty());
    let Some(i) = index else {
        return (vec![song.id.clone()], Some(0), Vec::new());
    };
    let full_fits = s.queue_full.iter().map(|x| &x.id).eq(s.queue.iter());
    (
        s.queue.clone(),
        Some(i),
        if full_fits {
            s.queue_full.clone()
        } else {
            Vec::new()
        },
    )
}

impl RemoteView {
    /// The view of a session, as of its poll (`now` if it has no poll time).
    pub fn new(s: &Session, now: f64) -> Self {
        let (ids, index, queue_full) = queue_of(s);
        Self {
            session_id: s.id.clone(),
            device_name: s.label(),
            kind: s.kind(),
            song: s.song.clone(),
            phase: if s.paused {
                Phase::Paused
            } else {
                Phase::Playing
            },
            repeat: s.repeat,
            shuffled: s.shuffled,
            ids,
            index,
            queue_full,
            command_number: 0,
            at_ref: s.position.max(0.0) + lag_fraction(s, now),
            ref_time: s.polled_at.unwrap_or(now),
            done_up_to: 0,
            rest_until: None,
            last_command: None,
            missing: 0,
            expecting: None,
            reported: Some(s.position),
        }
    }

    /// What plays over there.
    pub fn song(&self) -> Option<&Song> {
        self.song.as_ref()
    }

    /// Phase of playback.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Paused (or shown paused after a stop).
    pub fn paused(&self) -> bool {
        self.phase.is_paused()
    }

    /// The device reports no song; the last one is shown.
    pub fn stopped(&self) -> bool {
        self.phase.is_stopped()
    }

    /// Repeat mode over there.
    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    /// Shuffled over there.
    pub fn shuffled(&self) -> bool {
        self.shuffled
    }

    /// The queue over there as ids, and where the running song stands.
    pub fn queue(&self) -> (&[String], Option<usize>) {
        (&self.ids, self.index)
    }

    /// The queue's songs, if the server sent them.
    pub fn queue_songs(&self) -> &[Song] {
        &self.queue_full
    }

    /// The number of the last own command.
    pub fn command_number(&self) -> u32 {
        self.command_number
    }

    /// Does it play over there? A song, not paused, not stopped.
    pub fn plays(&self) -> bool {
        self.song.is_some() && !self.phase.is_paused() && !self.phase.is_stopped()
    }

    /// The length of the running song.
    pub fn duration(&self) -> Option<f64> {
        self.song.as_ref().and_then(|s| s.duration)
    }

    /// The position now: carried on while it plays, never beyond the end, never negative.
    pub fn position(&self, now: f64) -> f64 {
        let mut s = self.at_ref;
        if !self.phase.is_paused() && self.song.is_some() {
            s += (now - self.ref_time).clamp(0.0, MAX_AGE);
        }
        if let Some(d) = self.duration() {
            s = s.min(d);
        }
        s.max(0.0)
    }

    fn hold(&mut self, position: f64, now: f64) {
        self.at_ref = position;
        self.ref_time = now;
    }

    // ---- polls ----------------------------------------------------------------------------

    /// Take before every poll; hand to [`poll`](Self::poll) with the answer.
    pub fn mark(&self, now: f64) -> PollMark {
        PollMark {
            number: self.command_number,
            free: self.done_up_to >= self.command_number
                && self.rest_until.is_none_or(|r| now >= r),
        }
    }

    fn own_command_holds(&self, mark: PollMark, now: f64) -> bool {
        let Some(last) = self.last_command else {
            return false;
        };
        if now >= last + PRIORITY {
            return false;
        }
        mark.number != self.command_number || !mark.free
    }

    /// **Take up a poll.** If the session is missing in it, that counts; only after [`PATIENCE`]
    /// misses is it gone. Without a `mark` the poll counts as just begun.
    pub fn poll(&mut self, sessions: &[Session], mark: Option<PollMark>, now: f64) -> Change {
        let Some(s) = sessions.iter().find(|s| s.id == self.session_id) else {
            self.missing += 1;
            return if self.missing >= PATIENCE {
                Change::Gone
            } else {
                Change::Same
            };
        };
        self.missing = 0;
        let mark = mark.unwrap_or_else(|| self.mark(now));
        self.take_up(s, mark, now)
    }

    fn take_up(&mut self, s: &Session, mark: PollMark, now: f64) -> Change {
        if let Some(e) = &self.expecting {
            // The device has not taken the queue yet and reports what ran before: that would
            // flash up in the sheet for a moment.
            if now < e.until && s.song.as_ref().map(|x| x.id.as_str()) != Some(e.song.as_str()) {
                return Change::Same;
            }
            self.expecting = None;
        }
        let before = self.clone();
        let command_holds = self.own_command_holds(mark, now);
        self.device_name = s.label();

        let Some(new_song) = &s.song else {
            // No song reported: the last one stays, paused.
            if self.song.is_some() {
                self.phase = self.phase.with_stopped(true);
                if !command_holds && !self.phase.is_paused() {
                    let here = self.position(now);
                    self.hold(here, now);
                    self.phase = self.phase.with_paused(true);
                }
            }
            return if *self == before {
                Change::Same
            } else {
                Change::State
            };
        };
        self.phase = self.phase.with_stopped(false);
        let (ids, index, queue_full) = queue_of(s);
        let song_changed =
            Some(&new_song.id) != before.song.as_ref().map(|x| &x.id) || index != before.index;
        self.song = Some(new_song.clone());
        self.ids = ids;
        self.index = index;
        if !queue_full.is_empty() || self.ids != before.ids {
            self.queue_full = queue_full;
        }

        if !command_holds {
            self.last_command = None;
            self.phase = self.phase.with_paused(s.paused);
            self.repeat = s.repeat;
            self.shuffled = s.shuffled;
        }
        if !command_holds || song_changed {
            let time = s.polled_at.unwrap_or(now);
            let new_position = s.position + lag_fraction(s, now);
            // Same song running on: only a real deviation resets the calculation. The same raw
            // position as last time means the server counted nothing (two polls in one second),
            // and under the tolerance it is noise of the estimate.
            let runs_on = !song_changed
                && !self.phase.is_paused()
                && !before.phase.is_paused()
                && !before.phase.is_stopped();
            let nothing_new = runs_on && self.reported == Some(s.position);
            let noise = runs_on && (new_position - before.position(time)).abs() < TOLERANCE;
            if !(nothing_new || noise) {
                self.at_ref = new_position;
                self.ref_time = time;
            }
            self.reported = Some(s.position);
        }
        if self.ids != before.ids || song_changed {
            return Change::Queue;
        }
        if *self == before {
            Change::Same
        } else {
            Change::State
        }
    }

    /// **After a handover**: until the device reports `song` (at most [`HANDOVER_GRACE`]), its
    /// answers count as stale.
    pub fn expect(&mut self, song: &str, now: f64) {
        self.expecting = Some(Expectation {
            song: song.to_owned(),
            until: now + HANDOVER_GRACE,
        });
    }

    // ---- own commands ---------------------------------------------------------------------

    /// **What a button over there should really mean.** A toggle becomes pause or proceed by the
    /// shown state: a toggle sent five times quickly arrives right only if none is lost. If the
    /// device reports no song any more, play starts the queue over there anew. `None`: there is
    /// nothing that could be started.
    pub fn resolve(&self, action: &RemoteAction, now: f64) -> Option<RemoteAction> {
        match action {
            RemoteAction::Toggle => {
                if self.phase.is_stopped() || self.song.is_none() {
                    return self.restart(now);
                }
                Some(if self.phase.is_paused() {
                    RemoteAction::Proceed
                } else {
                    RemoteAction::Pause
                })
            }
            RemoteAction::Proceed => {
                if self.phase.is_stopped() || self.song.is_none() {
                    return self.restart(now);
                }
                Some(RemoteAction::Proceed)
            }
            other => Some(other.clone()),
        }
    }

    /// **A tap on a row of the shown queue** (`at`, showing `track_id`): play the queue over
    /// there from that row, from its start. If the queue moved since the row was shown, the first
    /// row with the same song counts; `None` if the song is no longer in it (nothing is sent).
    /// Jellyfin has no "jump to entry" command for another session: `PlayNow` with the whole
    /// queue and a start index is what its own clients send.
    pub fn jump(&self, at: usize, track_id: &str) -> Option<RemoteAction> {
        let at = if self.ids.get(at).is_some_and(|id| id == track_id) {
            at
        } else {
            self.ids.iter().position(|id| id == track_id)?
        };
        Some(RemoteAction::Play {
            ids: self.ids.clone(),
            at,
            position: 0.0,
        })
    }

    fn restart(&self, now: f64) -> Option<RemoteAction> {
        let r = self.recall(now)?;
        Some(RemoteAction::Play {
            ids: r.ids,
            at: r.at,
            position: r.position,
        })
    }

    /// **Anticipate an own command** so the button follows at once. Returns the number with which
    /// it counts as done later.
    pub fn note(&mut self, action: &RemoteAction, now: f64) -> u32 {
        let here = self.position(now);
        self.command_number += 1;
        self.last_command = Some(now);
        self.rest_until = None;
        match action {
            RemoteAction::Pause => {
                self.hold(here, now);
                self.phase = self.phase.with_paused(true);
            }
            RemoteAction::Proceed => {
                self.hold(here, now);
                self.phase = self.phase.with_paused(false);
            }
            RemoteAction::Toggle => {
                self.hold(here, now);
                self.phase = self.phase.with_paused(!self.phase.is_paused());
            }
            RemoteAction::Seek(s) => {
                let target = match self.duration() {
                    Some(d) => s.min(d),
                    None => *s,
                };
                self.hold(target.max(0.0), now);
            }
            RemoteAction::Repeat(r) => self.repeat = *r,
            RemoteAction::Shuffle(on) => self.shuffled = *on,
            RemoteAction::Play { ids, at, position } => {
                if *ids == self.ids && *at < ids.len() && self.song.is_some() {
                    // A row of the shown queue (or the running song anew): it runs at once, from
                    // the position. Another row: until the device reports its song, its answers
                    // about the old one are stale.
                    if Some(*at) != self.index {
                        self.index = Some(*at);
                        let id = &ids[*at];
                        let full_fits = self.queue_full.iter().map(|x| &x.id).eq(self.ids.iter());
                        self.song = Some(if full_fits {
                            self.queue_full[*at].clone()
                        } else {
                            Song::new(id.clone(), "")
                        });
                        self.expect(id, now);
                    }
                    self.phase = Phase::Playing;
                    self.hold(position.max(0.0), now);
                } else if self.phase.is_stopped() && self.song.is_some() {
                    // Started anew: it runs, from the position.
                    self.phase = Phase::Playing;
                    self.hold(position.max(0.0), now);
                }
            }
            // What plays next over there only the device knows.
            RemoteAction::Stop
            | RemoteAction::Next
            | RemoteAction::Previous
            | RemoteAction::Volume(_)
            | RemoteAction::PlayNext(_)
            | RemoteAction::PlayLast(_) => {}
        }
        self.command_number
    }

    /// **Something new starts over there**: `songs` from `at`, `position` seconds into that song. The view shows it at once; until
    /// the device reports the song its answers about the old one are stale. Returns the number of the command.
    pub fn start(
        &mut self,
        songs: &[Song],
        at: usize,
        position: f64,
        shuffled: bool,
        now: f64,
    ) -> u32 {
        self.command_number += 1;
        self.last_command = Some(now);
        self.rest_until = None;
        self.ids = songs.iter().map(|s| s.id.clone()).collect();
        self.index = Some(at);
        self.song = songs.get(at).cloned();
        self.queue_full = songs.to_vec();
        self.phase = Phase::Playing;
        self.shuffled = shuffled;
        self.reported = None;
        self.hold(position.max(0.0), now);
        if let Some(song) = songs.get(at) {
            self.expect(&song.id, now);
        }
        self.command_number
    }

    /// Command `number` reached the server (or failed).
    pub fn done(&mut self, number: u32, now: f64) {
        self.done_up_to = self.done_up_to.max(number);
        if self.done_up_to >= self.command_number {
            self.rest_until = Some(now + AFTER_COMMAND_LAG);
        }
    }

    // ---- taking back ----------------------------------------------------------------------

    /// What "continue listening here" needs: the queue, where it stands in it, and the position.
    /// `None` if nothing played over there.
    pub fn recall(&self, now: f64) -> Option<Recall> {
        let index = self.index?;
        if self.ids.is_empty() || index >= self.ids.len() {
            return None;
        }
        Some(Recall {
            ids: self.ids.clone(),
            at: index,
            position: self.position(now),
        })
    }
}

/// **Commands to another device go one after the other.**
///
/// Before, every tap went out as its own request. Five quick taps on play/pause then reached the
/// server in any order, and what arrived over there last was not what was pressed last here.
/// Now at most one is on its way. What waits and sets the same thing (running, position, repeat,
/// shuffle) is replaced by the newer instead of being appended: five taps are at most two
/// requests, and the last one is the one that counts. "Next" and "previous" count each for itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sequence {
    waiting: Vec<Sent>,
    in_flight: Option<Sent>,
}

/// One queued command with the number it will complete.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    /// The number from [`RemoteView::note`].
    pub number: u32,
    /// The command.
    pub action: RemoteAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Running,
    Seek,
    Repeat,
    Shuffle,
    Volume,
}

fn kind_of(a: &RemoteAction) -> Option<Kind> {
    match a {
        RemoteAction::Pause | RemoteAction::Proceed | RemoteAction::Toggle => Some(Kind::Running),
        RemoteAction::Seek(_) => Some(Kind::Seek),
        RemoteAction::Repeat(_) => Some(Kind::Repeat),
        RemoteAction::Shuffle(_) => Some(Kind::Shuffle),
        RemoteAction::Volume(_) => Some(Kind::Volume),
        RemoteAction::Stop
        | RemoteAction::Next
        | RemoteAction::Previous
        | RemoteAction::Play { .. }
        | RemoteAction::PlayNext(_)
        | RemoteAction::PlayLast(_) => None,
    }
}

impl Sequence {
    /// An empty sequence.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue a command.
    pub fn enqueue(&mut self, action: RemoteAction, number: u32) {
        if let Some(kind) = kind_of(&action) {
            self.waiting.retain(|w| kind_of(&w.action) != Some(kind));
            // What is on its way already sets exactly this: it completes this number too.
            if kind != Kind::Seek
                && action != RemoteAction::Toggle
                && self.in_flight.as_ref().is_some_and(|f| f.action == action)
            {
                self.in_flight = Some(Sent { number, action });
                return;
            }
        }
        self.waiting.push(Sent { number, action });
    }

    /// A new queue starts: what waited was meant for the old one.
    pub fn restart(&mut self, action: RemoteAction, number: u32) {
        self.waiting = vec![Sent { number, action }];
    }

    /// The next command to send, only if none is on its way.
    pub fn start_next(&mut self) -> Option<Sent> {
        if self.in_flight.is_some() || self.waiting.is_empty() {
            return None;
        }
        self.in_flight = Some(self.waiting.remove(0));
        self.in_flight.clone()
    }

    /// The one on its way is answered. It comes back with the number it completes now: an equal one
    /// that arrived meanwhile raised it.
    pub fn finish(&mut self) -> Option<Sent> {
        self.in_flight.take()
    }

    /// Nothing waits, nothing is on its way.
    pub fn is_empty(&self) -> bool {
        self.in_flight.is_none() && self.waiting.is_empty()
    }

    /// What waits.
    pub fn waiting(&self) -> &[Sent] {
        &self.waiting
    }
}
