//! What every request of the core passes before it goes out. The Music core has a file of the same name of its own, because
//! it has no Seerr.

use std::ops::Deref;
use std::sync::Arc;

use swiftly_net::{ErrorKind, HttpRequest, Timer};
use swiftly_seerr::MovedSessions;

use crate::transport::CoreTimer;

/// The Seerr sessions that wait for their move, or are not used over http any more.
#[derive(Clone, Default)]
pub(crate) struct RequestGate(Arc<MovedSessions>);

impl RequestGate {
    /// Nothing: here the hosts add the user's own headers.
    pub(crate) fn dress(_request: &mut HttpRequest) {}

    /// Lets the request through, waits or refuses it.
    pub(crate) async fn settle(&self, request: &mut HttpRequest) -> Result<(), ErrorKind> {
        self.0
            .settle(request, || CoreTimer.sleep(swiftly_seerr::MOVE_WAIT))
            .await
    }
}

impl Deref for RequestGate {
    type Target = Arc<MovedSessions>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
