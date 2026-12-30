//! The car's browse tree as an object (CarPlay on iOS, Android Auto later): `root()` for the tabs,
//! `list(node)` for one list, `send` intents, wait on `changed`. The records are shaped here with
//! `#[uniffi::remote]` (a mismatch does not compile).

use std::sync::Arc;

use swiftly_music_vm as vm;
pub use swiftly_music_vm::{
    AutoBook, AutoIntent, AutoLimits, AutoListState, AutoListView, AutoNode, AutoNodeKind,
    AutoRoot, AutoTab, AutoTabIcon,
};

use crate::error::CoreError;
use crate::records::Change;
use crate::transport::CoreTransport;

#[uniffi::remote(Record)]
pub struct AutoLimits {
    pub max_tabs: u32,
    pub max_items: u32,
    pub artwork_px: u32,
}

#[uniffi::remote(Enum)]
pub enum AutoTabIcon {
    Start,
    Library,
    Downloaded,
}

#[uniffi::remote(Record)]
pub struct AutoTab {
    pub id: String,
    pub title: String,
    pub icon: AutoTabIcon,
}

#[uniffi::remote(Record)]
pub struct AutoRoot {
    pub tabs: Vec<AutoTab>,
    pub online: bool,
    pub notice: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum AutoNodeKind {
    Folder,
    Song,
    Shuffle,
    PageBack,
    PageNext,
}

#[uniffi::remote(Record)]
pub struct AutoBook {
    pub duration_secs: u64,
    pub year: Option<i32>,
    pub parts: u32,
    pub progress_secs: u64,
    pub finished: bool,
    pub resume_part: Option<u32>,
}

#[uniffi::remote(Record)]
pub struct AutoNode {
    pub book: Option<AutoBook>,
    pub id: String,
    pub kind: AutoNodeKind,
    pub title: String,
    pub subtitle: Option<String>,
    pub artwork_url: Option<String>,
    pub playing: bool,
    pub explicit: bool,
    pub playable: bool,
}

#[uniffi::remote(Enum)]
pub enum AutoListState {
    Loading,
    Ready {
        nodes: Vec<AutoNode>,
        page: u32,
        device_only: bool,
    },
    Empty {
        title: String,
        text: String,
    },
    Offline {
        title: String,
        text: String,
        retry_label: String,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct AutoListView {
    pub node: String,
    pub title: String,
    pub state: AutoListState,
}

#[uniffi::remote(Enum)]
pub enum AutoIntent {
    Open {
        node: String,
    },
    Retry {
        node: String,
    },
    Play {
        node: String,
    },
    SetLimits {
        limits: AutoLimits,
    },
    SetOnline {
        online: bool,
    },
    SetPlaying {
        track_id: Option<String>,
        collection: Option<String>,
    },
    Reset,
}

/// The tree the car shows: send `SetLimits` and `SetOnline` first, then `Open` for what shows.
#[derive(uniffi::Object)]
pub struct AutoBrowseVm {
    vm: vm::AutoBrowseVm<CoreTransport>,
}

impl AutoBrowseVm {
    pub(crate) fn wrap(vm: vm::AutoBrowseVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl AutoBrowseVm {
    /// The tabs.
    pub fn root(&self) -> AutoRoot {
        self.vm.root()
    }

    /// One list as it shows now (a node nobody opened is loading).
    pub fn list(&self, node: String) -> AutoListView {
        self.vm.list(&node)
    }

    /// The version of the tree.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: AutoIntent) {
        self.vm.send(intent);
    }

    /// Returns at once when the tree is newer than `seen`, else waits. Cancelling the Swift `Task`
    /// drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}
