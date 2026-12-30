//! **Connect for Jellyfin**: see the other devices of the account, play on them, take the music
//! back ("Continue listening here"), and be controlled by others. Pure state machines ported 1:1 from
//! the old Swift app (`Musiksitzung`, `Fernbedienung`, `Steuerkanal`, `Kanalnachricht`,
//! `JellyfinConnect` in MusikKit, and the glue `Fernmodell`); the wire (`GET Sessions`, the
//! capabilities, the one command call) is in `swiftly-jellyfin`.
//!
//! * [`session`]: a device as the music app sees it, its kind, the repaired name ([`device_name`]).
//! * [`devices`]: which sessions are offered, "plays elsewhere", the 200-song window, what a tap
//!   means.
//! * [`action`]: a command to another device and its request.
//! * [`order`]: what arrives on the socket, in our terms.
//! * [`view`]: the state of another device as shown (position carried on, own command wins over a
//!   poll, three missed polls = gone) and the command sequence.
//! * [`channel`]: the socket's life (keep-alive 30 s, reconnect 2, 4, 8, 16, 30 s).
//! * [`controller`]: the [`Connect`] machine on top: taps, hand over, control, take back, orders.
//!
//! No IO anywhere: events in, commands out, time as an argument. Sonos is not part of it.

pub mod action;
pub mod channel;
pub mod controller;
pub mod device_name;
pub mod devices;
pub mod order;
pub mod session;
pub mod view;

#[cfg(test)]
mod tests;

pub use action::RemoteAction;
pub use channel::Channel;
pub use controller::{Command, Connect, Event, Hint, Inbox, LocalView, Start, State};
pub use order::{ChannelMessage, Order, Placement};
pub use session::{DeviceKind, Session, Song};
pub use view::{Change, Phase, RemoteView, Sequence};
