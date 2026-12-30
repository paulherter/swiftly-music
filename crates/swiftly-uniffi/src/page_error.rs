//! The page failures of the Compose shells. Apart from `error.rs`, which the Music core compiles too: the words come from
//! `swiftly-vm`, and Music has none of the Player's screens.

use swiftly_net::ErrorKind;

use crate::error::CoreError;

impl CoreError {
    /// A failed page call of the Compose shells: the message starts with the cause's word (`abgelehnt`, `offline`, ...),
    /// so a refused token is not shown as "the server went dark" (`swiftly_vm::legacy_failure_message`).
    #[must_use]
    pub fn page(kind: &ErrorKind) -> Self {
        Self::Failed {
            message: swiftly_vm::legacy_failure_message(kind),
        }
    }
}
