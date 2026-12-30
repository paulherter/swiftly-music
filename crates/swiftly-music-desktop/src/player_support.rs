//! The support of Swiftly Player on this computer. The Player writes nothing for Music: its settings file is read here, and
//! only read, and what counts is a supporter key in it whose signature holds. The rules are the core's
//! ([`swiftly_support::passed_on`]).

use std::path::Path;

use swiftly_support::{passed_on, supporter_keeper};

/// No settings file comes near this.
const LONGEST: u64 = 16 * 1024 * 1024;

/// What the Player's settings said at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// The note for the core; `None`: there is no Player here, or its file cannot be read now.
    pub note: Option<String>,
    /// The moment, in Unix seconds.
    pub at: i64,
}

impl Seen {
    /// Nothing was found at `at`.
    pub const fn nothing(at: i64) -> Self {
        Self { note: None, at }
    }
}

/// Reads the settings of the Player of the person at this computer.
pub fn look() -> Seen {
    let now_ms = swiftly_desktop::support_key::wall_ms();
    match swiftly_desktop::store::player_dir() {
        Some(dir) => read(&dir, &supporter_keeper::trusted_key(), now_ms),
        None => Seen::nothing(now_ms.div_euclid(1000)),
    }
}

/// Reads the `settings.json` in `dir`; a key counts that was signed for `trusted` and has not run out.
pub fn read(dir: &Path, trusted: &[u8], now_ms: i64) -> Seen {
    let file = dir.join("settings.json");
    // Plain reading: the Player's own store would set a broken file aside and change who may read it.
    let text = std::fs::metadata(&file)
        .ok()
        .filter(|m| m.is_file() && m.len() <= LONGEST)
        .and_then(|_| std::fs::read_to_string(&file).ok());
    Seen {
        note: text.and_then(|t| passed_on::from_player_settings(trusted, &t, now_ms)),
        at: now_ms.div_euclid(1000),
    }
}
