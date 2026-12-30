//! The core against real server software of our own: genres, approving another device by Quick Connect,
//! and a server that goes silent or away. Never runs by default; a script starts throwaway servers on
//! this machine, fills them with tones and calls
//! `real_servers --ignored --nocapture --exact the_core_works_with_this_server` once per server.
//!
//! The REAL core and the REAL engine run, through the same surface the apps use. The server is steered
//! by `CHECK_CTL <word>`: `pause`, `resume`, `stop`, `start` (returns when it answers), `qc-off`, `qc-on`, `music-on`, `music-off`,
//! `second` (makes a second user, same password), `hearts:<user>` (the titles of the songs that user has a heart on),
//! and `code`, which prints the Quick Connect code of a device that waits.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::panic
)]

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swiftly_music_uniffi::{
    AlbumIntent, AlbumScreen, Connection, DeviceApprovalVm, Heart, HttpClient, HttpFailure,
    KeyValueStore, MusicCore, MusicPlatform, MusicSettingsIntent, NetHeader, NetMethod, NetRequest,
    NetResponse, PcmFormat, PcmReader, PcmSink, PlayState, PlayerIntent, PlayerVm, SecretError,
    SecretStore, SignInIntent, SignInStep, SleepChoice, StartIntent, StartStatus, StreamHttp,
    StreamSink,
};
use swiftly_music_vm::{
    DeviceApprovalIntent, DeviceApprovalStep, GenreIntent, GenreScreen, LibraryIntent, ListEnd,
    RequestsAvailability, RequestsIntent, SearchIntent, SearchScreen,
};

const WRONG_OR_EXPIRED: &str = "Der Code ist abgelaufen oder falsch.";

// ---- the host

struct Platform(PathBuf);
impl MusicPlatform for Platform {
    fn device_name(&self) -> String {
        "Server check".to_owned()
    }
    fn log(&self, _line: String) {}
    fn data_dir(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

#[derive(Default)]
struct Memory(Mutex<HashMap<String, Vec<u8>>>);
impl SecretStore for Memory {
    fn get(&self, name: String) -> Result<Option<String>, SecretError> {
        let found = self.0.lock().unwrap().get(&name).cloned();
        Ok(found.and_then(|v| String::from_utf8(v).ok()))
    }
    fn set(&self, name: String, value: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(name, value.into_bytes());
        Ok(())
    }
    fn remove(&self, name: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(&name);
        Ok(())
    }
}
impl KeyValueStore for Memory {
    fn get(&self, key: String) -> Option<Vec<u8>> {
        self.0.lock().unwrap().get(&key).cloned()
    }
    fn set(&self, key: String, value: Vec<u8>) {
        self.0.lock().unwrap().insert(key, value);
    }
    fn remove(&self, key: String) {
        self.0.lock().unwrap().remove(&key);
    }
}

struct Http {
    client: swiftly_net::ReqwestTransport,
    /// The core's runtime has no IO driver (the real host does the HTTP): reqwest runs here.
    io: &'static tokio::runtime::Runtime,
}

/// The request for the test's own client; nothing but the server under test is ever asked.
fn to_send(request: &NetRequest) -> Option<swiftly_net::HttpRequest> {
    use swiftly_net::{HttpRequest, Method, Url};
    let method = match request.method {
        NetMethod::Get => Method::Get,
        NetMethod::Post => Method::Post,
        NetMethod::Put => Method::Put,
        NetMethod::Delete => Method::Delete,
        NetMethod::Patch => Method::Patch,
    };
    let url = Url::parse(&request.url).unwrap();
    if url.host_str() != Some("127.0.0.1") {
        return None;
    }
    let mut req = HttpRequest::new(method, url);
    for h in &request.headers {
        req.set_header(&h.name, &h.value);
    }
    req.body = request.body.clone();
    Some(req)
}

/// The streaming half of the host, as the iPhone has it.
struct Pour {
    client: swiftly_net::ReqwestTransport,
    io: &'static tokio::runtime::Runtime,
    running: Mutex<HashMap<u64, tokio::task::AbortHandle>>,
    last: AtomicU64,
}

impl StreamHttp for Pour {
    fn open(&self, request: NetRequest, sink: Arc<StreamSink>) -> u64 {
        use swiftly_net::{ErrorKind, HttpTransport};
        fn code(error: &ErrorKind) -> i32 {
            match error {
                ErrorKind::Network { code } => *code,
                _ => -1,
            }
        }
        let id = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(req) = to_send(&request) else {
            sink.fail(-1003, String::new());
            return id;
        };
        let client = self.client.clone();
        let task = self.io.spawn(async move {
            let mut answer = match client.send_stream(req).await {
                Ok(answer) => answer,
                Err(e) => return sink.fail(code(&e), String::new()),
            };
            let headers = std::mem::take(&mut answer.headers).into_iter();
            sink.head(
                answer.status,
                headers
                    .map(|(name, value)| NetHeader { name, value })
                    .collect(),
                None,
            );
            while let Some(piece) = answer.next_chunk().await {
                match piece {
                    Ok(piece) => sink.chunk(piece),
                    Err(e) => return sink.fail(code(&e), String::new()),
                }
            }
            sink.finish();
        });
        self.running.lock().unwrap().insert(id, task.abort_handle());
        id
    }
    fn cancel(&self, id: u64) {
        if let Some(task) = self.running.lock().unwrap().remove(&id) {
            task.abort();
        }
    }
}

#[async_trait::async_trait]
impl HttpClient for Http {
    async fn send(&self, request: NetRequest) -> Result<NetResponse, HttpFailure> {
        use swiftly_net::{ErrorKind, HttpTransport};
        let Some(req) = to_send(&request) else {
            return Err(HttpFailure::Network { code: -1003 });
        };
        let client = self.client.clone();
        let sent = self.io.spawn(async move { client.send(req).await }).await;
        match sent.expect("io task") {
            Ok(r) => Ok(NetResponse {
                status: r.status,
                headers: r
                    .headers
                    .iter()
                    .map(|(k, v)| NetHeader {
                        name: k.clone(),
                        value: v.clone(),
                    })
                    .collect(),
                body: r.body,
                url: None,
            }),
            // The codes an iPhone gives: refused -1004, dropped -1005, silent -1001.
            Err(ErrorKind::Network { code }) => Err(HttpFailure::Network { code }),
            Err(_) => Err(HttpFailure::Network { code: -1 }),
        }
    }
}

/// Takes the sound at the pace of an ear: 20 ms of it every 20 ms.
#[derive(Default)]
struct Ear {
    reader: Mutex<Option<Arc<PcmReader>>>,
    playing: AtomicBool,
    /// The last second of the left channel, and its rate.
    heard: Mutex<(VecDeque<f32>, u32)>,
}

impl PcmSink for Ear {
    fn start(&self, _format: PcmFormat, reader: Arc<PcmReader>) {
        self.reader.lock().unwrap().replace(reader);
    }
    fn stop(&self) {
        self.reader.lock().unwrap().take();
    }
    fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::SeqCst);
    }
    fn flush(&self) {}
    fn buffered_seconds(&self) -> f64 {
        0.0
    }
}

impl Ear {
    /// The pitch of the last second.
    fn pitch(&self) -> f64 {
        let heard = self.heard.lock().unwrap();
        let sound: Vec<f32> = heard.0.iter().copied().collect();
        let up = sound.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        up.count() as f64 * f64::from(heard.1) / sound.len().max(1) as f64
    }

    /// How loud each of these pitches is in the last tenth of a second (0 to 1).
    fn loud(&self, pitches: [f64; 2]) -> [f64; 2] {
        let heard = self.heard.lock().unwrap();
        let (rate, n) = (f64::from(heard.1.max(1)), heard.1 as usize / 10);
        let skip = heard.0.len().saturating_sub(n);
        pitches.map(|pitch| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, x) in heard.0.iter().skip(skip).enumerate() {
                let turn = std::f64::consts::TAU * pitch * i as f64 / rate;
                re += f64::from(*x) * turn.cos();
                im += f64::from(*x) * turn.sin();
            }
            2.0 * re.hypot(im) / n.max(1) as f64
        })
    }

    fn listen(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            while let Some(ear) = me.upgrade() {
                let reader = ear.reader.lock().unwrap().clone();
                if let Some(reader) = reader
                    && ear.playing.load(Ordering::SeqCst)
                {
                    let rate = ear.heard.lock().unwrap().1.max(8000);
                    let block = reader.pull(rate / 50);
                    if block.frames > 0 {
                        let mut heard = ear.heard.lock().unwrap();
                        heard.1 = block.format.rate;
                        let step = usize::from(block.format.channels.max(1));
                        heard.0.extend(block.samples.iter().step_by(step));
                        let over = heard.0.len().saturating_sub(block.format.rate as usize);
                        heard.0.drain(..over);
                    }
                }
                drop(ear);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
}

// ---- one device with the app

struct Device {
    core: Arc<MusicCore>,
    player: Arc<PlayerVm>,
    memory: Arc<Memory>,
    dir: PathBuf,
    ear: Arc<Ear>,
}

struct Server {
    address: String,
    user: String,
    password: String,
    /// `jellyfin`, `navidrome` or `engine`.
    kind: String,
    ctl: Vec<String>,
    io: &'static tokio::runtime::Runtime,
}

impl Server {
    fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is missing"));
        let address = var("CHECK_URL");
        assert!(
            address.starts_with("http://127.0.0.1:"),
            "only a server on this machine"
        );
        Self {
            address,
            user: var("CHECK_USER"),
            password: var("CHECK_PASSWORD"),
            kind: var("CHECK_KIND"),
            ctl: var("CHECK_CTL").split(' ').map(str::to_owned).collect(),
            io: Box::leak(Box::new(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap(),
            )),
        }
    }

    async fn ctl(&self, word: &str) -> String {
        let (ctl, word) = (self.ctl.clone(), word.to_owned());
        let run = move || {
            let out = std::process::Command::new(&ctl[0])
                .args(&ctl[1..])
                .arg(&word)
                .output()
                .expect("ctl");
            assert!(out.status.success(), "ctl {word} failed");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        tokio::task::spawn_blocking(run).await.unwrap()
    }

    fn device(&self, name: &str) -> Device {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "music-check-{}-{name}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        self.device_on(name, Arc::default(), dir)
    }

    fn device_on(&self, name: &str, memory: Arc<Memory>, dir: PathBuf) -> Device {
        let core = MusicCore::new(
            Arc::new(Platform(dir.clone())),
            Arc::clone(&memory) as Arc<dyn SecretStore>,
            Arc::clone(&memory) as Arc<dyn KeyValueStore>,
            Arc::new(Http {
                client: swiftly_net::ReqwestTransport::new().unwrap(),
                io: self.io,
            }),
            format!("music-check-{name}"),
            "1.0".to_owned(),
        )
        .expect("core");
        let ear = Arc::new(Ear::default());
        let pour = Arc::new(Pour {
            client: swiftly_net::ReqwestTransport::new().unwrap(),
            io: self.io,
            running: Mutex::default(),
            last: AtomicU64::new(0),
        });
        ear.listen();
        let player = core
            .player_vm(Arc::clone(&ear) as Arc<dyn PcmSink>, Some(pour))
            .expect("player");
        player.set_locale("de".to_owned());
        Device {
            core,
            player,
            memory,
            dir,
            ear,
        }
    }

    async fn signed_in(&self, name: &str) -> Device {
        let device = self.device(name);
        self.sign_in(&device, &self.address, &self.user).await;
        device
    }

    async fn sign_in(&self, device: &Device, address: &str, user: &str) {
        let vm = device.core.sign_in_vm("de".to_owned());
        vm.send(SignInIntent::SubmitAddress {
            address: address.to_owned(),
            headers: Vec::new(),
        });
        must("the server is found", 30, || {
            vm.view().step == SignInStep::Credentials
        })
        .await;
        vm.send(SignInIntent::SubmitCredentials {
            name: user.to_owned(),
            password: self.password.clone(),
        });
        must("signed in", 30, || vm.view().step == SignInStep::SignedIn).await;
        // The player is older than the sign-in: like the app, tell it whose music it plays now.
        device.player.send(PlayerIntent::AccountChanged);
    }
}

// ---- the line between device and server

/// The first line of a request with the names of its values only: tokens stand among them.
fn without_values(line: &str) -> String {
    let (path, values) = line.split_once('?').unwrap_or((line, ""));
    let names = values.split('&').filter_map(|v| {
        let (name, value) = v.split_once('=')?;
        let plain = [
            "static",
            "audioBitRate",
            "maxBitRate",
            "timeOffset",
            "startTimeTicks",
        ];
        Some(if plain.contains(&name) {
            format!("{name}={value}")
        } else {
            name.to_owned()
        })
    });
    format!("{path}?{} ", names.collect::<Vec<_>>().join("&"))
}

/// A line of our own to the server that can be cut, that has a pace and that counts.
struct Line {
    address: String,
    up: tokio::sync::watch::Sender<bool>,
    /// Bytes a second towards the device, 0 = as fast as it goes.
    pace: AtomicU64,
    given: AtomicU64,
    /// What went over it for sound: the address without its values, the head of the answer, bytes and time.
    seen: Mutex<Vec<String>>,
}

impl Line {
    async fn to(server: &Server) -> Arc<Self> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let line = Arc::new(Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            up: tokio::sync::watch::channel(true).0,
            pace: AtomicU64::new(0),
            given: AtomicU64::new(0),
            seen: Mutex::default(),
        });
        let (me, goal) = (
            Arc::clone(&line),
            server.address["http://".len()..].to_owned(),
        );
        server.io.spawn(async move {
            loop {
                let Ok((near, _)) = listener.accept().await else {
                    return;
                };
                let (me, goal) = (Arc::clone(&me), goal.clone());
                tokio::spawn(async move {
                    let mut up = me.up.subscribe();
                    if !*up.borrow_and_update() {
                        return;
                    }
                    let Ok(far) = tokio::net::TcpStream::connect(goal).await else {
                        return;
                    };
                    let (mut near_in, mut near_out) = near.into_split();
                    let (mut far_in, mut far_out) = far.into_split();
                    let (asked, began) = (Mutex::new(String::new()), Instant::now());
                    let (passed, head) = (AtomicU64::new(0), Mutex::new(String::new()));
                    let there = async {
                        let mut piece = vec![0; 16 * 1024];
                        while let Ok(n @ 1..) = near_in.read(&mut piece).await {
                            let text = String::from_utf8_lossy(&piece[..n]);
                            let line = text.lines().next().unwrap_or("");
                            asked.lock().unwrap().push_str(&without_values(line));
                            if far_out.write_all(&piece[..n]).await.is_err() {
                                return;
                            }
                        }
                        std::future::pending::<()>().await;
                    };
                    let here = async {
                        let mut piece = vec![0; 4096];
                        while let Ok(n @ 1..) = far_in.read(&mut piece).await {
                            if passed.fetch_add(n as u64, Ordering::SeqCst) == 0 {
                                let text = String::from_utf8_lossy(&piece[..n]);
                                let text = text.split("\r\n\r\n").next().unwrap_or("");
                                *head.lock().unwrap() = text.replace("\r\n", " | ");
                            }
                            let pace = me.pace.load(Ordering::SeqCst);
                            if pace > 0 {
                                tokio::time::sleep(Duration::from_secs_f64(n as f64 / pace as f64))
                                    .await;
                            }
                            if near_out.write_all(&piece[..n]).await.is_err() {
                                return;
                            }
                            me.given.fetch_add(n as u64, Ordering::SeqCst);
                        }
                    };
                    tokio::select! {
                        () = there => {}
                        () = here => {}
                        _ = up.changed() => {}
                    }
                    let asked = asked.into_inner().unwrap();
                    if asked.contains("/stream") {
                        me.seen.lock().unwrap().push(format!(
                            "{asked} -> {} | {} bytes in {:.1} s",
                            head.into_inner().unwrap(),
                            passed.into_inner(),
                            began.elapsed().as_secs_f64()
                        ));
                    }
                });
            }
        });
        line
    }

    /// Every connection breaks and none comes about, or new ones do again.
    fn set_up(&self, up: bool) {
        self.up.send_replace(up);
    }
}

/// Whether it holds within so many seconds.
async fn within(seconds: u64, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    done()
}

/// Something without which nothing that follows can be checked.
async fn must(what: &str, seconds: u64, done: impl Fn() -> bool) {
    assert!(within(seconds, done).await, "never came: {what}");
}

async fn rest(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

/// Every finding is printed, the run goes on, and at the end one missing point fails the test.
#[derive(Default)]
struct Findings {
    missing: Vec<String>,
}

impl Findings {
    fn check(&mut self, what: &str, holds: bool, seen: impl std::fmt::Debug) {
        if holds {
            println!("ok    {what}");
        } else {
            println!("MISS  {what}: {seen:?}");
            self.missing.push(what.to_owned());
        }
    }
}

// ---- genres

/// The albums of the script and what stands in their genre tag, taken apart by hand.
const TAGS: [(&str, &[&str]); 8] = [
    ("Komma", &["Holiday", "J-Pop", "J-Rock"]),
    ("Semikolon", &["Rock", "Pop"]),
    ("Schraegstrich", &["Trap", "Wave"]),
    ("Klein", &["Hip-Hop"]),
    ("Gross", &["Hip-Hop"]),
    ("Funk", &["Funk / Soul"]),
    ("Folk", &["Folk, World, & Country"]),
    ("Einzeln", &["R&B/Soul"]),
];

/// Every album of the page, read to its end.
async fn genre_albums(device: &Device, genre: &str) -> (BTreeSet<String>, String) {
    let page = device.core.genre_vm(
        "de".to_owned(),
        genre.to_owned(),
        Arc::clone(&device.player),
    );
    page.send(GenreIntent::Load);
    let mut seen = (BTreeSet::new(), String::new());
    for _ in 0..50 {
        within(30, || {
            !matches!(
                page.view().screen,
                GenreScreen::Loading
                    | GenreScreen::Loaded {
                        end: ListEnd::Loading,
                        ..
                    }
            )
        })
        .await;
        match page.view().screen {
            GenreScreen::Loaded { head, albums, end } => {
                seen = (albums.into_iter().map(|a| a.title).collect(), head.facts);
                if end != ListEnd::More {
                    return seen;
                }
                page.send(GenreIntent::LoadMore);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            _ => return seen,
        }
    }
    seen
}

async fn album_id(device: &Device, genre: &str, title: &str) -> String {
    let page = device.core.genre_vm(
        "de".to_owned(),
        genre.to_owned(),
        Arc::clone(&device.player),
    );
    page.send(GenreIntent::Load);
    let find = || match page.view().screen {
        GenreScreen::Loaded { albums, .. } => albums.into_iter().find(|a| a.title == title),
        _ => None,
    };
    must("the album of the long songs", 30, || find().is_some()).await;
    find().unwrap().id
}

async fn genres(server: &Server, device: &Device, f: &mut Findings) {
    // What the server itself lists, asked by the script: it may cut names on its own.
    let own: Vec<String> =
        serde_json::from_str(&server.ctl("genres").await).expect("a list of names");
    println!("      the server lists {own:?}");
    let search = device
        .core
        .search_vm("de".to_owned(), Arc::clone(&device.player));
    search.send(SearchIntent::Load);
    let tiles = || match search.view().screen {
        SearchScreen::Idle {
            genres,
            genres_loading: false,
            ..
        } => genres.into_iter().map(|g| g.name).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    within(30, || !tiles().is_empty()).await;
    let tiles = tiles();
    println!("      the app shows {tiles:?}");
    let distinct: BTreeSet<String> = tiles
        .iter()
        .map(|t| t.to_lowercase().replace(['-', '_'], " "))
        .collect();
    f.check(
        "no genre stands twice",
        distinct.len() == tiles.len(),
        &tiles,
    );

    // The genre as the app names it -> the albums that carry it.
    let mut wanted: Vec<(&str, BTreeSet<String>)> = Vec::new();
    for (album, genres) in TAGS {
        for genre in genres {
            match wanted.iter_mut().find(|(g, _)| g == genre) {
                Some((_, albums)) => {
                    albums.insert(album.to_owned());
                }
                None => wanted.push((*genre, BTreeSet::from([album.to_owned()]))),
            }
        }
    }
    for (genre, albums) in wanted {
        let whole_name = genre.contains([',', '/']);
        if whole_name && !own.iter().any(|n| n == genre) {
            println!("      {genre:?} was already cut by the server");
            continue;
        }
        f.check(
            &format!("one tile {genre:?}"),
            tiles.iter().any(|t| t == genre),
            &tiles,
        );
        let (found, facts) = genre_albums(device, genre).await;
        // A name the server cut itself may bring another album of ours along ("Soul").
        f.check(
            &format!("the page {genre:?} shows its albums ({facts})"),
            found == albums,
            &found,
        );
        let page = device.core.genre_vm(
            "de".to_owned(),
            genre.to_owned(),
            Arc::clone(&device.player),
        );
        page.send(GenreIntent::Load);
        within(30, || {
            matches!(page.view().screen, GenreScreen::Loaded { .. })
        })
        .await;
        device.player.send(PlayerIntent::Stop);
        // A stop keeps the queue: the mix is there when none of the rows is an old one.
        let old: BTreeSet<u64> = device.player.queue().rows.iter().map(|r| r.entry).collect();
        page.send(GenreIntent::PlayMix);
        let came = within(30, || {
            let rows = device.player.queue().rows;
            !rows.is_empty() && rows.iter().all(|r| !old.contains(&r.entry))
        })
        .await;
        f.check(&format!("the mix {genre:?} starts"), came, &old);
        // Behind a short mix the player goes on by itself with songs like it; those rows say so and stand last.
        let rows = device.player.queue().rows;
        let own = rows.iter().take_while(|r| !r.by_itself).count();
        f.check(
            &format!("what follows the mix {genre:?} by itself stands behind it"),
            own > 0 && rows[own..].iter().all(|r| r.by_itself),
            rows.iter().map(|r| r.by_itself).collect::<Vec<_>>(),
        );
        let mixed: BTreeSet<String> = rows.into_iter().take(own).filter_map(|r| r.album).collect();
        f.check(
            &format!("the mix {genre:?} plays songs of all its albums and no others"),
            mixed == albums,
            &mixed,
        );
    }
    device.player.send(PlayerIntent::Stop);
}

// ---- Quick Connect

async fn approval_page(device: &Device) -> Arc<DeviceApprovalVm> {
    let page = device.core.device_approval_vm("de".to_owned());
    page.send(DeviceApprovalIntent::Load);
    within(30, || page.view().step != DeviceApprovalStep::Checking).await;
    page
}

/// Opens the page anew, sends the code and waits for the answer.
async fn approve(page: &DeviceApprovalVm, code: &str) {
    page.send(DeviceApprovalIntent::Load);
    within(30, || page.view().step == DeviceApprovalStep::Enter).await;
    rest(1).await;
    page.send(DeviceApprovalIntent::Submit {
        code: code.to_owned(),
    });
    within(30, || {
        let view = page.view();
        view.step == DeviceApprovalStep::Approved || view.error.is_some()
    })
    .await;
}

fn expired(device: &Device) -> bool {
    device.core.accounts().rows.iter().any(|r| r.expired)
}

/// Six digits that are not this code.
fn another(code: &str) -> String {
    code.chars()
        .map(|c| if c == '9' { '0' } else { '9' })
        .collect()
}

async fn quick_connect(server: &Server, device: &Device, f: &mut Findings) {
    let page = approval_page(device).await;
    if server.kind == "navidrome" {
        f.check(
            "Navidrome gets no Quick Connect row",
            !page.view().offered && page.view().step == DeviceApprovalStep::Unavailable,
            page.view(),
        );
        return;
    }
    f.check("the row is there", page.view().offered, page.view().step);

    // A second device with the app shows a code, this one types it in.
    let other = server.device("other");
    let sign_in = other.core.sign_in_vm("de".to_owned());
    sign_in.send(SignInIntent::SubmitAddress {
        address: server.address.clone(),
        headers: Vec::new(),
    });
    let offered = || {
        let view = sign_in.view();
        view.step == SignInStep::Credentials && view.quick_connect_label.is_some()
    };
    must("the other device offers Quick Connect", 30, offered).await;
    sign_in.send(SignInIntent::StartQuickConnect);
    let shown = || sign_in.view().quick_connect.and_then(|q| q.code);
    must("the other device shows a code", 30, || shown().is_some()).await;
    let code = shown().unwrap();

    approve(&page, &another(&code)).await;
    f.check(
        "a wrong code is called wrong",
        page.view().error.as_deref() == Some(WRONG_OR_EXPIRED),
        page.view().error,
    );
    rest(2).await;
    f.check(
        "a wrong code does not end the sign-in",
        !expired(device),
        "marked as expired",
    );
    approve(&page, &code).await;
    f.check(
        "the right code is approved",
        page.view().step == DeviceApprovalStep::Approved,
        page.view().error,
    );
    let there = within(40, || sign_in.view().step == SignInStep::SignedIn).await;
    let who = other.core.accounts().rows;
    f.check(
        "the other device is signed in with the same account",
        there && who.first().is_some_and(|r| r.user_name == server.user),
        sign_in.view().error,
    );

    // A code that waits and is approved twice: whatever is said, the sign-in stays.
    let waiting = server.ctl("code").await;
    approve(&page, &waiting).await;
    let first = page.view().step;
    approve(&page, &waiting).await;
    println!(
        "      approved twice, the page says {:?}",
        page.view().error
    );
    f.check(
        "a code approved twice is refused the second time",
        first == DeviceApprovalStep::Approved && page.view().error.is_some(),
        (first, page.view().step),
    );
    rest(2).await;
    f.check(
        "approving twice does not end the sign-in",
        !expired(device),
        "marked as expired",
    );
}

async fn old_code(server: &Server, device: &Device, code: &str, from: Instant, f: &mut Findings) {
    // Jellyfin keeps a code for ten minutes, the Engine for five.
    let life = if server.kind == "engine" { 310 } else { 620 };
    let left = Duration::from_secs(life).saturating_sub(from.elapsed());
    println!("      waiting {} s for the code to expire", left.as_secs());
    tokio::time::sleep(left).await;
    let page = approval_page(device).await;
    approve(&page, code).await;
    f.check(
        "an expired code is called expired",
        page.view().error.as_deref() == Some(WRONG_OR_EXPIRED),
        (page.view().step, page.view().error),
    );
    f.check(
        "an expired code does not end the sign-in",
        !expired(device),
        "marked as expired",
    );
}

async fn switched_off(server: &Server, device: &Device, f: &mut Findings) {
    let page = approval_page(device).await;
    server.ctl("qc-off").await;
    page.send(DeviceApprovalIntent::Submit {
        code: "123456".to_owned(),
    });
    within(30, || page.view().error.is_some()).await;
    println!("      switched off, the page says {:?}", page.view().error);
    f.check(
        "a code sent after the switch-off is answered in words",
        page.view().error.is_some() && page.view().step != DeviceApprovalStep::Approved,
        page.view(),
    );
    page.send(DeviceApprovalIntent::Load);
    f.check(
        "switched off, the row goes",
        within(30, || !page.view().offered).await,
        page.view().step,
    );
    rest(2).await;
    f.check(
        "switching off does not end the sign-in",
        !expired(device),
        "marked as expired",
    );
    server.ctl("qc-on").await;
    page.send(DeviceApprovalIntent::Load);
    f.check(
        "switched on again, the row is back",
        within(30, || page.view().offered).await,
        page.view().step,
    );
}

// ---- without the server

fn at(player: &PlayerVm) -> f64 {
    let anchor = player.now().anchor;
    anchor.pos + anchor.rate * (player.mono_now() - anchor.mono_at)
}

fn failed(player: &PlayerVm) -> bool {
    matches!(player.now().state, PlayState::Failed { .. })
}

/// Sound that runs: playing, and the place in the song moves.
async fn runs(player: &PlayerVm, seconds: u64) -> bool {
    if !within(seconds, || player.now().state == PlayState::Playing).await {
        return false;
    }
    let from = at(player);
    within(10, || {
        player.now().state == PlayState::Playing && at(player) > from + 2.0
    })
    .await
}

async fn outages(server: &Server, device: &Device, f: &mut Findings) {
    let player = &device.player;
    let id = album_id(device, "Testton", "Lang").await;
    let album = device
        .core
        .album_vm("de".to_owned(), id, Arc::clone(player));
    album.send(AlbumIntent::Load);
    must("the long album", 30, || {
        matches!(album.view().screen, AlbumScreen::Loaded { .. })
    })
    .await;

    album.send(AlbumIntent::PlayFrom { index: 0 });
    f.check("the song plays", runs(player, 30).await, player.now().state);
    let song = player.now().title;

    // Silent for a moment: nobody hears it.
    server.ctl("pause").await;
    rest(6).await;
    server.ctl("resume").await;
    f.check(
        "a server that is silent for a moment is not heard",
        runs(player, 10).await && player.now().title == song,
        player.now().state,
    );

    // Gone, and the listener jumps to where nothing is loaded yet.
    server.ctl("stop").await;
    let began = Instant::now();
    player.send(PlayerIntent::Seek { seconds: 500.0 });
    let told = within(45, || failed(player)).await;
    println!(
        "      gone while playing: told after {} s: {:?}",
        began.elapsed().as_secs(),
        player.now().error
    );
    f.check(
        "a server that is gone stops at the song, with words",
        told && player.now().title == song && player.now().error.is_some(),
        (player.now().title, player.now().state),
    );
    rest(5).await;
    f.check(
        "it does not run on through the queue",
        failed(player) && player.now().title == song,
        (player.now().title, player.now().state),
    );
    f.check(
        "a server that is gone does not end the sign-in",
        !expired(device),
        "marked as expired",
    );
    pages_without_the_server(server, device, f).await;

    server.ctl("start").await;
    player.send(PlayerIntent::Play);
    let back = runs(player, 45).await;
    f.check(
        "the server is back: play goes on in the same song where it stood",
        back && player.now().title == song && at(player) > 495.0,
        (player.now().title, player.now().state, at(player)),
    );

    // Silent for good while another song is asked for.
    server.ctl("pause").await;
    let mut began = Instant::now();
    player.send(PlayerIntent::Stop);
    album.send(AlbumIntent::PlayFrom { index: 1 });
    // The next song may lie there already, prepared behind the running one: then it has to sound (its place
    // moves), and the silence shows as soon as the listener jumps to where nothing is loaded.
    if within(3, || player.now().state == PlayState::Playing).await {
        let from = at(player);
        rest(4).await;
        println!(
            "      the next song was prepared: {from:.1} s -> {:.1} s",
            at(player)
        );
        f.check(
            "a prepared song plays although the server is silent",
            player.now().title != song && runs(player, 5).await,
            (player.now().title, player.now().state, from, at(player)),
        );
        began = Instant::now();
        player.send(PlayerIntent::Seek { seconds: 500.0 });
    }
    let told = within(60, || failed(player)).await;
    println!(
        "      silent at the start: told after {} s: {:?}",
        began.elapsed().as_secs(),
        player.now().error
    );
    f.check(
        "a silent server is told, not waited for without end",
        told,
        player.now().state,
    );
    server.ctl("resume").await;
    player.send(PlayerIntent::Play);
    f.check(
        "after the silence play works",
        runs(player, 45).await,
        player.now().state,
    );
    player.send(PlayerIntent::Stop);
}

async fn pages_without_the_server(server: &Server, device: &Device, f: &mut Findings) {
    let search = device
        .core
        .search_vm("de".to_owned(), Arc::clone(&device.player));
    search.send(SearchIntent::Load);
    search.send(SearchIntent::SetText {
        text: "Semikolon".to_owned(),
    });
    search.send(SearchIntent::Submit);
    let ended = || {
        matches!(
            search.view().screen,
            SearchScreen::Offline { .. } | SearchScreen::Failed { .. }
        )
    };
    f.check(
        "the search says that the server is missing",
        within(40, ended).await,
        search.view().screen,
    );

    // The app is opened anew while the server is gone.
    let again = server.device_on(
        "first",
        Arc::clone(&device.memory),
        device.dir.join("again"),
    );
    f.check(
        "opened without the server, the account is still there",
        again.core.accounts().rows.len() == 1 && !expired(&again),
        again.core.accounts().rows.len(),
    );
    let start = again.core.start_vm("de".to_owned());
    start.send(StartIntent::Load);
    let settled = || {
        !matches!(
            start.status(),
            StartStatus::Loading | StartStatus::SignedOut
        )
    };
    within(40, settled).await;
    println!("      the start page says {:?}", start.status());
    f.check(
        "opened without the server, the start page does not load forever",
        settled(),
        start.status(),
    );
}

/// The Engine's music switch: off, on, and off again while the app is open.
async fn requests_switch(server: &Server, device: &Device, f: &mut Findings) {
    let requests = device.core.requests_vm("de".to_owned());
    let known = || requests.part().availability != RequestsAvailability::Unknown;
    requests.send(RequestsIntent::Check);
    within(30, known).await;
    let part = requests.part();
    f.check(
        "music off on the Engine: asking for music is not there, and nothing is said",
        part.availability == RequestsAvailability::Off && part.notice.is_none(),
        (&part.availability, &part.notice),
    );

    server.ctl("music-on").await;
    let on = || {
        matches!(
            requests.part().availability,
            RequestsAvailability::On { .. }
        )
    };
    requests.send(RequestsIntent::Check);
    within(30, on).await;
    println!("      switched on: {:?}", requests.part().availability);
    f.check(
        "music on: the administrator may ask",
        on(),
        requests.part().availability,
    );
    requests.send(RequestsIntent::PageOpened);
    requests.send(RequestsIntent::Refresh);
    rest(3).await;
    let part = requests.part();
    println!("      the lists: {:?}", part.lists);
    f.check(
        "music on: the page of the requests opens without an error",
        on() && part.notice.is_none(),
        (&part.availability, &part.notice),
    );

    server.ctl("music-off").await;
    requests.send(RequestsIntent::Refresh);
    within(30, || {
        requests.part().availability == RequestsAvailability::Off
    })
    .await;
    let part = requests.part();
    f.check(
        "switched off while the app is open: it goes away without an error",
        part.availability == RequestsAvailability::Off && part.notice.is_none(),
        (&part.availability, &part.notice, &part.lists),
    );
    requests.send(RequestsIntent::PageClosed);
}

// ---- on the way: the line changes, the account changes

/// How far the sound that is heard lies from the place the player shows: the pitch of the long song says its time.
fn off(device: &Device) -> f64 {
    // The last second, so half a second back in the middle.
    (device.ear.pitch() - 200.0) - (at(&device.player) - 0.5)
}

async fn on_the_way(server: &Server, f: &mut Findings) {
    let line = Line::to(server).await;
    let device = server.device("way");
    server.sign_in(&device, &line.address, &server.user).await;
    let player = &device.player;
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    let id = album_id(&device, "Testton", "Weit").await;
    let album = device
        .core
        .album_vm("de".to_owned(), id, Arc::clone(player));
    album.send(AlbumIntent::Load);
    must("the album of the very long song", 30, || {
        matches!(album.view().screen, AlbumScreen::Loaded { .. })
    })
    .await;

    // A far jump in an MP3 of one hour (144 MB).
    album.send(AlbumIntent::PlayFrom { index: 0 });
    f.check(
        "the MP3 of one hour plays",
        runs(player, 30).await && off(&device).abs() < 4.0,
        (player.now().state, off(&device)),
    );
    let mut from = 0.0;
    for goal in [3000.0, 1200.0, 3500.0] {
        let (before, began) = (line.given.load(Ordering::SeqCst), Instant::now());
        player.send(PlayerIntent::Seek { seconds: goal });
        within(30, || {
            player.now().state == PlayState::Playing && at(player) > goal + 0.2
        })
        .await;
        let took = began.elapsed().as_millis();
        rest(2).await;
        let loaded = (line.given.load(Ordering::SeqCst) - before) / 1_000_000;
        println!(
            "      {from:.0} s -> {goal:.0} s: {took} ms, {loaded} MB, off by {:.1} s",
            off(&device)
        );
        f.check(
            &format!("the jump to {goal:.0} s lands there and does not load the way"),
            runs(player, 10).await
                && at(player) > goal
                && at(player) < goal + 30.0
                && off(&device).abs() < 4.0
                && loaded < 40,
            (player.now().state, at(player), off(&device), loaded),
        );
        from = goal;
    }

    for kbps in [128, 0] {
        line_changes(&line, &device, &album, kbps, f).await;
    }
    line.pace.store(0, Ordering::SeqCst);
    player.send(PlayerIntent::Stop);
    other_account(server, &line, &device, &album, f).await;
}

/// The line breaks in the middle of the song, stays away for eight seconds and comes back as another one.
async fn line_changes(
    line: &Line,
    device: &Device,
    album: &swiftly_music_uniffi::AlbumVm,
    kbps: u32,
    f: &mut Findings,
) {
    let player = &device.player;
    let what = if kbps == 0 { "original" } else { "converted" };
    let settings = device.core.settings_vm();
    settings.send(MusicSettingsIntent::SetQualityWifi { kbps });
    settings.send(MusicSettingsIntent::SetQualityCellular { kbps });
    player.send(PlayerIntent::Stop);
    rest(2).await;
    // Twice as fast as the song: what lies ahead does not carry the player through the check.
    line.pace
        .store(if kbps == 0 { 90_000 } else { 34_000 }, Ordering::SeqCst);
    album.send(AlbumIntent::PlayFrom { index: 0 });
    let plays = runs(player, 40).await;
    rest(10).await;
    let (song, began) = (player.now().title, at(player));
    println!(
        "      {what}: {:?}, at {began:.1} s, off by {:.1} s",
        player.now().quality,
        off(device)
    );
    f.check(
        &format!("{what}: the song plays before the line changes"),
        plays && off(device).abs() < 4.0,
        (player.now().state, off(device)),
    );
    line.set_up(false);
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::None,
    });
    rest(8).await;
    line.set_up(true);
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Cellular,
    });
    let given = line.given.load(Ordering::SeqCst);
    let (mut worst, mut silent, mut place) = (0.0_f64, 0, at(player));
    let until = Instant::now() + Duration::from_secs(45);
    while Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = at(player);
        if now < place + 0.1 {
            silent += 1;
        }
        place = now;
        worst = worst.max(off(device).abs());
    }
    println!(
        "      {what}: 45 s later at {place:.1} s, {} kB more, still for {silent} half seconds, off by {worst:.1} s at worst",
        (line.given.load(Ordering::SeqCst) - given) / 1000
    );
    f.check(
        &format!("{what}: after the change of the line the song goes on at the same place"),
        player.now().title == song
            && player.now().state == PlayState::Playing
            && place > began + 25.0
            // The line was away for longer than what lay ahead, so silence is right: up to 12 s for the outage and
            // for loading anew on a line this slow. Measured: 19 half seconds, and 0 where enough lay ahead.
            && silent <= 24
            && worst < 4.0,
        (
            player.now().title,
            player.now().state,
            began,
            place,
            silent,
            worst,
        ),
    );
    player.send(PlayerIntent::Stop);
    rest(1).await;
    for one in line.seen.lock().unwrap().drain(..) {
        println!("      {one}");
    }
}

/// A heart without a network, then another account signs in: the heart stays with the first one.
async fn other_account(
    server: &Server,
    line: &Line,
    device: &Device,
    album: &swiftly_music_uniffi::AlbumVm,
    f: &mut Findings,
) {
    let second = "zweiter";
    let first = server.user.clone();
    server.ctl("second").await;
    let hearts = async |user: &str| -> Vec<String> {
        serde_json::from_str(&server.ctl(&format!("hearts:{user}")).await).expect("titles")
    };
    let shown = || match album.view().screen {
        AlbumScreen::Loaded { rows, .. } => rows.first().is_some_and(|r| r.favourite),
        _ => false,
    };
    let key = device.core.accounts().rows[0].key.clone();

    line.set_up(false);
    device.player.send(PlayerIntent::NetworkChanged {
        connection: Connection::None,
    });
    album.send(AlbumIntent::ToggleFavourite {
        heart: Heart::Track { index: 0 },
    });
    rest(8).await;
    f.check(
        "a heart without a network stays",
        shown(),
        album.view().notice,
    );
    let known = hearts(&first).await;
    f.check(
        "the server has not heard of it yet",
        known.is_empty(),
        known,
    );

    line.set_up(true);
    server.sign_in(device, &line.address, second).await;
    device.player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    let rows = device.core.accounts().rows;
    f.check(
        "the other account is the active one",
        rows.len() == 2 && rows.iter().any(|r| r.active && r.user_name == second),
        rows.iter()
            .map(|r| (r.user_name.clone(), r.active))
            .collect::<Vec<_>>(),
    );
    rest(8).await;
    let theirs = hearts(second).await;
    f.check(
        "the heart does not land with the other account",
        theirs.is_empty(),
        theirs,
    );

    device.core.switch_to(key);
    device.player.send(PlayerIntent::AccountChanged);
    let mut own = Vec::new();
    for _ in 0..15 {
        own = hearts(&first).await;
        if !own.is_empty() {
            break;
        }
        rest(2).await;
    }
    f.check(
        "back in the first account the heart is sent",
        own == ["Weit 1"],
        own,
    );
    let theirs = hearts(second).await;
    f.check("and only there", theirs.is_empty(), theirs);
}

// ---- everything at random, and the fade (`CHECK_ONLY=new`, a library of its own: 216 songs of 30 s and two tones)

/// The songs of the queue: how many, how many different ones, and how many come after the running one.
fn queue_of(player: &PlayerVm) -> (usize, usize, usize) {
    let queue = player.queue();
    let ids: BTreeSet<_> = queue.rows.iter().map(|r| r.track_id.clone()).collect();
    let current = queue.current.map_or(0, |c| c as usize);
    let left = (queue.rows.len()).saturating_sub(current + 1);
    (queue.rows.len(), ids.len(), left)
}

/// Plays the song that has `left` songs behind it.
fn play_near_the_end(player: &PlayerVm, left: usize) {
    let queue = player.queue();
    let row = &queue.rows[queue.rows.len() - 1 - left];
    player.send(PlayerIntent::PlayFromQueue { entry: row.entry });
}

async fn shuffle_everything(server: &Server, f: &mut Findings) {
    const ALL: usize = 218;
    let line = Line::to(server).await;
    let device = server.device("shuffle");
    server.sign_in(&device, &line.address, &server.user).await;
    let player = &device.player;
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    // Similar songs are off: what comes is the library.
    device
        .core
        .settings_vm()
        .send(MusicSettingsIntent::SetAutoplaySimilar { on: false });
    let library = device.core.library_vm("de".to_owned(), Arc::clone(player));
    library.send(LibraryIntent::Load);
    library.send(LibraryIntent::ShuffleAll);
    f.check(
        "everything at random plays",
        runs(player, 40).await,
        player.now().state,
    );
    f.check(
        "the first draw has 200 different songs",
        queue_of(player) == (200, 200, 199),
        queue_of(player),
    );

    // The line breaks while the last but two plays. The next song lies there already, only the draw fails.
    play_near_the_end(player, 2);
    let there = runs(player, 40).await;
    player.send(PlayerIntent::Seek { seconds: 15.0 });
    rest(6).await;
    let (song, before) = (player.now().title, queue_of(player));
    line.set_up(false);
    let went_on = within(20, || player.now().title != song).await;
    rest(4).await;
    f.check(
        "without a line the prepared song plays and nothing is added",
        there
            && went_on
            && player.now().state == PlayState::Playing
            && queue_of(player).0 == before.0,
        (player.now().state, before, queue_of(player)),
    );
    line.set_up(true);
    let began = Instant::now();
    let more = within(40, || queue_of(player).0 > before.0).await;
    println!(
        "      the line is back: more songs after {} ms: {:?}",
        began.elapsed().as_millis(),
        queue_of(player)
    );
    f.check(
        "the line is back: the draw is asked for again and it plays on",
        more && runs(player, 20).await,
        (player.now().state, queue_of(player)),
    );

    // On to the end of the library.
    let mut without = 0;
    while without < 3 && queue_of(player).0 < ALL {
        let before = queue_of(player).0;
        play_near_the_end(player, 1);
        if within(8, || queue_of(player).0 > before).await {
            without = 0;
        } else {
            // The same song again asks for nothing: the last one is another.
            play_near_the_end(player, 0);
            without += usize::from(!within(8, || queue_of(player).0 > before).await);
        }
    }
    let (songs, different, _) = queue_of(player);
    println!("      drawn: {songs} of {ALL}, {different} different");
    f.check(
        "no song comes twice",
        songs == different,
        (songs, different),
    );
    f.check("the draws reach the whole library", songs == ALL, songs);
    play_near_the_end(player, 0);
    let last = runs(player, 40).await;
    let title = player.now().title;
    player.send(PlayerIntent::Seek { seconds: 25.0 });
    rest(12).await;
    f.check(
        "after the last song of the library it ends, without a failure",
        last && player.now().title == title
            && !failed(player)
            && player.now().state != PlayState::Playing
            && queue_of(player).0 == songs,
        (last, player.now().title, player.now().state),
    );
    player.send(PlayerIntent::Stop);
}

/// Two tones of 40 s on two albums: 300 Hz, then 900 Hz.
async fn fade(server: &Server, kbps: u32, f: &mut Findings) {
    let what = if kbps == 0 { "original" } else { "converted" };
    let device = server.signed_in("fade").await;
    let player = &device.player;
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    let settings = device.core.settings_vm();
    settings.send(MusicSettingsIntent::SetQualityWifi { kbps });
    settings.send(MusicSettingsIntent::SetCrossfade { seconds: 6 });
    // A server that is quick with similar songs has them in the queue before the second tone.
    settings.send(MusicSettingsIntent::SetAutoplaySimilar { on: false });
    for (title, intent) in [
        ("Blende A", AlbumIntent::PlayFrom { index: 0 }),
        ("Blende B", AlbumIntent::AddToQueue),
    ] {
        let id = album_id(&device, "Blende", title).await;
        let album = device
            .core
            .album_vm("de".to_owned(), id, Arc::clone(player));
        album.send(AlbumIntent::Load);
        must("the album of a tone", 30, || {
            matches!(album.view().screen, AlbumScreen::Loaded { .. })
        })
        .await;
        album.send(intent);
        must("its song in the queue", 30, || {
            player
                .queue()
                .rows
                .iter()
                .any(|r| r.title.starts_with(title))
        })
        .await;
    }
    let plays = runs(player, 40).await;
    println!("      {what}: {:?}", player.now().quality);
    let (mut both, mut silent, mut second) = (0, 0, 0);
    let until = Instant::now() + Duration::from_secs(50);
    while Instant::now() < until && second < 30 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        match device.ear.loud([300.0, 900.0]).map(|l| l > 0.02) {
            [true, true] => both += 1,
            [false, false] => silent += 1,
            [false, true] => second += 1,
            [true, false] => {}
        }
    }
    println!(
        "      {what}: both heard for {both} tenths, silence for {silent}, then the second alone"
    );
    f.check(
        &format!("{what}: the song fades into the next one over six seconds, without silence"),
        plays && (40..=65).contains(&both) && silent == 0 && second >= 30,
        (plays, both, silent, second),
    );
    player.send(PlayerIntent::Stop);
}

/// Loads the album and sends what to do with it.
async fn album_do(device: &Device, genre: &str, title: &str, intent: AlbumIntent) {
    let id = album_id(device, genre, title).await;
    let album = device
        .core
        .album_vm("de".to_owned(), id, Arc::clone(&device.player));
    album.send(AlbumIntent::Load);
    must("the album", 30, || {
        matches!(album.view().screen, AlbumScreen::Loaded { .. })
    })
    .await;
    album.send(intent);
}

/// Songs added to the queue while similar ones wait there already, the first of them prepared for the fade.
async fn added_before_similar(server: &Server, f: &mut Findings) {
    let device = server.signed_in("added").await;
    let player = &device.player;
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    let settings = device.core.settings_vm();
    settings.send(MusicSettingsIntent::SetCrossfade { seconds: 6 });
    settings.send(MusicSettingsIntent::SetAutoplaySimilar { on: true });
    album_do(
        &device,
        "Blende",
        "Blende A",
        AlbumIntent::PlayFrom { index: 0 },
    )
    .await;
    let similar = within(30, || player.queue().rows.iter().any(|r| r.by_itself)).await;
    f.check(
        "similar songs come by themselves",
        similar,
        queue_of(player),
    );
    let plays = runs(player, 40).await;
    rest(4).await;
    album_do(&device, "Blende", "Blende B", AlbumIntent::AddToQueue).await;
    must("the added song in the queue", 30, || {
        player.queue().rows.iter().skip(1).any(|r| !r.by_itself)
    })
    .await;
    album_do(&device, "Viel", "Viel 03", AlbumIntent::AddToQueue).await;
    must("the added album in the queue", 30, || {
        player.queue().rows.iter().filter(|r| !r.by_itself).count() == 14
    })
    .await;
    let rows = player.queue().rows.clone();
    let told: Vec<_> = rows
        .iter()
        .map(|r| (r.title.clone(), r.by_itself))
        .collect();
    f.check(
        "what was added stands behind the running song in its order, the similar ones after it",
        rows[1].title.starts_with("Blende B")
            && rows[..14].iter().all(|r| !r.by_itself)
            && rows.len() > 14
            && rows[14..].iter().all(|r| r.by_itself),
        &told,
    );
    let (mut both, mut silent) = (0, 0);
    let until = Instant::now() + Duration::from_secs(50);
    while player.queue().current == Some(0) || both == 0 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        match device.ear.loud([300.0, 900.0]).map(|l| l > 0.02) {
            [true, true] => both += 1,
            [false, false] => silent += 1,
            _ => {}
        }
        if Instant::now() > until {
            break;
        }
    }
    let queue = player.queue();
    let now = queue.current.map(|c| &queue.rows[c as usize]);
    f.check(
        "the added song plays next, and the fade goes into it",
        plays
            && both > 0
            && silent == 0
            && now.is_some_and(|r| !r.by_itself && r.title.starts_with("Blende B")),
        (plays, both, silent, now.map(|r| r.title.clone())),
    );
    // And the one after it.
    rest(8).await;
    player.send(PlayerIntent::Seek { seconds: 30.0 });
    let on = within(30, || player.queue().current == Some(2)).await;
    f.check(
        "after it plays the next one that was added",
        on && player.now().title == rows[2].title && runs(player, 20).await,
        player.now().title,
    );
    player.send(PlayerIntent::Stop);
}

/// The sleep timer runs out while the server is silent and the song asked for is not there yet.
async fn sleep_on_a_slow_server(server: &Server, f: &mut Findings) {
    let device = server.signed_in("sleep").await;
    let player = &device.player;
    player.send(PlayerIntent::NetworkChanged {
        connection: Connection::Wifi,
    });
    let settings = device.core.settings_vm();
    settings.send(MusicSettingsIntent::SetCrossfade { seconds: 0 });
    settings.send(MusicSettingsIntent::SetAutoplaySimilar { on: false });
    album_do(
        &device,
        "Viel",
        "Viel 03",
        AlbumIntent::PlayFrom { index: 0 },
    )
    .await;
    let plays = runs(player, 40).await;
    let set = Instant::now();
    player.send(PlayerIntent::SetSleepTimer {
        choice: SleepChoice::Minutes { minutes: 1 },
    });
    // Nothing is prepared so far down the list: it has to come from the server.
    tokio::time::sleep_until((set + Duration::from_secs(55)).into()).await;
    server.ctl("pause").await;
    play_near_the_end(player, 2);
    let waited = within(3, || player.now().state != PlayState::Playing).await;
    let title = player.now().title;
    tokio::time::sleep_until((set + Duration::from_secs(63)).into()).await;
    let over = player.sleep().choice == SleepChoice::Off;
    server.ctl("resume").await;
    let mut played = 0;
    for _ in 0..150 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        played += usize::from(player.now().state == PlayState::Playing);
    }
    f.check(
        "the sleep timer stops the music although the server was silent at that moment",
        plays && waited && over && played == 0,
        (plays, waited, over, played, player.now().state),
    );
    player.send(PlayerIntent::Play);
    f.check(
        "after the sleep timer the play button plays that song",
        runs(player, 45).await && player.now().title == title,
        (player.now().state, player.now().title),
    );
    player.send(PlayerIntent::Stop);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server of our own on this machine (CHECK_URL ...), started by a script"]
async fn the_core_works_with_this_server() {
    let server = Server::from_env();
    let device = server.signed_in("first").await;
    let mut f = Findings::default();
    println!("ok    signed in to {}", server.kind);
    if std::env::var("CHECK_ONLY").is_ok_and(|v| v == "way") {
        on_the_way(&server, &mut f).await;
        assert!(f.missing.is_empty(), "missing: {:#?}", f.missing);
        return;
    }
    if std::env::var("CHECK_ONLY").is_ok_and(|v| v == "queue") {
        added_before_similar(&server, &mut f).await;
        assert!(f.missing.is_empty(), "missing: {:#?}", f.missing);
        return;
    }
    if std::env::var("CHECK_ONLY").is_ok_and(|v| v == "sleep") {
        sleep_on_a_slow_server(&server, &mut f).await;
        assert!(f.missing.is_empty(), "missing: {:#?}", f.missing);
        return;
    }
    if std::env::var("CHECK_ONLY").is_ok_and(|v| v == "new") {
        added_before_similar(&server, &mut f).await;
        sleep_on_a_slow_server(&server, &mut f).await;
        for kbps in [128, 0] {
            fade(&server, kbps, &mut f).await;
        }
        shuffle_everything(&server, &mut f).await;
        assert!(f.missing.is_empty(), "missing: {:#?}", f.missing);
        return;
    }
    let quick = server.kind != "navidrome";
    let late = if quick {
        server.ctl("code").await
    } else {
        String::new()
    };
    let from = Instant::now();
    genres(&server, &device, &mut f).await;
    quick_connect(&server, &device, &mut f).await;
    // The code expires meanwhile.
    let mut way = Findings::default();
    tokio::join!(on_the_way(&server, &mut way), async {
        if quick {
            old_code(&server, &device, &late, from, &mut f).await;
        }
    });
    f.missing.append(&mut way.missing);
    // An Engine has no switch for it.
    if server.kind == "jellyfin" {
        switched_off(&server, &device, &mut f).await;
    }
    if server.kind == "engine" {
        requests_switch(&server, &device, &mut f).await;
    }
    outages(&server, &device, &mut f).await;
    assert!(f.missing.is_empty(), "missing: {:#?}", f.missing);
}
