//! **Playing on Sonos speakers**: the control of the new Swiftly Music core, ported 1:1 from the
//! old Swift app (`MusikKit/Sonos`, the rules of `Sonosmodell`). A speaker is controlled over its
//! local interface (UPnP over SOAP, port 1400); the speaker fetches the audio from the server
//! itself.
//!
//! * [`xml`]: a small XML tree without namespaces.
//! * [`soap`]: envelopes, service paths, errors (701, 714 and 716 mean the source cannot be
//!   reached from there), times.
//! * [`calls`]: one function per call to a speaker.
//! * [`topology`]: groups from `GetZoneGroupState`, the kind of a speaker by model, the rows of the
//!   "Play on" sheet, how a speaker leaves its group.
//! * [`rules`]: what Sonos plays directly (else MP3 at 320 kbit/s), DIDL-Lite, the status of a
//!   speaker and how it fits what we sent, the queue over there (at most 200 songs, batches of 16).
//! * [`volume`]: 0 to 100 in steps of 4. [`watch`]: poll pace (1 s in front, 5 s behind) and the
//!   12 s start timeout.
//! * [`control`]: the one state machine of playback on a group: events in, SOAP calls out, every
//!   playback command to the coordinator only.
//! * [`client`]: the calls over the `HttpTransport` seam and [`client::drive`], which carries out
//!   the machine.
//!
//! Finding the speakers stays in the host (Bonjour `_sonos._tcp` on Apple): it reports each one as
//! a [`topology::SpeakerFound`]. Silence for the Now Playing screen while Sonos plays is the
//! host's too.

pub mod calls;
pub mod client;
pub mod control;
pub mod rules;
pub mod soap;
pub mod topology;
pub mod volume;
pub mod watch;
pub mod xml;

#[cfg(any(test, feature = "test-support"))]
pub mod fake;
#[cfg(test)]
mod tests;

pub use client::{SonosClient, drive, send};
pub use control::{Command, Control, Event, Loss, Mode, Notice, State, Take, Track};
pub use soap::{Reply, Request, Service, SonosError};
pub use topology::{Group, Row, Speaker, SpeakerFound, SpeakerKind};
