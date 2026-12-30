//! What the support of Swiftly changes here: the Player on this computer is followed, and with the feature `share` the way to
//! the support window stands (`MusicSupport` of the Apple app).

#[cfg(feature = "share")]
mod window;

use swiftly_desktop::looks_panel;
use swiftly_support::support::SupportStatus;

use super::Desk;
use crate::player_support::Seen;

#[cfg(feature = "share")]
pub(super) use window::Support;

impl Desk {
    /// The support as the Player's settings say it now.
    pub fn follow_player(&mut self, seen: &Seen) {
        self.looks.follow(seen);
        self.looks.apply();
        self.dirty = true;
    }

    /// The person supports Swiftly, or no longer does, without a Player: for tests and pictures.
    #[doc(hidden)]
    pub fn pretend_support(&mut self, on: bool) {
        let note = if on {
            r#"{"supporter":true,"plan":"lifetime","v":1}"#
        } else {
            r#"{"supporter":false,"v":1}"#
        };
        if !on {
            let _ = (self.wiring.support_records()).set_status(SupportStatus::None);
        }
        self.follow_player(&Seen {
            note: Some(note.to_owned()),
            at: looks_panel::moment().0 as i64,
        });
    }
}

/// Without the switch there is nothing to open and nothing that moves.
#[cfg(not(feature = "share"))]
#[allow(clippy::unused_self)]
impl Desk {
    pub(super) const fn support_open(&self) -> bool {
        false
    }

    pub(super) const fn support_moves(&self) -> bool {
        false
    }

    pub(super) const fn close_support(&mut self) -> bool {
        false
    }
}
