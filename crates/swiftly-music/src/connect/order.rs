//! What another device wants from Swiftly Music, read from Jellyfin's socket and already put in
//! our terms (`Fernauftrag`, `Kanalnachricht`).
//!
//! Three message kinds carry commands: `Play` (play or extend a queue), `Playstate` (pause,
//! continue, seek …) and `GeneralCommand` (volume, repeat, shuffle). Everything else the server
//! sends (`UserDataChanged`, `LibraryChanged` …) does not matter to playback.

use serde_json::Value;
use swiftly_queue::queue::Repeat;

/// How a sent list joins the queue (Jellyfin's `PlayCommand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// `PlayNow`: replace the queue and start at `at`.
    Now,
    /// `PlayNext`: directly after the running song.
    Next,
    /// `PlayLast`: at the end.
    Last,
    /// `PlayShuffle`: replace and shuffle.
    Shuffled,
    /// `PlayInstantMix`: an instant mix from the first song.
    Mix,
}

impl Placement {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "PlayNow" => Self::Now,
            "PlayNext" => Self::Next,
            "PlayLast" => Self::Last,
            "PlayShuffle" => Self::Shuffled,
            "PlayInstantMix" => Self::Mix,
            _ => return None,
        })
    }
}

/// One order for the local player.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// Play or extend a queue.
    Play {
        /// The track ids.
        ids: Vec<String>,
        /// Where to start; clamped into the list.
        at: usize,
        /// Seconds into the first song, if set.
        position: Option<f64>,
        /// How it joins the queue.
        how: Placement,
    },
    /// Pause.
    Pause,
    /// Continue.
    Proceed,
    /// Toggle.
    Toggle,
    /// Stop.
    Stop,
    /// Next track.
    Next,
    /// Previous track.
    Previous,
    /// Absolute position in seconds.
    Seek(f64),
    /// `FastForward`: a stretch ahead.
    Forward,
    /// `Rewind`: a stretch back.
    Back,
    /// Volume 0 to 100.
    Volume(i64),
    /// `Some(true)` mute, `Some(false)` unmute, `None` toggle.
    Mute(Option<bool>),
    /// Repeat mode.
    Repeat(Repeat),
    /// Shuffle on or off.
    Shuffle(bool),
}

/// One message of the socket.
#[derive(Debug, Clone, PartialEq)]
pub enum ChannelMessage {
    /// `ForceKeepAlive`: the server wants a keep-alive at once.
    KeepAliveRequested,
    /// A command.
    Order(Order),
    /// Something else: only the name, for the log.
    Other(String),
}

/// Ticks of 100 ns per second.
const TICKS: f64 = 10_000_000.0;

/// A number, whether sent as a number or as text (`"Volume": "40"` in `Arguments`).
fn number(v: Option<&Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(t) => t.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

impl ChannelMessage {
    /// Reads one text message of the socket; `None` if it is no Jellyfin envelope at all. Read by
    /// hand, not through a derive: Jellyfin writes numbers as numbers or as text depending on the
    /// command, and an unknown command must not take the others along.
    pub fn parse(text: &str) -> Option<Self> {
        let raw: Value = serde_json::from_str(text).ok()?;
        let kind = raw.get("MessageType")?.as_str()?;
        let empty = Value::Null;
        let data = raw.get("Data").unwrap_or(&empty);
        let other = || Self::Other(kind.to_owned());
        Some(match kind {
            "ForceKeepAlive" => Self::KeepAliveRequested,
            "Play" => parse_play(data).map_or_else(other, Self::Order),
            "Playstate" => {
                let ticks = number(data.get("SeekPositionTicks"));
                data.get("Command")
                    .and_then(Value::as_str)
                    .and_then(|c| parse_playstate(c, ticks))
                    .map_or_else(other, Self::Order)
            }
            "GeneralCommand" => {
                let args = data.get("Arguments").unwrap_or(&empty);
                // l10n:keep (Jellyfin command field)
                data.get("Name")
                    .and_then(Value::as_str)
                    .and_then(|n| parse_general(n, args))
                    .map_or_else(other, Self::Order)
            }
            _ => other(),
        })
    }
}

fn parse_play(data: &Value) -> Option<Order> {
    let ids: Vec<String> = data
        .get("ItemIds")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return None;
    }
    // Older servers send the command as a number (its place in the enum).
    let how = match data.get("PlayCommand") {
        Some(Value::String(name)) => Placement::from_name(name)?,
        other => match number(other) {
            Some(n) => {
                let order = [
                    Placement::Now,
                    Placement::Next,
                    Placement::Last,
                    Placement::Mix,
                    Placement::Shuffled,
                ];
                if n < 0.0 || (n as usize) >= order.len() {
                    return None;
                }
                order[n as usize]
            }
            None => Placement::Now,
        },
    };
    let at = (number(data.get("StartIndex")).unwrap_or(0.0) as i64).clamp(0, ids.len() as i64 - 1)
        as usize;
    let position = number(data.get("StartPositionTicks"))
        .filter(|t| *t > 0.0)
        .map(|t| t / TICKS);
    Some(Order::Play {
        ids,
        at,
        position,
        how,
    })
}

fn parse_playstate(command: &str, target_ticks: Option<f64>) -> Option<Order> {
    Some(match command {
        "Pause" => Order::Pause,
        "Unpause" => Order::Proceed,
        "PlayPause" => Order::Toggle,
        "Stop" => Order::Stop,
        "NextTrack" => Order::Next,
        "PreviousTrack" => Order::Previous,
        "Seek" => Order::Seek((target_ticks? / TICKS).max(0.0)),
        "FastForward" => Order::Forward,
        "Rewind" => Order::Back,
        _ => return None,
    })
}

fn parse_general(name: &str, args: &Value) -> Option<Order> {
    Some(match name {
        "SetVolume" => {
            let v = number(args.get("Volume"))?;
            Order::Volume((v as i64).clamp(0, 100))
        }
        "Mute" => Order::Mute(Some(true)),
        "Unmute" => Order::Mute(Some(false)),
        "ToggleMute" => Order::Mute(None),
        "SetRepeatMode" => Order::Repeat(match args.get("RepeatMode")?.as_str()? {
            "RepeatNone" => Repeat::Off,
            "RepeatAll" => Repeat::All,
            "RepeatOne" => Repeat::One,
            _ => return None,
        }),
        "SetShuffleQueue" => Order::Shuffle(match args.get("ShuffleMode")?.as_str()? {
            "Shuffle" => true,
            "Sorted" => false,
            _ => return None,
        }),
        _ => return None,
    })
}
