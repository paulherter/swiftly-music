//! Smart downloads as an object: the page "Smart Downloads" and the download manager under it.
//!
//! The picker values (`SmartBudget`, `SmartKind`, `SmartKinds`, `SmartSettings`) are shaped with
//! `#[uniffi::remote]`; the view and the host's reports are mirrored here because they carry
//! `usize` counts and the network line, which UniFFI has no type for.

use std::sync::Arc;

use swiftly_music_vm as vm;
pub use swiftly_music_vm::{SmartBudget, SmartKind, SmartKinds, SmartSettings};

use crate::error::CoreError;
use crate::records::{Change, CollectionRef};
use crate::transport::CoreTransport;

#[uniffi::remote(Enum)]
pub enum SmartBudget {
    Off,
    Gb5,
    Gb10,
    Gb25,
    Gb50,
    Gb100,
}

#[uniffi::remote(Enum)]
pub enum SmartKind {
    Favourites,
    Recent,
    Frequent,
    New,
}

#[uniffi::remote(Record)]
pub struct SmartKinds {
    pub favourites: bool,
    pub recent: bool,
    pub frequent: bool,
    pub new: bool,
}

#[uniffi::remote(Record)]
pub struct SmartSettings {
    pub budget: SmartBudget,
    pub kinds: SmartKinds,
}

/// Where the smart downloads are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SmartDownloadsState {
    /// Switched off.
    Off,
    /// Asking the server and choosing songs.
    Planning,
    /// Songs load.
    Downloading {
        /// Songs on the device.
        done: u32,
        /// Songs chosen.
        total: u32,
        /// Bytes the smart songs take.
        bytes: u64,
    },
    /// Everything chosen is on the device.
    UpToDate,
    /// Waits for Wi-Fi (or any network).
    PausedNoWifi,
    /// Stopped: under 2 GB free.
    PausedLowDisk,
    /// The plan could not be made; the next refresh tries again.
    Error,
}

impl From<vm::SmartState> for SmartDownloadsState {
    fn from(s: vm::SmartState) -> Self {
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        match s {
            vm::SmartState::Off => Self::Off,
            vm::SmartState::Planning => Self::Planning,
            vm::SmartState::Downloading { done, total, bytes } => Self::Downloading {
                done: n(done),
                total: n(total),
                bytes,
            },
            vm::SmartState::UpToDate => Self::UpToDate,
            vm::SmartState::PausedNoWifi => Self::PausedNoWifi,
            vm::SmartState::PausedLowDisk => Self::PausedLowDisk,
            vm::SmartState::Error => Self::Error,
        }
    }
}

/// One size of the picker.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmartBudgetChoice {
    pub budget: SmartBudget,
    /// "Aus", "5 GB" ...
    pub label: String,
    pub selected: bool,
}

/// One kind of songs, a switch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmartKindChoice {
    pub kind: SmartKind,
    pub label: String,
    pub on: bool,
}

/// The page "Smart Downloads".
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SmartDownloadsView {
    pub title: String,
    pub state: SmartDownloadsState,
    /// The state in words.
    pub status: String,
    pub settings: SmartSettings,
    pub budget_choices: Vec<SmartBudgetChoice>,
    pub kind_choices: Vec<SmartKindChoice>,
    /// The budget in bytes, 0 when off.
    pub budget_bytes: u64,
    /// Bytes the smart songs take.
    pub auto_bytes: u64,
    /// Bytes of the user's own downloads: information only, never part of the budget.
    pub manual_bytes: u64,
    /// Everything on the device (own and smart): the storage line of the settings.
    pub used_bytes: u64,
    /// "Speicher".
    pub used_label: String,
    /// A notice for the user ("Nicht genug Speicherplatz."), until `DismissNotice`.
    pub notice: Option<String>,
    pub songs_done: u32,
    pub songs_total: u32,
    /// `auto_bytes` of `budget_bytes`, 0..=1.
    pub fraction: f64,
    /// "Eigene Downloads".
    pub manual_label: String,
    pub footer: String,
    /// "Was geladen wird".
    pub kinds_title: String,
    /// "Speichergrenze".
    pub budget_title: String,
}

impl From<&vm::SmartDownloadsView> for SmartDownloadsView {
    fn from(v: &vm::SmartDownloadsView) -> Self {
        let n = |x: usize| u32::try_from(x).unwrap_or(u32::MAX);
        Self {
            title: v.title.clone(),
            state: v.state.into(),
            status: v.status.clone(),
            settings: v.settings,
            budget_choices: v
                .budget_choices
                .iter()
                .map(|c| SmartBudgetChoice {
                    budget: c.budget,
                    label: c.label.clone(),
                    selected: c.selected,
                })
                .collect(),
            kind_choices: v
                .kind_choices
                .iter()
                .map(|c| SmartKindChoice {
                    kind: c.kind,
                    label: c.label.clone(),
                    on: c.on,
                })
                .collect(),
            budget_bytes: v.budget_bytes,
            auto_bytes: v.auto_bytes,
            manual_bytes: v.manual_bytes,
            used_bytes: v.used_bytes,
            used_label: v.used_label.clone(),
            notice: v.notice.clone(),
            songs_done: n(v.songs_done),
            songs_total: n(v.songs_total),
            fraction: v.fraction,
            manual_label: v.manual_label.clone(),
            footer: v.footer.clone(),
            kinds_title: v.kinds_title.clone(),
            budget_title: v.budget_title.clone(),
        }
    }
}

/// The network line the device is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NetworkKind {
    Wifi,
    Cellular,
    None,
}

impl From<NetworkKind> for vm::Connection {
    fn from(k: NetworkKind) -> Self {
        match k {
            NetworkKind::Wifi => Self::Wifi,
            NetworkKind::Cellular => Self::Cellular,
            NetworkKind::None => Self::None,
        }
    }
}

/// What the screen and the host tell the view model.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SmartDownloadsIntent {
    /// Plan again: at start, after a song was heard, after the user's downloads changed.
    Refresh,
    /// The device's free bytes; below 2 GB loading pauses.
    SetFreeSpace { bytes: Option<u64> },
    /// The network changed; `now` is seconds on a steady clock.
    NetworkChanged { connection: NetworkKind, now: f64 },
    /// The timer of a `WakeAt` command fired.
    Tick { now: f64 },
    /// A transfer got further.
    TransferProgress {
        transfer: u64,
        done: u64,
        total: Option<u64>,
    },
    /// A transfer finished and the file lies at its path.
    TransferFinished { transfer: u64, size: u64 },
    /// A transfer failed: `permanent` when the server refused, else the line broke.
    TransferFailed { transfer: u64, permanent: bool },
    /// A loaded file is gone from the disk.
    FileMissing { track_id: String },
    /// The answer to `ListFolder`: the files in that folder. Send it only when the listing worked.
    FolderListed { files: Vec<DiskFile> },
    /// Transfers of an earlier run of the app that the system still loads: transfer and path as in
    /// the `Download` that started them. Send it right before `FolderListed`: what is still wanted
    /// goes on (its reports are heard), for the rest a `Cancel` follows.
    TransfersAlive { transfers: Vec<LiveTransfer> },
    /// The app went to the background (`true`) or came back. In the background a whole batch of
    /// songs is handed out at once, so the system need not wake the app for every one.
    Background { on: bool },
    /// The system loads for the host, also while the app sleeps (a background `URLSession`): the
    /// user's own songs are handed out as a batch in the front already, because a transfer that
    /// begins in the background runs only when the system finds it convenient. Send it once, at
    /// start; a host that loads by itself leaves it out and gets one song at a time.
    HandAhead { on: bool },
    /// "Alles Geladene entfernen": deletes every loaded file (the user's own and the smart ones) and
    /// stops the transfers; run the `Delete` commands that follow. The smart budget stays as set and
    /// the smart set is planned again only with the next `Refresh`.
    RemoveAll,
    /// "Laden" on an album or a playlist: the server is asked for its tracks, then it loads.
    DownloadCollection { reference: CollectionRef },
    /// "Laden" in a song's menu: the song loads on its own.
    DownloadSong { id: String },
    /// "Download entfernen" on an album or a playlist (`CollectionRef.key`, e.g. `album:a1`).
    RemoveCollection { key: String },
    /// "Download entfernen" on a song loaded on its own.
    RemoveSong { id: String },
    /// The notice was read.
    DismissNotice,
}

/// A transfer the system still runs after a restart of the app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LiveTransfer {
    /// The transfer of its `Download` command.
    pub transfer: u64,
    /// The path of its `Download` command.
    pub path: String,
}

/// One file the host found in a folder it was asked to list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiskFile {
    /// The file name, no folder.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

impl From<SmartDownloadsIntent> for vm::SmartDownloadsIntent {
    fn from(i: SmartDownloadsIntent) -> Self {
        match i {
            SmartDownloadsIntent::Refresh => Self::Refresh,
            SmartDownloadsIntent::SetFreeSpace { bytes } => Self::SetFreeSpace(bytes),
            SmartDownloadsIntent::NetworkChanged { connection, now } => Self::NetworkChanged {
                connection: connection.into(),
                now,
            },
            SmartDownloadsIntent::Tick { now } => Self::Tick { now },
            SmartDownloadsIntent::TransferProgress {
                transfer,
                done,
                total,
            } => Self::TransferProgress {
                transfer,
                done,
                total,
            },
            SmartDownloadsIntent::TransferFinished { transfer, size } => {
                Self::TransferFinished { transfer, size }
            }
            SmartDownloadsIntent::TransferFailed {
                transfer,
                permanent,
            } => Self::TransferFailed {
                transfer,
                permanent,
            },
            SmartDownloadsIntent::FileMissing { track_id } => Self::FileMissing { track_id },
            SmartDownloadsIntent::RemoveAll => Self::RemoveAll,
            SmartDownloadsIntent::DownloadCollection { reference } => {
                Self::DownloadCollection { reference }
            }
            SmartDownloadsIntent::DownloadSong { id } => Self::DownloadSong { id },
            SmartDownloadsIntent::RemoveCollection { key } => Self::RemoveCollection { key },
            SmartDownloadsIntent::RemoveSong { id } => Self::RemoveSong { id },
            SmartDownloadsIntent::DismissNotice => Self::DismissNotice,
            SmartDownloadsIntent::TransfersAlive { transfers } => Self::TransfersAlive {
                transfers: transfers
                    .into_iter()
                    .map(|t| (t.transfer, t.path))
                    .collect(),
            },
            SmartDownloadsIntent::Background { on } => Self::Background(on),
            SmartDownloadsIntent::HandAhead { on } => Self::HandAhead(on),
            SmartDownloadsIntent::FolderListed { files } => Self::FolderListed {
                files: files
                    .into_iter()
                    .map(|f| vm::DiskFile {
                        name: f.name,
                        size: f.size,
                    })
                    .collect(),
            },
        }
    }
}

/// What the host has to run. Paths are relative to the app's data folder.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum DownloadCommand {
    /// Load `url` to `path`; without `allow_cellular` not over mobile data. Report with
    /// `TransferProgress`, `TransferFinished` or `TransferFailed`.
    Download {
        transfer: u64,
        url: String,
        path: String,
        allow_cellular: bool,
    },
    /// Load a cover picture the same way.
    DownloadCover {
        transfer: u64,
        url: String,
        path: String,
        allow_cellular: bool,
    },
    /// Stop this transfer and drop what it has; it reports nothing more.
    Cancel { transfer: u64 },
    /// Delete this file; a file that is not there is no error.
    Delete { path: String },
    /// Send `Tick` at this time on the steady clock.
    WakeAt { at: f64 },
    /// List the regular files of this folder (relative to the data folder, no sub folders) with
    /// their sizes and answer with `FolderListed`; when the folder does not exist, answer with an
    /// empty list; when it cannot be read, do not answer.
    ListFolder { path: String },
}

fn command(c: vm::DownloadCommand) -> Option<DownloadCommand> {
    Some(match c {
        vm::DownloadCommand::Download {
            transfer,
            url,
            path,
            allow_cellular,
        } => DownloadCommand::Download {
            transfer,
            url,
            path,
            allow_cellular,
        },
        vm::DownloadCommand::DownloadCover {
            transfer,
            url,
            path,
            allow_cellular,
        } => DownloadCommand::DownloadCover {
            transfer,
            url,
            path,
            allow_cellular,
        },
        vm::DownloadCommand::Cancel { transfer } => DownloadCommand::Cancel { transfer },
        vm::DownloadCommand::Delete { path } => DownloadCommand::Delete { path },
        vm::DownloadCommand::WakeAt { at } => DownloadCommand::WakeAt { at },
        vm::DownloadCommand::ListFolder { path } => DownloadCommand::ListFolder { path },
        vm::DownloadCommand::Save | vm::DownloadCommand::Notice(_) => return None,
    })
}

/// Smart downloads and the download manager under them.
#[derive(uniffi::Object)]
pub struct SmartDownloadsVm {
    vm: vm::SmartDownloadsVm<CoreTransport>,
}

impl SmartDownloadsVm {
    pub(crate) fn wrap(vm: vm::SmartDownloadsVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl SmartDownloadsVm {
    /// The whole page.
    pub fn view(&self) -> SmartDownloadsView {
        SmartDownloadsView::from(&*self.vm.view())
    }

    /// The version; moves when the view changed or commands wait for the host.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent or a report of the host. Never blocks.
    pub fn send(&self, intent: SmartDownloadsIntent) {
        self.vm.send(intent.into());
    }

    /// Where the cover for the picture at this server address lies on the device, relative to the app's
    /// data folder; `None` when it is not there. Ask when the picture itself did not load.
    pub fn stored_cover(&self, address: String) -> Option<String> {
        self.vm.stored_cover(&address)
    }

    /// The commands the host has to run now, in order.
    pub fn take_commands(&self) -> Vec<DownloadCommand> {
        self.vm
            .take_commands()
            .into_iter()
            .filter_map(command)
            .collect()
    }

    /// Returns at once when newer than `seen`, else waits (`part_smart_downloads`).
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}

/// Bit of `Change.parts` of `SmartDownloadsVm::changed`.
#[uniffi::export]
pub fn part_smart_downloads() -> u32 {
    vm::smart_downloads_part::VIEW
}
