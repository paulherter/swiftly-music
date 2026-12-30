//! The songs on this computer: runs what the core's download manager asks for (load, stop, delete, list, wake) and tells it
//! how far it is, how much room the disk has and whether there is a network.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use swiftly_desktop::net_watch::{NetworkWatcher as _, SystemWatcher};
use swiftly_music_vm as vm;
use swiftly_net::{HttpRequest, HttpTransport as _, Method, Priority, RequestOptions, Url, scoped};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};

use crate::net::MusicTransport;

/// A running transfer is told about this often at most.
const REPORT: Duration = Duration::from_millis(250);
/// The network is looked at this often, the free space every so many looks.
const PULSE: Duration = Duration::from_secs(5);
const SPACE_EVERY: u32 = 12;

type Vm = vm::SmartDownloadsVm<MusicTransport>;

/// The place of `path` under `root`; `None` for one that leads out of it.
pub fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    (plain && path.components().next().is_some()).then(|| root.join(path))
}

/// Whether the server refused for good: the same request later gets the same answer.
pub fn is_final(status: u16) -> bool {
    (400..500).contains(&status) && !matches!(status, 401 | 403 | 408 | 429)
}

/// The view models that are told about the network.
pub(crate) struct Listeners {
    pub player: vm::PlayerVm<MusicTransport>,
    pub start: vm::StartVm<MusicTransport>,
    pub shelf: vm::LibraryVm<MusicTransport>,
    pub edit: vm::PlaylistEditVm<MusicTransport>,
}

impl Listeners {
    fn network(&self, online: bool) {
        self.player
            .send(vm::PlayerIntent::NetworkChanged(line(online)));
        self.start.send(vm::StartIntent::SetOnline(online));
        self.shelf.send(vm::LibraryIntent::SetOnline { online });
        self.edit.send(vm::PlaylistEditIntent::SetOnline { online });
    }
}

fn line(online: bool) -> vm::Connection {
    if online {
        vm::Connection::Wifi
    } else {
        vm::Connection::None
    }
}

/// The downloads of the account that is signed in. Dropped, every transfer stops.
pub struct Downloads {
    host: Arc<Host>,
    tasks: Vec<JoinHandle<()>>,
}

impl Downloads {
    /// Starts the work for `vm`; the files lie under `root`.
    pub(crate) fn start(
        vm: Vm,
        root: PathBuf,
        transport: MusicTransport,
        handle: &tokio::runtime::Handle,
        sleeper: &Arc<dyn vm::Sleeper>,
        listeners: Listeners,
    ) -> Self {
        vm.follow_listening(sleeper);
        let host = Arc::new(Host {
            vm,
            root,
            transport,
            handle: handle.clone(),
            running: Mutex::default(),
            online: AtomicBool::new(true),
            born: Instant::now(),
        });
        // Weak: the transport outlives the account, and the view model holds the transport.
        let covers = Arc::downgrade(&host);
        host.transport.covers().found_by(move |address| {
            let host = covers.upgrade()?;
            inside(&host.root, &host.vm.stored_cover(address)?)
        });
        let tasks = vec![
            handle.spawn(work(Arc::clone(&host))),
            handle.spawn(pulse(Arc::clone(&host), listeners)),
        ];
        Self { host, tasks }
    }

    /// The view model of the manager.
    pub fn vm(&self) -> &Vm {
        &self.host.vm
    }

    /// Whether there was a network at the last look.
    pub(crate) fn online(&self) -> bool {
        self.host.online.load(Ordering::Relaxed)
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        for (_, running) in self.host.running().drain() {
            running.abort();
        }
    }
}

struct Host {
    vm: Vm,
    root: PathBuf,
    transport: MusicTransport,
    handle: tokio::runtime::Handle,
    running: Mutex<HashMap<u64, AbortHandle>>,
    online: AtomicBool,
    born: Instant,
}

/// Runs the commands in their order, for as long as somebody is signed in.
async fn work(host: Arc<Host>) {
    // The timers end with this task.
    let mut timers = JoinSet::new();
    let mut seen = 0;
    loop {
        for command in host.vm.take_commands() {
            host.run(command, &mut timers);
        }
        while timers.try_join_next().is_some() {}
        seen = host.vm.changed(seen).await.version;
    }
}

/// The network and the free space.
async fn pulse(host: Arc<Host>, listeners: Listeners) {
    use vm::SmartDownloadsIntent as I;
    let mut told = None;
    let mut look = 0_u32;
    loop {
        if look.is_multiple_of(SPACE_EVERY) {
            let root = host.root.clone();
            let free = tokio::task::spawn_blocking(move || {
                swiftly_desktop::live_downloads::free_bytes(&root)
            })
            .await;
            let free = free.ok().and_then(|b| u64::try_from(b).ok());
            host.vm.send(I::SetFreeSpace(free));
        }
        let state = tokio::task::spawn_blocking(|| SystemWatcher.state()).await;
        let online = state.map_or(true, |s| !s.none);
        host.online.store(online, Ordering::Relaxed);
        if told != Some(online) {
            host.vm.send(I::NetworkChanged {
                connection: line(online),
                now: host.now(),
            });
            // The others take it for granted that there is one.
            if told.is_some() || !online {
                listeners.network(online);
            }
            told = Some(online);
        }
        if look == 0 {
            host.vm.send(I::Refresh);
        }
        look = look.wrapping_add(1);
        tokio::time::sleep(PULSE).await;
    }
}

impl Host {
    fn running(&self) -> MutexGuard<'_, HashMap<u64, AbortHandle>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Seconds on a steady clock.
    fn now(&self) -> f64 {
        self.born.elapsed().as_secs_f64()
    }

    fn run(self: &Arc<Self>, command: vm::DownloadCommand, timers: &mut JoinSet<()>) {
        use vm::DownloadCommand as C;
        match command {
            C::Download {
                transfer,
                url,
                path,
                ..
            }
            | C::DownloadCover {
                transfer,
                url,
                path,
                ..
            } => self.fetch(transfer, url, &path),
            C::Cancel { transfer } => {
                if let Some(running) = self.running().remove(&transfer) {
                    running.abort();
                }
            }
            C::Delete { path } => {
                // One that is not there is no error.
                if let Some(file) = inside(&self.root, &path) {
                    let _ = std::fs::remove_file(file);
                }
            }
            C::ListFolder { path } => {
                if let Some(mut files) = inside(&self.root, &path).and_then(|f| listing(&f)) {
                    // What a running transfer writes is no stray.
                    let running: Vec<String> = self.running().keys().map(|t| ending(*t)).collect();
                    files.retain(|f| !running.iter().any(|end| f.name.ends_with(end)));
                    self.vm
                        .send(vm::SmartDownloadsIntent::FolderListed { files });
                }
            }
            C::WakeAt { at } => {
                let host = Arc::clone(self);
                let wait = Duration::try_from_secs_f64((at - self.now()).max(0.0));
                timers.spawn(async move {
                    tokio::time::sleep(wait.unwrap_or_default()).await;
                    let now = host.now();
                    host.vm.send(vm::SmartDownloadsIntent::Tick { now });
                });
            }
            // The core handles these itself.
            C::Save | C::Notice(_) => {}
        }
    }

    fn fetch(self: &Arc<Self>, transfer: u64, url: String, path: &str) {
        let Some(file) = inside(&self.root, path) else {
            self.vm.send(vm::SmartDownloadsIntent::TransferFailed {
                transfer,
                permanent: true,
            });
            return;
        };
        let host = Arc::clone(self);
        // Held until the task is known, so that a quick one does not leave its entry behind.
        let mut running = self.running();
        let task = self.handle.spawn(scoped(
            RequestOptions::with_priority(Priority::Background),
            async move {
                let got = host.load(transfer, &url, &file).await;
                host.running().remove(&transfer);
                host.vm.send(match got {
                    Ok(size) => vm::SmartDownloadsIntent::TransferFinished { transfer, size },
                    Err(Failed { permanent }) => vm::SmartDownloadsIntent::TransferFailed {
                        transfer,
                        permanent,
                    },
                });
            },
        ));
        running.insert(transfer, task.abort_handle());
    }

    /// Loads into a file beside its place and moves it there once it is whole.
    async fn load(&self, transfer: u64, url: &str, file: &Path) -> Result<u64, Failed> {
        let url = Url::parse(url).map_err(|_| Failed { permanent: true })?;
        let request = HttpRequest::new(Method::Get, url);
        let mut answer = self
            .transport
            .send_stream(request)
            .await
            .map_err(|_| Failed::LATER)?;
        if !(200..300).contains(&answer.status) {
            return Err(Failed {
                permanent: is_final(answer.status),
            });
        }
        let header = |name: &str| {
            answer
                .headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim())
        };
        // Of a packed answer the length says nothing about the file.
        let total = match header("content-encoding") {
            None | Some("identity") => header("content-length").and_then(|v| v.parse::<u64>().ok()),
            Some(_) => None,
        };
        let (part, mut out) = Part::beside(file, transfer).map_err(|_| Failed::LATER)?;
        let mut done = 0_u64;
        let mut told = Instant::now();
        while let Some(chunk) = answer.body.next().await {
            let chunk = chunk.map_err(|_| Failed::LATER)?;
            out.write_all(&chunk).map_err(|_| Failed::LATER)?;
            done += chunk.len() as u64;
            if told.elapsed() >= REPORT {
                told = Instant::now();
                self.vm.send(vm::SmartDownloadsIntent::TransferProgress {
                    transfer,
                    done,
                    total,
                });
            }
        }
        // A line that broke is an end too.
        if done == 0 || total.is_some_and(|t| t != done) {
            return Err(Failed::LATER);
        }
        out.flush().map_err(|_| Failed::LATER)?;
        drop(out);
        std::fs::rename(&part.0, file).map_err(|_| Failed::LATER)?;
        Ok(done)
    }
}

/// Why nothing came.
struct Failed {
    permanent: bool,
}

impl Failed {
    const LATER: Self = Self { permanent: false };
}

/// How the file of a transfer ends until it is whole; the core takes such an ending for a half-loaded file.
fn ending(transfer: u64) -> String {
    format!(".{transfer}.part")
}

/// A half-loaded file; it goes with the transfer that writes it.
struct Part(PathBuf);

impl Part {
    fn beside(file: &Path, transfer: u64) -> std::io::Result<(Self, std::fs::File)> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut name = file.as_os_str().to_owned();
        name.push(ending(transfer));
        let part = Self(PathBuf::from(name));
        let out = std::fs::File::create(&part.0)?;
        Ok((part, out))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        // Already moved to its place when all went well.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The files of a folder. One that does not exist yet is empty; one that cannot be read has no answer.
fn listing(folder: &Path) -> Option<Vec<vm::DiskFile>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        let meta = entry.metadata().ok()?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if meta.is_file() {
            files.push(vm::DiskFile {
                name,
                size: meta.len(),
            });
        }
    }
    Some(files)
}
