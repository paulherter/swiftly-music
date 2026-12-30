//! The local interface of a Sonos speaker: UPnP over SOAP on port 1400 (`SonosSoap`). Envelope
//! layout, service paths and names follow `soco/services.py` (SoCo, MIT) and the Sonos API docs
//! at sonos.svrooij.io.

use std::collections::BTreeMap;
use std::time::Duration;

use swiftly_net::{HttpRequest, Method, Url};

use super::xml::{Node, escape};

/// A speaker in the same network answers in milliseconds; whoever is silent after four seconds is
/// gone.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(4);

/// The answer values of one action: the children of `<u:{Action}Response>` as name to text.
pub type Reply = BTreeMap<String, String>;

/// The services Swiftly Music needs, each with its path and its name for the `SOAPACTION` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    /// Transport, queue and position.
    AvTransport,
    /// Volume of one speaker.
    RenderingControl,
    /// Volume of a whole group.
    GroupRenderingControl,
    /// The groups of the household.
    ZoneGroupTopology,
}

impl Service {
    /// The service name.
    pub fn name(self) -> &'static str {
        match self {
            Self::AvTransport => "AVTransport",
            Self::RenderingControl => "RenderingControl",
            Self::GroupRenderingControl => "GroupRenderingControl",
            Self::ZoneGroupTopology => "ZoneGroupTopology",
        }
    }

    /// The control path on the speaker.
    pub fn path(self) -> &'static str {
        match self {
            Self::AvTransport => "/MediaRenderer/AVTransport/Control",
            Self::RenderingControl => "/MediaRenderer/RenderingControl/Control",
            Self::GroupRenderingControl => "/MediaRenderer/GroupRenderingControl/Control",
            Self::ZoneGroupTopology => "/ZoneGroupTopology/Control",
        }
    }

    /// `urn:schemas-upnp-org:service:AVTransport:1`.
    pub fn urn(self) -> String {
        format!("urn:schemas-upnp-org:service:{}:1", self.name())
    }
}

/// A finished request: where, which `SOAPACTION`, which body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The service it goes to.
    pub service: Service,
    /// The action name (`Play`, `Seek` ...).
    pub action: String,
    /// The SOAP envelope.
    pub body: String,
}

impl Request {
    /// **The envelope.** Values are escaped; the order of the arguments counts: Sonos reads them by
    /// position, not by name.
    pub fn new(service: Service, action: &str, args: &[(&str, &str)]) -> Self {
        let mut arguments = String::new();
        for (name, value) in args {
            arguments.push_str(&format!("<{name}>{}</{name}>", escape(value)));
        }
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
             <s:Body><u:{action} xmlns:u=\"{}\">{arguments}</u:{action}></s:Body></s:Envelope>",
            service.urn()
        );
        Self {
            service,
            action: action.to_owned(),
            body,
        }
    }

    /// The control path.
    pub fn path(&self) -> &'static str {
        self.service.path()
    }

    /// `"urn:schemas-upnp-org:service:AVTransport:1#Play"`, quotes included.
    pub fn soap_action(&self) -> String {
        format!("\"{}#{}\"", self.service.urn(), self.action)
    }

    /// One argument as it is sent (unescaped), for logs and tests.
    pub fn arg(&self, name: &str) -> Option<String> {
        Node::parse(&self.body)?.find(&self.action)?.value(name)
    }

    /// Whether this is a playback command: it must go to the coordinator of the group. Volume of
    /// one speaker, joining and leaving a group and the topology are not.
    pub fn is_playback(&self) -> bool {
        self.service == Service::AvTransport
            && !matches!(
                self.action.as_str(),
                "BecomeCoordinatorOfStandaloneGroup" | "GetTransportInfo" | "GetPositionInfo"
            )
            && !(self.action == "SetAVTransportURI"
                && self
                    .arg("CurrentURI")
                    .is_some_and(|u| u.starts_with("x-rincon:")))
    }

    /// The HTTP request to the speaker at `base` (`http://ip:1400`).
    pub fn http(&self, base: &Url) -> HttpRequest {
        let url = base.join(self.path()).unwrap_or_else(|_| base.clone());
        let mut request = HttpRequest::new(Method::Post, url);
        request.set_header("Content-Type", "text/xml; charset=\"utf-8\"");
        request.set_header("SOAPACTION", &self.soap_action());
        request.body = Some(self.body.clone().into_bytes());
        request.timeout = Some(REQUEST_TIMEOUT);
        request
    }
}

/// Why a call to a speaker failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SonosError {
    /// The speaker refused: with the UPnP error code when it names one.
    Refused {
        /// HTTP status.
        status: u16,
        /// The `errorCode` of the fault.
        upnp: Option<u32>,
    },
    /// The answer was no SOAP we can read.
    Unreadable,
    /// No answer (off, other network, no permission for the local network).
    Unreachable,
}

impl SonosError {
    /// **701, 714 and 716**: the speaker cannot reach the address or cannot play that format. For
    /// us both mean: the server cannot be reached from there, or delivers something Sonos does
    /// not play.
    pub fn source_unreachable(&self) -> bool {
        matches!(self, Self::Refused { upnp: Some(code), .. } if [701, 714, 716].contains(code))
    }

    /// An error that a speaker without a queue produces: the call was refused or not understood,
    /// but the speaker is there and the source is fine.
    pub fn queue_unsupported(&self) -> bool {
        !matches!(self, Self::Unreachable) && !self.source_unreachable()
    }
}

/// **The values of an answer.** A fault becomes a [`SonosError`].
pub fn parse_reply(body: &[u8], status: u16, action: &str) -> Result<Reply, SonosError> {
    let tree = Node::parse_bytes(body);
    if !(200..300).contains(&status) {
        let upnp = tree
            .as_ref()
            .and_then(|t| t.value("errorCode"))
            .and_then(|c| c.parse().ok());
        return Err(SonosError::Refused { status, upnp });
    }
    let tree = tree.ok_or(SonosError::Unreadable)?;
    let response = tree
        .find(&format!("{action}Response"))
        .ok_or(SonosError::Unreadable)?;
    Ok(response
        .children
        .iter()
        .map(|c| (c.name.clone(), c.text.clone()))
        .collect())
}

/// `"0:03:21"`, `"00:03:21.000"`, `"NOT_IMPLEMENTED"` to seconds or `None`.
pub fn parse_time(text: Option<&str>) -> Option<f64> {
    let text = text?.trim();
    if text.is_empty() {
        return None;
    }
    let parts: Vec<&str> = text.split(':').filter(|p| !p.is_empty()).collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let s: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Seconds to `H:MM:SS` for `Seek` (`REL_TIME`).
pub fn format_time(seconds: f64) -> String {
    let whole = if seconds.is_finite() {
        seconds.max(0.0).floor() as u64
    } else {
        0
    };
    format!(
        "{}:{:02}:{:02}",
        whole / 3600,
        (whole / 60) % 60,
        whole % 60
    )
}
