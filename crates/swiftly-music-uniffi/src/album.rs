//! One album page as an object.

use std::sync::Arc;

use swiftly_music_vm as vm;

use crate::error::CoreError;
use crate::records::{AlbumIntent, AlbumView, Change, CoverTint};
use crate::transport::CoreTransport;

/// One album page: `send` intents, read `view`, wait on `changed`.
#[derive(uniffi::Object)]
pub struct AlbumVm {
    vm: vm::AlbumVm<CoreTransport>,
}

impl AlbumVm {
    pub(crate) fn wrap(vm: vm::AlbumVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl AlbumVm {
    /// The whole screen.
    pub fn view(&self) -> AlbumView {
        AlbumView::from(&*self.vm.view())
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: AlbumIntent) {
        self.vm.send(intent.into());
    }

    /// The album's cover was decoded (`width * height` RGBA pixels): computes its tint and rings
    /// the view. `None` if the buffer does not fit the size.
    pub fn cover_seen(&self, rgba: Vec<u8>, width: u32, height: u32) -> Option<CoverTint> {
        self.vm
            .cover_seen(
                &rgba,
                usize::try_from(width).ok()?,
                usize::try_from(height).ok()?,
            )
            .map(CoverTint::from)
    }

    /// Returns at once when the view model is newer than `seen`, else waits. Cancelling the Swift
    /// `Task` drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}
