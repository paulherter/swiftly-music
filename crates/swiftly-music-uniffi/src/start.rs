//! The start page as an object.

use std::sync::Arc;

use swiftly_music_vm as vm;

use crate::error::CoreError;
use crate::records::{Change, RailsPart, StartIntent, StartStatus};
use crate::transport::CoreTransport;

/// The start page: `send` intents, read the parts, wait on `changed`.
#[derive(uniffi::Object)]
pub struct StartVm {
    vm: vm::StartVm<CoreTransport>,
}

impl StartVm {
    pub(crate) fn wrap(vm: vm::StartVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl StartVm {
    /// The grid and the rails that show something.
    pub fn rails(&self) -> RailsPart {
        RailsPart::from(&*self.vm.rails())
    }

    /// Where the page stands as a whole.
    pub fn status(&self) -> StartStatus {
        StartStatus::clone(&self.vm.status())
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// Plugs in the new releases of the library's artists (before `Load`); send `OutsideChanged` when the
    /// requests become available. Without them "Neu erschienen" shows the library's newest albums.
    pub fn set_outside_new_releases(&self, requests: Arc<crate::requests::RequestsVm>) {
        self.vm.set_outside_new_releases(requests.source());
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: StartIntent) {
        self.vm.send(intent.into());
    }

    /// Returns at once when the view model is newer than `seen`, else waits; the answer names the
    /// parts (`part_start_rails`, `part_start_status`) that changed. Cancelling the Swift `Task`
    /// drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}
