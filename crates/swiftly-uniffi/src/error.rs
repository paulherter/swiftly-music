use std::fmt;

use swiftly_net::ErrorKind;

/// Every async export returns this: a cancelled Swift `Task` surfaces as `CancellationError`
/// in Swift, so a call must be able to throw (see the xtask patch of the generated Swift).
#[derive(Debug, uniffi::Error)]
pub enum CoreError {
    /// The thing being observed is gone.
    Closed,
    /// Anything else, with a message that never contains a secret.
    Failed {
        /// What went wrong.
        message: String,
    },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("closed"),
            Self::Failed { message } => write!(f, "failed: {message}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<ErrorKind> for CoreError {
    fn from(kind: ErrorKind) -> Self {
        Self::Failed {
            message: format!("{kind:?}"),
        }
    }
}
