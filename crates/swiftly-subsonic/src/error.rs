//! What can go wrong, by cause (`SubsonicFehler` in `Antwort.swift`).

use std::fmt;

use swiftly_net::ErrorKind;

/// A failure of a Subsonic call. Network failures are passed through as the core's
/// [`ErrorKind`] (it never holds the request address, which carries the sign-in), so the app
/// translates them with the same rule as for Jellyfin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubsonicError {
    /// No address could be built from server address and endpoint.
    Address,
    /// The answer has no `subsonic-response`: no Subsonic runs there.
    NotSubsonic,
    /// An HTTP status outside 2xx without a readable Subsonic answer.
    Http(u16),
    /// The server answered with `status: failed`.
    Server {
        /// The Subsonic error code (0 when the server sent none).
        code: i64,
        /// The server's message.
        message: Option<String>,
    },
    /// The answer was there but could not be read.
    Decode(String),
    /// The request did not get through.
    Transport(ErrorKind),
    /// An API key was given, but the server does not list `apiKeyAuthentication` and there is no
    /// password to fall back to.
    ApiKeyUnsupported,
}

impl SubsonicError {
    /// A server error with a code and no message.
    pub fn server(code: i64) -> Self {
        Self::Server {
            code,
            message: None,
        }
    }

    /// The Subsonic code of a server error.
    pub fn server_code(&self) -> Option<i64> {
        match self {
            Self::Server { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Code 40: user name or password are wrong.
    pub fn is_wrong_credentials(&self) -> bool {
        self.server_code() == Some(40)
    }

    /// Code 41 (the token does not work, e.g. LDAP accounts) or 42 (OpenSubsonic: the server does
    /// not know this way of signing in): try again with the password.
    pub fn requires_password(&self) -> bool {
        matches!(self.server_code(), Some(41 | 42))
    }

    /// Code 70: it does not exist.
    pub fn is_not_found(&self) -> bool {
        self.server_code() == Some(70)
    }

    /// Code 50: this account may not do that.
    pub fn is_not_authorized(&self) -> bool {
        self.server_code() == Some(50)
    }

    /// Code 44 (OpenSubsonic): the API key is wrong.
    pub fn is_invalid_api_key(&self) -> bool {
        self.server_code() == Some(44)
    }

    /// Code 20 or 30: client or server is too old for the other.
    pub fn is_incompatible_version(&self) -> bool {
        matches!(self.server_code(), Some(20 | 30))
    }
}

impl fmt::Display for SubsonicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address => f.write_str("no address could be built"),
            Self::NotSubsonic => f.write_str("the answer is not a Subsonic answer"),
            Self::Http(status) => write!(f, "HTTP status {status}"),
            Self::Server {
                code,
                message: Some(m),
            } => write!(f, "server error {code}: {m}"),
            Self::Server {
                code,
                message: None,
            } => write!(f, "server error {code}"),
            Self::Decode(reason) => write!(f, "the answer could not be read: {reason}"),
            Self::Transport(kind) => write!(f, "request failed: {kind:?}"),
            Self::ApiKeyUnsupported => f.write_str("the server does not support API keys"),
        }
    }
}

impl std::error::Error for SubsonicError {}

impl From<ErrorKind> for SubsonicError {
    fn from(kind: ErrorKind) -> Self {
        Self::Transport(kind)
    }
}
