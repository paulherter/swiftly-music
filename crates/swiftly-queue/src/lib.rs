//! Pure playback rules of the Swiftly Music core, ported 1:1 from Swift (`MusikKit`).
//!
//! One module per Swift file; every module header names its Swift source. No IO, no player,
//! no persistence, no UI strings: the platform shells ask these values what to do and tell them
//! what happened. Behaviour and numbers are unchanged from the old app.
//!
//! Time comes in as plain `f64` seconds (a monotonic clock for tickers, Unix seconds for stored
//! timestamps), like in `swiftly-rules`. Randomness for shuffling comes in through
//! [`queue::ShuffleRng`], so every rule can be tested without a real random source.
//!
//! [`player`] is the one module that is new rather than ported: the engine-neutral audio player
//! state machine (`Intent`/`AudioEvent` in, `Command` out, pure) built on the rule modules above,
//! with the behaviour of the old Swift player (`Spieler`). Engines (AVFoundation, libmpv,
//! Android) implement [`player::AudioEngine`] in the hosts.
//!
//! Deliberate differences from Swift: queue entry ids are a per-queue counter instead of UUIDs;
//! songs are the same track when source and id match (accounts may share ids); the kHz label
//! takes a decimal separator `char` instead of a `Locale` and rounds half away from zero.
//!
//! Left to the shells and adapters (they need Apple APIs, a client or storage): `Codable`
//! persistence of the saved queue and pending listens, the source adapters that read Jellyfin's
//! `NormalizationGain` / Subsonic's `replayGain` into [`loudness::Loudness`], the lock-guarded
//! cache of server decisions (`Entscheidungen`), the Subsonic calls behind `Serverschlange`,
//! and `Uebergabe.index` (Connect).

pub mod crossfade;
pub mod equalizer;
pub mod exact_copy;
pub mod item;
pub mod loudness;
pub mod negotiate;
pub mod network;
pub mod pending;
pub mod play_rule;
pub mod player;
pub mod poll_watchdog;
pub mod position_clock;
pub mod progressive;
pub mod queue;
pub mod radio;
pub mod scrobble;
pub mod server_queue;
