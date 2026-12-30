//! The life of Jellyfin's socket (`/socket`) as one state machine (`Steuerkanal`): connect, answer
//! the server's keep-alive request, send a keep-alive of its own every 30 s, reconnect with a
//! growing pause. No line, no clock: the host opens the socket, feeds what happens as [`Event`]s
//! with the time, and carries out the returned [`Command`]s.
//!
//! The socket brings the commands of other devices (Jellyfin Web, a second Swiftly Music, the
//! dashboard). There is no query for them; the server sends on its own.

use super::order::{ChannelMessage, Order};

/// Seconds between two keep-alives (measured at 30 s in the video player, 10.09.2026).
pub const KEEP_ALIVE_EVERY: f64 = 30.0;

/// The text of a keep-alive.
pub const KEEP_ALIVE: &str = r#"{"MessageType":"KeepAlive"}"#;

/// 2, 4, 8, 16, then 30 seconds: a server that is dead for good is not knocked at every second, one
/// that restarted briefly is back quickly.
pub fn reconnect_wait(losses: u32) -> f64 {
    f64::from((1_u32 << losses.clamp(1, 5)).min(30))
}

/// The state of the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    /// Nobody wants a line.
    Closed,
    /// A line is being set up or stands but has not said anything yet. `losses`: how often it broke
    /// since the last message.
    Connecting {
        /// Breaks since the last message.
        losses: u32,
        /// When the next keep-alive is due.
        next_beat: f64,
    },
    /// A message came: the line stands.
    Open {
        /// When the next keep-alive is due.
        next_beat: f64,
    },
    /// The line broke; the next try is due at `until`.
    Waiting {
        /// Breaks since the last message.
        losses: u32,
        /// When to try again.
        until: f64,
    },
}

/// What happens to the line.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Somebody wants a line (signed in, app in front). A second one with a line standing changes
    /// nothing.
    Start,
    /// Nobody wants a line any more (signed out): all timers are off, nothing knocks any more.
    Stop,
    /// A text message arrived.
    Message(String),
    /// The line broke or could not be set up.
    Lost,
    /// Time passes: timers are checked.
    Tick,
}

/// What the host has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Open the socket (`socket_url`).
    Open,
    /// Close it (cancel the task).
    Close,
    /// Send this text.
    Send(&'static str),
    /// An order for the player or the Connect machine.
    Deliver(Order),
}

/// The socket machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    state: State,
}

impl Default for Channel {
    fn default() -> Self {
        Self::new()
    }
}

impl Channel {
    /// A closed line.
    pub fn new() -> Self {
        Self {
            state: State::Closed,
        }
    }

    /// The state.
    pub fn state(&self) -> State {
        self.state
    }

    /// Wanted: a line stands, is being set up, or will be tried again.
    pub fn wanted(&self) -> bool {
        self.state != State::Closed
    }

    /// When [`Event::Tick`] is next needed: the next keep-alive or the next connect try.
    pub fn next_deadline(&self) -> Option<f64> {
        match self.state {
            State::Closed => None,
            State::Connecting { next_beat, .. } | State::Open { next_beat } => Some(next_beat),
            State::Waiting { until, .. } => Some(until),
        }
    }

    /// Feeds one event at time `now` (seconds, any steady clock).
    pub fn handle(&mut self, event: Event, now: f64) -> Vec<Command> {
        let mut out = Vec::new();
        match (event, self.state) {
            (Event::Start, State::Closed) => {
                self.state = State::Connecting {
                    losses: 0,
                    next_beat: now + KEEP_ALIVE_EVERY,
                };
                out.push(Command::Open);
            }
            // A try the back-off was waiting for: knock now, the loss count stays.
            (Event::Start, State::Waiting { losses, .. }) => {
                self.state = State::Connecting {
                    losses,
                    next_beat: now + KEEP_ALIVE_EVERY,
                };
                out.push(Command::Open);
            }
            (Event::Start, _) => {}
            (Event::Stop, State::Closed) => {}
            (Event::Stop, _) => {
                self.state = State::Closed;
                out.push(Command::Close);
            }
            (
                Event::Message(text),
                State::Connecting { next_beat, .. } | State::Open { next_beat },
            ) => {
                // Any frame shows the line stands again and ends the count of breaks.
                self.state = State::Open { next_beat };
                match ChannelMessage::parse(&text) {
                    Some(ChannelMessage::KeepAliveRequested) => out.push(Command::Send(KEEP_ALIVE)),
                    Some(ChannelMessage::Order(order)) => out.push(Command::Deliver(order)),
                    Some(ChannelMessage::Other(_)) | None => {}
                }
            }
            (Event::Message(_), _) => {}
            (Event::Lost, State::Connecting { losses, .. }) => self.lose(losses, now, &mut out),
            (Event::Lost, State::Open { .. }) => self.lose(0, now, &mut out),
            // A line that breaks after it was closed or while we already wait is an old one.
            (Event::Lost, State::Closed | State::Waiting { .. }) => {}
            (Event::Tick, State::Connecting { losses, next_beat }) if now >= next_beat => {
                out.push(Command::Send(KEEP_ALIVE));
                self.state = State::Connecting {
                    losses,
                    next_beat: now + KEEP_ALIVE_EVERY,
                };
            }
            (Event::Tick, State::Open { next_beat }) if now >= next_beat => {
                out.push(Command::Send(KEEP_ALIVE));
                self.state = State::Open {
                    next_beat: now + KEEP_ALIVE_EVERY,
                };
            }
            (Event::Tick, State::Waiting { losses, until }) if now >= until => {
                self.state = State::Connecting {
                    losses,
                    next_beat: now + KEEP_ALIVE_EVERY,
                };
                out.push(Command::Open);
            }
            (Event::Tick, _) => {}
        }
        out
    }

    fn lose(&mut self, losses: u32, now: f64, out: &mut Vec<Command>) {
        let losses = losses + 1;
        out.push(Command::Close);
        self.state = State::Waiting {
            losses,
            until: now + reconnect_wait(losses),
        };
    }
}
