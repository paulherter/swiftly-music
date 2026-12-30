//! **"Verbindung prüfen"**: one round trip to the active server and what it says, as one enum the
//! screen draws.
//!
//! The probe itself is [`MusicSource::probe`] (Jellyfin `Users/Me` + `System/Info`, Subsonic `ping`);
//! this module times it and sorts the failure: the server refused the sign-in
//! ([`ConnectionCheck::Unauthorized`]), it did not answer at all ([`ConnectionCheck::Unreachable`]),
//! or it answered with something else ([`ConnectionCheck::Error`], with the text for the log).

use std::time::Instant;

use swiftly_net::ErrorTopic;

use crate::source::{LoginStatus, MusicError, MusicSource};

/// The result of a connection check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionCheck {
    /// The server answered and takes the sign-in.
    Ok {
        /// Milliseconds the round trip took.
        ms: u64,
        /// What the server calls itself: "Navidrome 0.64.0".
        server_version: String,
    },
    /// The server answered and refused the sign-in (401/403, Subsonic 40/44): sign in again.
    Unauthorized,
    /// The request did not get through: no network, wrong address, certificate, time out.
    Unreachable,
    /// The server answered, but not usefully; the text is for the log, not for the user.
    Error {
        /// The text of the failure.
        text: String,
    },
}

/// Sorts a failed probe.
pub fn classify(error: &MusicError) -> ConnectionCheck {
    if LoginStatus::from_error(error) == LoginStatus::Invalid {
        return ConnectionCheck::Unauthorized;
    }
    match error {
        MusicError::Net(kind) => match kind.topic() {
            ErrorTopic::Network => ConnectionCheck::Unreachable,
            ErrorTopic::Auth | ErrorTopic::Forbidden => ConnectionCheck::Unauthorized,
            _ => ConnectionCheck::Error {
                text: error.to_string(),
            },
        },
        MusicError::NotSignedIn => ConnectionCheck::Unauthorized,
        other => ConnectionCheck::Error {
            text: other.to_string(),
        },
    }
}

/// Runs the probe of `source` and times it.
pub async fn check_connection(source: &dyn MusicSource) -> ConnectionCheck {
    let began = Instant::now();
    match source.probe().await {
        Ok(server_version) => ConnectionCheck::Ok {
            ms: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
            server_version,
        },
        Err(error) => classify(&error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_net::ErrorKind;

    #[test]
    fn failures_are_sorted() {
        let net = |code| MusicError::Net(ErrorKind::Network { code });
        assert_eq!(classify(&net(-1009)), ConnectionCheck::Unreachable);
        assert_eq!(
            classify(&MusicError::Net(ErrorKind::Http {
                status: 401,
                body: None
            })),
            ConnectionCheck::Unauthorized
        );
        assert_eq!(
            classify(&MusicError::Server {
                code: 40,
                message: None
            }),
            ConnectionCheck::Unauthorized
        );
        assert_eq!(
            classify(&MusicError::Http { status: 403 }),
            ConnectionCheck::Unauthorized
        );
        assert!(matches!(
            classify(&MusicError::Http { status: 500 }),
            ConnectionCheck::Error { text } if text == "http 500"
        ));
        assert!(matches!(
            classify(&MusicError::NotSubsonic),
            ConnectionCheck::Error { .. }
        ));
    }
}
