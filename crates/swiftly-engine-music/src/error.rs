//! What can go wrong, sorted by what a page does about it.

use swiftly_net::{ErrorKind, HttpResponse};

/// Why a call did not bring an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineMusicError {
    /// 401: the sign-in no longer counts.
    Unauthorized,
    /// 403: this account may not do that.
    Forbidden,
    /// 404: the route or the thing does not exist. For the rights it means "no music requests on this
    /// server"; for a new request it means that somebody else asked for the same thing already and
    /// this account may not see it.
    NotFound,
    /// 404 with the code `music_not_set_up`: music requests are switched off on this server.
    NotSetUp,
    /// 429: too much at once, or (for a new request) the quota is used up.
    RateLimited {
        /// `Retry-After` in seconds, if the server named it.
        retry_after: Option<u64>,
    },
    /// 502: the catalogue behind the Engine did not answer.
    CatalogDown,
    /// 400: the Engine did not accept the values (or the request changed its state meanwhile).
    Invalid,
    /// The server did not answer, or with a status that has no case of its own.
    Unavailable(ErrorKind),
    /// The answer was not what the interface promises; the decoder's text, for the log only.
    Decoding(String),
}

/// The code of a server whose music requests are switched off.
const NOT_SET_UP: &str = "music_not_set_up";

/// The `code` an Engine puts into the body of a refusal.
fn code_of(response: &HttpResponse) -> Option<String> {
    let body: serde_json::Value = serde_json::from_slice(&response.body).ok()?;
    Some(body.get("code")?.as_str()?.to_owned())
}

impl EngineMusicError {
    /// The kind of an answer outside 2xx.
    pub(crate) fn of_answer(response: &HttpResponse) -> Self {
        match response.status {
            400 => Self::Invalid,
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 if code_of(response).as_deref() == Some(NOT_SET_UP) => Self::NotSetUp,
            404 => Self::NotFound,
            429 => Self::RateLimited {
                retry_after: response
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse().ok()),
            },
            502 => Self::CatalogDown,
            status => Self::Unavailable(ErrorKind::Http { status, body: None }),
        }
    }
}

impl std::fmt::Display for EngineMusicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for EngineMusicError {}
