//! The sign-in flow as an object.

use std::sync::Arc;

use swiftly_music_vm as vm;

use crate::error::CoreError;
use crate::records::{Change, SignInIntent, SignInView};
use crate::transport::CoreTransport;

/// The sign-in flow: `send` intents, read `view`, wait on `changed`.
#[derive(uniffi::Object)]
pub struct SignInVm {
    vm: vm::SignInVm<CoreTransport>,
}

impl SignInVm {
    pub(crate) fn wrap(vm: vm::SignInVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl SignInVm {
    /// What the screen shows now, every text ready.
    pub fn view(&self) -> SignInView {
        SignInView::clone(&self.vm.view())
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: SignInIntent) {
        self.vm.send(intent);
    }

    /// Returns at once when the view model is newer than `seen`, else waits. Cancelling the Swift
    /// `Task` drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}
