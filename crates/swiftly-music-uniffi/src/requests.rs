//! Asking a Swiftly Engine for music the library lacks, as an object: whether it is possible at all,
//! the catalogue search, the pages outside the library, the status of every item, the lists of requests
//! and what arrived. Invisible while `availability` is not `On`. The search section, the artist's
//! missing releases and "Neu erschienen" of the start page come from the same view model. Its records are
//! shaped with `#[uniffi::remote]`: a mismatch does not compile.

use std::sync::Arc;

use swiftly_music_vm as vm;
pub use swiftly_music_vm::{
    AlbumSearch, OutsideAlbum, OutsideAlbumPage, OutsideAlbumScreen, OutsideArtist,
    OutsideArtistPage, OutsideArtistScreen, OutsideHits, OutsideSection, OutsideTrack,
    RequestArrival, RequestItemState, RequestLists, RequestRow, RequestStatus,
    RequestsAvailability, RequestsIntent, RequestsPart, RequestsSearch,
};

use crate::error::CoreError;
use crate::pages::{OutsideItem, OutsideKind};
use crate::records::Change;
use crate::transport::CoreTransport;

#[uniffi::remote(Record)]
pub struct OutsideTrack {
    pub key: Option<String>,
    pub disc: u32,
    pub index: u32,
    pub title: String,
    pub duration: Option<String>,
    pub in_library: bool,
}

#[uniffi::remote(Record)]
pub struct OutsideAlbum {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub artist_key: Option<String>,
    pub kind_label: Option<String>,
    pub year: Option<i32>,
    pub image_url: Option<String>,
    pub tracks: Vec<OutsideTrack>,
    pub in_library: bool,
    pub library_id: Option<String>,
}

#[uniffi::remote(Record)]
pub struct OutsideSection {
    pub title: String,
    pub items: Vec<OutsideItem>,
}

#[uniffi::remote(Record)]
pub struct OutsideArtist {
    pub key: String,
    pub name: String,
    pub line: Option<String>,
    pub image_url: Option<String>,
    pub sections: Vec<OutsideSection>,
    pub library_id: Option<String>,
}

#[uniffi::remote(Record)]
pub struct OutsideHits {
    pub artists_title: String,
    pub artists: Vec<OutsideItem>,
    pub albums_title: String,
    pub albums: Vec<OutsideItem>,
    pub songs_title: String,
    pub songs: Vec<OutsideItem>,
}

#[uniffi::remote(Enum)]
pub enum OutsideArtistScreen {
    Loading,
    Loaded {
        artist: OutsideArtist,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct OutsideArtistPage {
    pub key: String,
    pub screen: OutsideArtistScreen,
}

#[uniffi::remote(Enum)]
pub enum OutsideAlbumScreen {
    Loading,
    Loaded {
        album: OutsideAlbum,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct OutsideAlbumPage {
    pub key: String,
    pub screen: OutsideAlbumScreen,
}

#[uniffi::remote(Enum)]
pub enum RequestsAvailability {
    Unknown,
    Off,
    On {
        manage: bool,
        auto_approve: bool,
        quota: Option<u32>,
        quota_days: u32,
    },
}

#[uniffi::remote(Enum)]
pub enum RequestStatus {
    Idle,
    Sending,
    Pending,
    Approved,
    Processing,
    PartiallyAvailable,
    Available,
    Declined { reason: Option<String> },
    Failed { reason: Option<String> },
    AskedByOther,
    QuotaReached,
}

#[uniffi::remote(Record)]
pub struct RequestItemState {
    pub key: String,
    pub status: RequestStatus,
    pub label: String,
    pub detail: Option<String>,
    pub can_request: bool,
}

#[uniffi::remote(Enum)]
pub enum RequestsSearch {
    Idle,
    Searching {
        term: String,
        previous: Option<OutsideHits>,
    },
    Results {
        term: String,
        hits: OutsideHits,
    },
    Empty {
        term: String,
        message: String,
    },
    Error {
        term: String,
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct AlbumSearch {
    pub label: String,
    pub term: String,
}

#[uniffi::remote(Record)]
pub struct RequestRow {
    pub id: String,
    pub key: String,
    pub kind: OutsideKind,
    pub title: String,
    pub line: Option<String>,
    pub image_url: Option<String>,
    pub status: RequestStatus,
    pub label: String,
    pub detail: Option<String>,
    pub created_at: Option<i64>,
    pub can_withdraw: bool,
    pub can_decide: bool,
    pub can_retry: bool,
    pub busy: bool,
    #[uniffi(default = None)]
    pub percent: Option<u8>,
    #[uniffi(default = None)]
    pub album_search: Option<AlbumSearch>,
    #[uniffi(default = None)]
    pub person: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum RequestLists {
    Loading,
    Loaded {
        mine: Vec<RequestRow>,
        waiting: Vec<RequestRow>,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct RequestArrival {
    pub key: String,
    pub kind: OutsideKind,
    pub title: String,
    pub line: Option<String>,
    #[uniffi(default = None)]
    pub image_url: Option<String>,
    #[uniffi(default = None)]
    pub library_id: Option<String>,
}

#[uniffi::remote(Record)]
pub struct RequestsPart {
    pub availability: RequestsAvailability,
    pub image_auth: Option<String>,
    pub image_base: Option<String>,
    pub search: RequestsSearch,
    pub artists: Vec<OutsideArtistPage>,
    pub albums: Vec<OutsideAlbumPage>,
    pub states: Vec<RequestItemState>,
    pub lists: RequestLists,
    pub mine_title: String,
    pub waiting_title: String,
    pub empty_text: String,
    pub request_label: String,
    pub withdraw_label: String,
    pub approve_label: String,
    pub decline_label: String,
    pub arrivals: Vec<RequestArrival>,
    pub library_changes: u64,
    pub notice: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum RequestsIntent {
    Check,
    SetTerm { text: String },
    RetrySearch,
    PageOpened,
    PageClosed,
    Refresh,
    OpenArtist { key: String },
    CloseArtist { key: String },
    OpenAlbum { key: String },
    CloseAlbum { key: String },
    RetryPage { key: String },
    Foreground { front: bool },
    Request { key: String },
    Withdraw { id: String },
    Approve { id: String },
    Decline { id: String, reason: Option<String> },
    DismissNotice,
    DismissArrival { key: String },
}

/// Asking for music: `send` intents, read `part`, wait on `changed`.
#[derive(uniffi::Object)]
pub struct RequestsVm {
    vm: vm::RequestsVm<CoreTransport>,
}

impl RequestsVm {
    pub(crate) fn wrap(vm: vm::RequestsVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }

    /// The view model as a source for the other pages.
    pub(crate) fn source(&self) -> Arc<vm::RequestsVm<CoreTransport>> {
        Arc::new(self.vm.clone())
    }
}

#[uniffi::export]
impl RequestsVm {
    /// Everything: availability, search, pages, statuses, lists, arrivals.
    pub fn part(&self) -> RequestsPart {
        RequestsPart::clone(&self.vm.part())
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: RequestsIntent) {
        self.vm.send(intent);
    }

    /// Returns at once when the view model is newer than `seen`, else waits. Cancelling the Swift
    /// `Task` drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}

/// The bit the one part rings.
#[uniffi::export]
pub fn part_requests_view() -> u32 {
    vm::requests_part::VIEW
}
