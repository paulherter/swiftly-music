//! **Smart downloads: keep music on the device by itself, up to a size the user chose.**
//!
//! Three pure parts, no I/O:
//!
//! * [`plan`]: the planner. Given the budget (5, 10, 25, 50 or 100 GB), the kinds that may be
//!   loaded and the songs each kind offers, it picks songs by priority (favourites, recently
//!   heard, often heard, newly added) until the budget is full. Sizes come from the track's own
//!   byte size, else bitrate times duration ([`track_bytes`]).
//! * [`SmartMachine`]: the one state machine ([`SmartState`]). Events in (settings, a refresh, a
//!   plan, the progress on the device, the environment), commands out ([`SmartCommand`]). Every
//!   transition lives in [`SmartMachine::event`]; the state itself is computed in one place
//!   ([`SmartMachine::next_state`]) from the facts, so no impossible combination can be stored.
//! * The glue to the download manager: the chosen songs are **one reserved collection** in the
//!   directory ([`smart_reference`]); [`SmartCommand::Apply`] becomes [`Intent::Add`] on it, so
//!   the manager's one-song-at-a-time queue, its Wi-Fi rule and its file sharing do the work.
//!
//! Rules:
//! * **Songs the user downloaded are never evicted.** A song a collection of the user needs is
//!   skipped by the planner (it is on the device anyway) and counts toward the budget **only as
//!   information** ([`super::SmartUse::manual_bytes`]): the budget measures the smart set alone.
//! * A song that falls out of the plan is evicted: the manager deletes the files no collection
//!   needs any more when the smart set is replaced.
//! * Wi-Fi only follows the existing setting (the manager decides; the machine shows
//!   [`SmartState::PausedNoWifi`]).
//! * Free space under [`LOW_DISK_BYTES`] pauses loading ([`SmartState::PausedLowDisk`]); it goes on
//!   when space is back.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::directory::{SMART_KEY, SmartUse, smart_reference};
use super::machine::Intent;
use crate::model::{Track, UnixMillis};

/// Below this much free space nothing new loads (2 GB).
pub const LOW_DISK_BYTES: u64 = 2_000_000_000;

/// One gigabyte, as the budget counts it (disk makers' GB, like the free space shown).
pub const GB: u64 = 1_000_000_000;

/// The size of a song that tells neither bytes nor duration.
const UNKNOWN_TRACK_BYTES: u64 = 8_000_000;

/// The bit rate assumed for a song that tells a duration but no bit rate.
const FALLBACK_KBPS: f64 = 256.0;

// ---------------------------------------------------------------- settings

/// How much the smart downloads may keep on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SmartBudget {
    /// Smart downloads are off.
    #[default]
    Off,
    /// 5 GB.
    Gb5,
    /// 10 GB.
    Gb10,
    /// 25 GB.
    Gb25,
    /// 50 GB.
    Gb50,
    /// 100 GB.
    Gb100,
}

impl SmartBudget {
    /// The choices in the order of the picker.
    pub const ALL: [SmartBudget; 6] = [
        Self::Off,
        Self::Gb5,
        Self::Gb10,
        Self::Gb25,
        Self::Gb50,
        Self::Gb100,
    ];

    /// The size in GB; 0 for off.
    pub fn gb(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Gb5 => 5,
            Self::Gb10 => 10,
            Self::Gb25 => 25,
            Self::Gb50 => 50,
            Self::Gb100 => 100,
        }
    }

    /// The choice nearest to `gb` (0 and below: off).
    pub fn from_gb(gb: i64) -> Self {
        if gb <= 0 {
            return Self::Off;
        }
        Self::ALL
            .into_iter()
            .skip(1)
            .min_by_key(|b| i64::from(b.gb()).abs_diff(gb))
            .unwrap_or(Self::Off)
    }

    /// The budget in bytes; `None` when off.
    pub fn bytes(self) -> Option<u64> {
        (self != Self::Off).then(|| u64::from(self.gb()) * GB)
    }
}

/// Which songs the smart downloads may load, in the order of their priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SmartKind {
    /// Lieblingssongs (hearts).
    Favourites,
    /// Zuletzt gehört.
    Recent,
    /// Oft gehört.
    Frequent,
    /// Neu hinzugefügt.
    New,
}

impl SmartKind {
    /// Highest priority first.
    pub const ALL: [SmartKind; 4] = [Self::Favourites, Self::Recent, Self::Frequent, Self::New];
}

/// Each kind on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SmartKinds {
    /// Lieblingssongs.
    pub favourites: bool,
    /// Zuletzt gehört.
    pub recent: bool,
    /// Oft gehört.
    pub frequent: bool,
    /// Neu hinzugefügt.
    pub new: bool,
}

impl Default for SmartKinds {
    /// All four on: the priority decides what fills the budget first.
    fn default() -> Self {
        Self {
            favourites: true,
            recent: true,
            frequent: true,
            new: true,
        }
    }
}

impl SmartKinds {
    /// Whether the kind may load.
    pub fn has(self, kind: SmartKind) -> bool {
        match kind {
            SmartKind::Favourites => self.favourites,
            SmartKind::Recent => self.recent,
            SmartKind::Frequent => self.frequent,
            SmartKind::New => self.new,
        }
    }

    /// The same with one kind switched.
    #[must_use]
    pub fn with(mut self, kind: SmartKind, on: bool) -> Self {
        match kind {
            SmartKind::Favourites => self.favourites = on,
            SmartKind::Recent => self.recent = on,
            SmartKind::Frequent => self.frequent = on,
            SmartKind::New => self.new = on,
        }
        self
    }
}

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SmartSettings {
    /// How much.
    pub budget: SmartBudget,
    /// Which songs.
    pub kinds: SmartKinds,
}

impl SmartSettings {
    /// Whether smart downloads run at all.
    pub fn is_on(&self) -> bool {
        self.budget != SmartBudget::Off
    }
}

// ---------------------------------------------------------------- planner

/// The songs each kind offers, each list in the server's order (best first).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmartCandidates {
    /// Hearted songs.
    pub favourites: Vec<Track>,
    /// Songs of the albums heard last.
    pub recent: Vec<Track>,
    /// Songs of the albums heard most.
    pub frequent: Vec<Track>,
    /// Songs of the albums added last.
    pub new: Vec<Track>,
}

impl SmartCandidates {
    /// The list of one kind.
    pub fn of(&self, kind: SmartKind) -> &[Track] {
        match kind {
            SmartKind::Favourites => &self.favourites,
            SmartKind::Recent => &self.recent,
            SmartKind::Frequent => &self.frequent,
            SmartKind::New => &self.new,
        }
    }

    /// The estimated bytes of every list, to know when to stop asking the server for more.
    pub fn estimated_bytes(&self) -> u64 {
        SmartKind::ALL
            .into_iter()
            .flat_map(|k| self.of(k))
            .map(track_bytes)
            .fold(0u64, u64::saturating_add)
    }
}

/// What the planner chose.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmartPlan {
    /// The songs to keep, in priority order. Never a song a collection of the user needs.
    pub tracks: Vec<Track>,
    /// Their size in bytes (real size for a song that is on the device, else the estimate).
    pub bytes: u64,
    /// How many candidates were left out because the user downloaded them (they are on the device
    /// anyway).
    pub skipped_manual: usize,
}

/// The size of a song: the server's byte size, else bitrate times duration (256 kbit/s when the
/// song tells no bit rate), else 8 MB.
pub fn track_bytes(track: &Track) -> u64 {
    if let Some(bytes) = track.size_bytes.filter(|b| *b > 0) {
        return bytes;
    }
    let Some(secs) = track.duration_secs.filter(|s| s.is_finite() && *s > 0.0) else {
        return UNKNOWN_TRACK_BYTES;
    };
    let kbps = track
        .format
        .as_ref()
        .and_then(|f| f.bitrate_kbps)
        .filter(|k| *k > 0)
        .map_or(FALLBACK_KBPS, f64::from);
    // kbit/s * s / 8 * 1000 = bytes.
    let bytes = kbps * secs * 125.0;
    if bytes >= 1.0 { bytes as u64 } else { 1 }
}

/// **Picks the songs to keep.** Kinds in priority order (favourites, recent, frequent, new), each
/// list in its order; a song counts once, under its highest kind. A song that does not fit in
/// what is left of the budget is skipped, a smaller one after it may still fit. `manual` are the
/// ids a collection of the user needs, `sizes` the real sizes of the files on the device.
///
/// Pure and deterministic: the same input gives the same plan, and planning again with the plan
/// loaded (same sizes) gives the plan again.
pub fn plan(
    settings: &SmartSettings,
    candidates: &SmartCandidates,
    manual: &BTreeSet<String>,
    sizes: &BTreeMap<String, u64>,
) -> SmartPlan {
    let Some(budget) = settings.budget.bytes() else {
        return SmartPlan::default();
    };
    let mut out = SmartPlan::default();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for kind in SmartKind::ALL
        .into_iter()
        .filter(|k| settings.kinds.has(*k))
    {
        for track in candidates.of(kind) {
            if track.is_audiobook_part || !seen.insert(track.id.as_str()) {
                continue;
            }
            if manual.contains(&track.id) {
                out.skipped_manual += 1;
                continue;
            }
            let size = sizes
                .get(&track.id)
                .copied()
                .unwrap_or_else(|| track_bytes(track));
            if out.bytes.saturating_add(size) > budget {
                continue;
            }
            out.bytes += size;
            out.tracks.push(track.clone());
        }
    }
    out
}

// ---------------------------------------------------------------- state

/// Where the smart downloads are. The one enum of the feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartState {
    /// Switched off.
    Off,
    /// Asking the server and choosing songs.
    Planning,
    /// Songs load: on the device out of the chosen ones, and the bytes of the smart songs.
    Downloading {
        /// Songs on the device.
        done: usize,
        /// Songs chosen.
        total: usize,
        /// Bytes the smart songs take.
        bytes: u64,
    },
    /// Everything chosen is on the device.
    UpToDate,
    /// Loading waits for Wi-Fi (or for any network).
    PausedNoWifi,
    /// Loading stopped: under [`LOW_DISK_BYTES`] free.
    PausedLowDisk,
    /// The plan could not be made (the server did not answer); the next refresh tries again.
    Error,
}

/// What goes into the machine.
#[derive(Debug, Clone, PartialEq)]
pub enum SmartEvent {
    /// The user changed the budget or the kinds (also the first value at start).
    Settings(SmartSettings),
    /// Plan again: at start, after a song was heard, after a download was added or removed.
    Refresh,
    /// The planner finished for `settings`.
    PlanReady {
        /// The settings the plan was made for.
        settings: SmartSettings,
        /// The plan.
        plan: SmartPlan,
    },
    /// The candidates could not be fetched.
    PlanFailed,
    /// The user removed everything from the device: a plan on its way is not applied any more.
    Cleared,
    /// The directory changed: what the smart set and the user's songs take now.
    Progress(SmartUse),
    /// What the device says: whether the manager may load now (network, Wi-Fi rule) and the free
    /// space.
    Environment {
        /// The manager's `network_allows`.
        network_ok: bool,
        /// Free bytes, when the host can tell.
        free_space: Option<u64>,
    },
}

/// What the machine asks of its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum SmartCommand {
    /// Fetch the candidates for these settings, run [`plan`] and answer with
    /// [`SmartEvent::PlanReady`] (or [`SmartEvent::PlanFailed`]).
    Plan(SmartSettings),
    /// Make these songs the smart set (an empty list removes it): [`apply_intent`].
    Apply(Vec<Track>),
    /// Hold the smart songs back: disk is low. The user's own songs go on.
    Pause,
    /// Load the smart songs again: space is back.
    Resume,
}

/// Where planning is, apart from the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// A plan is being made; `again` when the input changed meanwhile.
    Planning {
        again: bool,
    },
    Failed,
}

/// The machine of the smart downloads.
#[derive(Debug, Clone)]
pub struct SmartMachine {
    settings: SmartSettings,
    phase: Phase,
    usage: SmartUse,
    network_ok: bool,
    free_space: Option<u64>,
    state: SmartState,
    /// The manager was told to hold the smart songs back ([`SmartCommand::Pause`]).
    held: bool,
}

impl Default for SmartMachine {
    fn default() -> Self {
        Self::new(SmartSettings::default())
    }
}

impl SmartMachine {
    /// A machine for these settings; nothing is planned until [`SmartEvent::Refresh`].
    pub fn new(settings: SmartSettings) -> Self {
        let mut m = Self {
            settings,
            phase: Phase::Idle,
            usage: SmartUse::default(),
            network_ok: false,
            free_space: None,
            state: SmartState::Off,
            held: false,
        };
        m.state = m.next_state();
        m
    }

    /// Where it is.
    pub fn state(&self) -> SmartState {
        self.state
    }

    /// The settings in force.
    pub fn settings(&self) -> SmartSettings {
        self.settings
    }

    /// What the smart set and the user's songs take (for the screen's lines).
    pub fn usage(&self) -> SmartUse {
        self.usage
    }

    fn low_disk(&self) -> bool {
        self.free_space.is_some_and(|f| f < LOW_DISK_BYTES)
    }

    /// **The only place the state is decided**, from the facts.
    fn next_state(&self) -> SmartState {
        if !self.settings.is_on() {
            return SmartState::Off;
        }
        match self.phase {
            Phase::Planning { .. } => return SmartState::Planning,
            Phase::Failed => return SmartState::Error,
            Phase::Idle => {}
        }
        if self.usage.done >= self.usage.total {
            return SmartState::UpToDate;
        }
        if self.low_disk() {
            return SmartState::PausedLowDisk;
        }
        if !self.network_ok {
            return SmartState::PausedNoWifi;
        }
        SmartState::Downloading {
            done: self.usage.done,
            total: self.usage.total,
            bytes: self.usage.auto_bytes,
        }
    }

    /// **The only place the machine moves**: one event, the commands for the owner.
    pub fn event(&mut self, event: SmartEvent) -> Vec<SmartCommand> {
        let mut out = Vec::new();
        match event {
            SmartEvent::Settings(settings) => {
                if settings != self.settings {
                    self.settings = settings;
                    if settings.is_on() {
                        self.start_plan(&mut out);
                    } else {
                        // Off: the smart songs go, the user's stay.
                        self.phase = Phase::Idle;
                        out.push(SmartCommand::Apply(Vec::new()));
                    }
                }
            }
            SmartEvent::Refresh => {
                if self.settings.is_on() {
                    self.start_plan(&mut out);
                } else {
                    // Off: also what an earlier run left in the directory goes (the machine
                    // starts with the stored settings, so no change of them ever says so). An
                    // empty set is removed again and again at no cost.
                    out.push(SmartCommand::Apply(Vec::new()));
                }
            }
            SmartEvent::PlanReady { settings, plan } => {
                if let Phase::Planning { again } = self.phase {
                    if settings != self.settings || again {
                        // Stale: the input moved on while it was planned.
                        self.phase = Phase::Planning { again: false };
                        out.push(SmartCommand::Plan(self.settings));
                    } else {
                        self.phase = Phase::Idle;
                        // The set is as long as the plan until the directory says more.
                        self.usage.total = plan.tracks.len();
                        self.usage.done = self.usage.done.min(self.usage.total);
                        out.push(SmartCommand::Apply(plan.tracks));
                    }
                }
            }
            SmartEvent::PlanFailed => {
                if matches!(self.phase, Phase::Planning { .. }) {
                    self.phase = Phase::Failed;
                }
            }
            SmartEvent::Cleared => {
                if matches!(self.phase, Phase::Planning { .. }) {
                    self.phase = Phase::Idle;
                }
            }
            SmartEvent::Progress(usage) => self.usage = usage,
            SmartEvent::Environment {
                network_ok,
                free_space,
            } => {
                self.network_ok = network_ok;
                self.free_space = free_space;
            }
        }
        self.state = self.next_state();
        let hold = match self.state {
            SmartState::PausedLowDisk => true,
            // Planning says nothing about the space: a song that started now would be stopped again
            // right after the plan.
            SmartState::Planning | SmartState::Error => self.held && self.low_disk(),
            _ => false,
        };
        if hold != self.held {
            self.held = hold;
            out.push(if hold {
                SmartCommand::Pause
            } else {
                SmartCommand::Resume
            });
        }
        out
    }

    fn start_plan(&mut self, out: &mut Vec<SmartCommand>) {
        match self.phase {
            Phase::Planning { .. } => self.phase = Phase::Planning { again: true },
            Phase::Idle | Phase::Failed => {
                self.phase = Phase::Planning { again: false };
                out.push(SmartCommand::Plan(self.settings));
            }
        }
    }
}

/// The manager's intent for a command of the machine; `None` for [`SmartCommand::Plan`]. An empty
/// [`SmartCommand::Apply`] removes the smart set. The free space is not checked here: the planner
/// does not look at it and the machine pauses under [`LOW_DISK_BYTES`].
pub fn apply_intent(command: &SmartCommand, now: UnixMillis) -> Option<Intent> {
    match command {
        SmartCommand::Plan(_) => None,
        SmartCommand::Apply(tracks) if tracks.is_empty() => Some(Intent::Remove {
            key: SMART_KEY.to_owned(),
        }),
        SmartCommand::Apply(tracks) => Some(Intent::Add {
            reference: smart_reference(),
            tracks: tracks.clone(),
            free_space: None,
            now,
        }),
        SmartCommand::Pause => Some(Intent::HoldSmart(true)),
        SmartCommand::Resume => Some(Intent::HoldSmart(false)),
    }
}
