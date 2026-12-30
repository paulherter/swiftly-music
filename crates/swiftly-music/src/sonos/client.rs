//! The SOAP client: the calls of [`super::calls`] over the [`HttpTransport`] seam to port 1400,
//! and the loop that carries out the commands of the control machine. No address that goes
//! through here is logged: the ones to the server carry the access token.

use std::collections::VecDeque;
use std::sync::Arc;

use swiftly_net::{HttpRequest, HttpTransport, Method, Url};

use super::calls;
use super::control::{Command, Control, Event, Notice};
use super::rules::Status;
use super::soap::{REQUEST_TIMEOUT, Reply, Request, SonosError, parse_reply};
use super::topology::{Description, Group, parse_groups};
use super::volume::clamp;

/// Sends one call to the speaker at `base` and reads the answer. A call that did not get through
/// is [`SonosError::Unreachable`].
pub async fn send<T: HttpTransport>(
    transport: &T,
    base: &Url,
    request: &Request,
) -> Result<Reply, SonosError> {
    let response = transport
        .send(request.http(base))
        .await
        .map_err(|_| SonosError::Unreachable)?;
    parse_reply(&response.body, response.status, &request.action)
}

/// **Carries out the machine.** Feeds `event`, sends every [`Command::Send`] to its speaker, feeds
/// the answer back and collects what the app should hear. `now` is the time in seconds.
pub async fn drive<T: HttpTransport>(
    transport: &T,
    control: &mut Control,
    event: Event,
    now: f64,
) -> Vec<Notice> {
    let mut notices = Vec::new();
    let mut work: VecDeque<Command> = control.handle(event).into();
    while let Some(command) = work.pop_front() {
        match command {
            Command::Tell(notice) => notices.push(notice),
            Command::Send { token, to, request } => {
                let result = send(transport, &to.base, &request).await;
                work.extend(control.handle(Event::Answer { token, result, now }));
            }
        }
    }
    notices
}

/// One speaker, asked directly: who it is, the groups it knows, its volume, joining and leaving.
/// Playback goes through [`Control`] and [`drive`], not through here.
pub struct SonosClient<T: HttpTransport> {
    transport: Arc<T>,
    base: Url,
}

impl<T: HttpTransport> SonosClient<T> {
    /// A client for the speaker at `base` (`http://ip:1400`).
    pub fn new(transport: Arc<T>, base: Url) -> Self {
        Self { transport, base }
    }

    /// Where the speaker answers.
    pub fn base(&self) -> &Url {
        &self.base
    }

    /// Sends one call.
    pub async fn call(&self, request: &Request) -> Result<Reply, SonosError> {
        send(&*self.transport, &self.base, request).await
    }

    /// Who are you: `xml/device_description.xml`.
    pub async fn description(&self) -> Result<Description, SonosError> {
        let url = self
            .base
            .join("xml/device_description.xml")
            .map_err(|_| SonosError::Unreachable)?;
        let mut request = HttpRequest::new(Method::Get, url);
        request.timeout = Some(REQUEST_TIMEOUT);
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|_| SonosError::Unreachable)?;
        Description::parse(&response.body).ok_or(SonosError::Unreadable)
    }

    /// All groups of the household: every speaker knows them.
    pub async fn groups(&self) -> Result<Vec<Group>, SonosError> {
        let reply = self.call(&calls::zone_group_state()).await?;
        Ok(parse_groups(
            reply.get("ZoneGroupState").map_or("", String::as_str),
        ))
    }

    /// Transport, position and loaded addresses in one go.
    pub async fn status(&self) -> Result<Status, SonosError> {
        let transport = self.call(&calls::transport_info()).await?;
        let position = self.call(&calls::position_info()).await?;
        let media = self.call(&calls::media_info()).await?;
        Ok(Status::from_replies(&transport, &position, &media))
    }

    /// The volume of this speaker, 0 to 100.
    pub async fn volume(&self) -> Result<i32, SonosError> {
        let reply = self.call(&calls::get_volume()).await?;
        Ok(reply
            .get("CurrentVolume")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0))
    }

    /// Sets the volume of this speaker, clamped to 0 to 100.
    pub async fn set_volume(&self, value: i32) -> Result<(), SonosError> {
        self.call(&calls::set_volume(clamp(value)))
            .await
            .map(|_| ())
    }

    /// The volume of the whole group, only at the coordinator.
    pub async fn group_volume(&self) -> Result<i32, SonosError> {
        let reply = self.call(&calls::get_group_volume()).await?;
        Ok(reply
            .get("CurrentVolume")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0))
    }

    /// Sets the volume of the whole group: a snapshot first, so Sonos spreads the change in the
    /// ratio of the single volumes.
    pub async fn set_group_volume(&self, value: i32) -> Result<(), SonosError> {
        self.call(&calls::snapshot_group_volume()).await?;
        self.call(&calls::set_group_volume(clamp(value)))
            .await
            .map(|_| ())
    }

    /// Brings this speaker into the group of `coordinator`; it plays what the coordinator plays.
    pub async fn join(&self, coordinator: &str) -> Result<(), SonosError> {
        self.call(&calls::join(coordinator)).await.map(|_| ())
    }

    /// Leaves the group; the speaker stands alone and quiet. For the coordinator of a group that
    /// plays our music use [`Event::Delegate`] first.
    pub async fn standalone(&self) -> Result<(), SonosError> {
        self.call(&calls::standalone()).await.map(|_| ())
    }
}
