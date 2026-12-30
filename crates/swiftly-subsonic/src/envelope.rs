//! `{"subsonic-response": {…}}`: the envelope around every answer (`Antwort.swift`).

use serde_json::Value;

use crate::error::SubsonicError;
use crate::lenient::Fields;
use crate::models::ServerInfo;

/// Where an answer's payload stands and how it is read. A missing (or `null`) key gives
/// `T::default()`: many servers leave empty containers out altogether.
pub(crate) struct Shape<T> {
    /// The key under `subsonic-response`; `None` for answers without payload (`ping`, `star`).
    pub(crate) key: Option<&'static str>,
    /// `None` means the value has the wrong shape (a decode error).
    pub(crate) read: fn(&Value) -> Option<T>,
}

/// An opened envelope: the head is read, the payload not yet.
pub(crate) struct Envelope {
    pub(crate) info: ServerInfo,
    status: String,
    error: Option<SubsonicError>,
    inner: Value,
}

/// Opens the envelope of an answer.
///
/// A body that is no JSON, or has no `subsonic-response`, is a proxy or a web page: with a status
/// outside 2xx that is [`SubsonicError::Http`], otherwise [`SubsonicError::NotSubsonic`]. An
/// error **inside** the envelope is no failure here; [`Envelope::payload`] raises it.
pub(crate) fn open(body: &[u8], status: u16) -> Result<Envelope, SubsonicError> {
    let http_failed = !(200..300).contains(&status);
    let not_subsonic = || {
        if http_failed {
            SubsonicError::Http(status)
        } else {
            SubsonicError::NotSubsonic
        }
    };
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Err(not_subsonic());
    };
    let Value::Object(mut outer) = value else {
        return Err(if http_failed {
            SubsonicError::Http(status)
        } else {
            SubsonicError::Decode("the answer is not a JSON object".into())
        });
    };
    let Some(inner) = outer.remove("subsonic-response") else {
        return Err(not_subsonic());
    };
    let Some(head) = Fields::new(&inner) else {
        return Err(if http_failed {
            SubsonicError::Http(status)
        } else {
            SubsonicError::Decode("subsonic-response is not an object".into())
        });
    };
    let info = ServerInfo {
        version: head.text("version"),
        server_type: head.text("type"),
        server_version: head.text("serverVersion"),
        open_subsonic: head.bool("openSubsonic").unwrap_or(false),
    };
    let error = inner
        .get("error")
        .and_then(Fields::new)
        .map(|f| SubsonicError::Server {
            code: f.int("code").unwrap_or(0),
            message: f.text("message"),
        });
    let status_text = head.text("status").unwrap_or_default();
    Ok(Envelope {
        info,
        status: status_text,
        error,
        inner,
    })
}

impl Envelope {
    /// Raises what the server reports as an error, otherwise reads the payload.
    pub(crate) fn payload<T: Default>(
        self,
        shape: &Shape<T>,
    ) -> Result<(ServerInfo, T), SubsonicError> {
        if self.status != "ok" {
            return Err(self.error.unwrap_or(SubsonicError::server(0)));
        }
        let Some(key) = shape.key else {
            return Ok((self.info, T::default()));
        };
        let value = match self.inner.get(key) {
            None | Some(Value::Null) => T::default(),
            Some(value) => (shape.read)(value)
                .ok_or_else(|| SubsonicError::Decode(format!("unexpected shape of \"{key}\"")))?,
        };
        Ok((self.info, value))
    }
}

/// Reads one answer: envelope, error, payload.
pub(crate) fn read_response<T: Default>(
    body: &[u8],
    status: u16,
    shape: &Shape<T>,
) -> Result<(ServerInfo, T), SubsonicError> {
    open(body, status)?.payload(shape)
}
