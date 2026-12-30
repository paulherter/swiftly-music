//! Time to first sound against the public demo servers (never runs by default):
//! `cargo test -p swiftly-music-uniffi --test first_sound_live -- --ignored --nocapture`.
//!
//! The REAL core and the REAL engine run (sign-in, album page, player view model, range source, probe,
//! decoder); only the host pieces are fakes: an HTTP client over reqwest that logs every request with
//! its start offset, duration, `Range` and answer size, and a PCM sink that pulls like a feeder thread
//! and notes when the first frame arrives. The log goes to `SWIFTLY_FIRST_SOUND_LOG` (default: stdout).
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::panic
)]

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use swiftly_music_uniffi::{
    AlbumIntent, AlbumScreen, HttpClient, HttpFailure, KeyValueStore, MusicCore, MusicPlatform,
    NetMethod, NetRequest, NetResponse, PcmFormat, PcmReader, PcmSink, PlayState, PlayerIntent,
    SecretStore, SignInIntent, SignInStep,
};

type Log = Arc<Mutex<Vec<String>>>;

struct Platform;
impl MusicPlatform for Platform {
    fn device_name(&self) -> String {
        "Timing test".to_owned()
    }
    fn log(&self, line: String) {
        eprintln!("core log: {line}");
    }
    fn data_dir(&self) -> String {
        std::env::temp_dir()
            .join(format!("first-sound-live-{}", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Default)]
struct Memory(Mutex<HashMap<String, Vec<u8>>>);
impl SecretStore for Memory {
    fn get(&self, name: String) -> Result<Option<String>, swiftly_music_uniffi::SecretError> {
        let m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(m.get(&name).and_then(|v| String::from_utf8(v.clone()).ok()))
    }
    fn set(&self, name: String, value: String) -> Result<(), swiftly_music_uniffi::SecretError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, value.into_bytes());
        Ok(())
    }
    fn remove(&self, name: String) -> Result<(), swiftly_music_uniffi::SecretError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&name);
        Ok(())
    }
}
impl KeyValueStore for Memory {
    fn get(&self, key: String) -> Option<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned()
    }
    fn set(&self, key: String, value: Vec<u8>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }
    fn remove(&self, key: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key);
    }
}

/// Real HTTP (reqwest, one client like URLSession) that logs every request of the core.
struct Timed {
    client: swiftly_net::ReqwestTransport,
    /// The core's runtime has no IO driver (the real host does the HTTP): reqwest runs here.
    io: &'static tokio::runtime::Runtime,
    t0: Mutex<Instant>,
    log: Log,
    quiet: AtomicBool,
}

impl Timed {
    fn mark(&self) {
        *self.t0.lock().unwrap() = Instant::now();
    }
    fn ms(&self) -> u128 {
        self.t0.lock().unwrap().elapsed().as_millis()
    }
}

/// The address without credentials (`u t s p apiKey` and friends).
fn clean(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let keep: Vec<&str> = query
        .split('&')
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("");
            !matches!(
                k,
                "u" | "t"
                    | "s"
                    | "p"
                    | "apiKey"
                    | "api_key"
                    | "ApiKey"
                    | "deviceId"
                    | "mediaSourceId"
            )
        })
        .collect();
    format!("{base}?{}", keep.join("&"))
}

#[async_trait::async_trait]
impl HttpClient for Timed {
    async fn send(&self, request: NetRequest) -> Result<NetResponse, HttpFailure> {
        let started = self.ms();
        let began = Instant::now();
        use swiftly_net::{HttpRequest, HttpTransport, Method, Url};
        let method = match request.method {
            NetMethod::Get => Method::Get,
            NetMethod::Post => Method::Post,
            NetMethod::Put => Method::Put,
            NetMethod::Delete => Method::Delete,
            NetMethod::Patch => Method::Patch,
        };
        let mut req = HttpRequest::new(method, Url::parse(&request.url).unwrap());
        let mut range = String::new();
        for h in &request.headers {
            if h.name.eq_ignore_ascii_case("range") {
                range = h.value.clone();
            }
            req.set_header(&h.name, &h.value);
        }
        req.body = request.body.clone();
        let client = self.client.clone();
        let sent = self
            .io
            .spawn(async move { client.send(req).await })
            .await
            .expect("io task");
        let ttfb = began.elapsed().as_millis();
        let (status, headers, body) = match sent {
            Ok(r) => {
                let headers: Vec<_> = r
                    .headers
                    .iter()
                    .map(|(k, v)| swiftly_music_uniffi::NetHeader {
                        name: k.clone(),
                        value: v.clone(),
                    })
                    .collect();
                (r.status, headers, r.body)
            }
            Err(e) => {
                self.note(format!(
                    "+{started:>6} ms {:>6} ms  ERR {e:?}  {}",
                    began.elapsed().as_millis(),
                    clean(&request.url)
                ));
                return Err(HttpFailure::Network { code: -1 });
            }
        };
        let total = began.elapsed().as_millis();
        if !self.quiet.load(Ordering::Relaxed) {
            self.note(format!(
                "+{started:>6} ms  ttfb {ttfb:>5}  total {total:>5} ms  {status}  {:>9} B  {}{}",
                body.len(),
                if range.is_empty() {
                    String::new()
                } else {
                    format!("[{range}] ")
                },
                clean(&request.url)
            ));
        }
        Ok(NetResponse {
            status,
            headers,
            body,
            url: None,
        })
    }
}

impl Timed {
    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

/// Pulls PCM like a feeder thread and records the first frame.
struct Sink {
    t0: Mutex<Instant>,
    log: Log,
    first_frame: Mutex<Option<u128>>,
    /// The engine's item number of the last PCM frame that was pulled (a new song = a new number).
    last_item: Mutex<u64>,
    started: Mutex<Option<u128>>,
    playing: Mutex<Option<u128>>,
    stop: AtomicBool,
}

impl Sink {
    fn reset(&self) {
        *self.t0.lock().unwrap() = Instant::now();
        *self.first_frame.lock().unwrap() = None;
        *self.started.lock().unwrap() = None;
        *self.playing.lock().unwrap() = None;
    }
    fn ms(&self) -> u128 {
        self.t0.lock().unwrap().elapsed().as_millis()
    }
}

impl PcmSink for Sink {
    fn start(&self, format: PcmFormat, reader: Arc<PcmReader>) {
        let at = self.ms();
        self.started.lock().unwrap().get_or_insert(at);
        self.log
            .lock()
            .unwrap()
            .push(format!("+{at:>6} ms  sink.start {} Hz", format.rate));
        self.stop.store(false, Ordering::Relaxed);
        let me = Arc::new(());
        let _ = me;
        let (t0, first) = (
            self.t0.lock().unwrap().to_owned(),
            &self.first_frame as *const Mutex<Option<u128>> as usize,
        );
        let _ = (t0, first);
        // The feeder lives in the test (`feed`), which reads `reader` through this slot.
        FEED.lock().unwrap().replace(reader);
    }
    fn stop(&self) {
        FEED.lock().unwrap().take();
    }
    fn set_playing(&self, playing: bool) {
        if playing {
            let at = self.ms();
            self.playing.lock().unwrap().get_or_insert(at);
            self.log
                .lock()
                .unwrap()
                .push(format!("+{at:>6} ms  sink.set_playing(true)"));
        }
    }
    fn flush(&self) {}
    fn buffered_seconds(&self) -> f64 {
        0.0
    }
}

static FEED: Mutex<Option<Arc<PcmReader>>> = Mutex::new(None);

struct Rig {
    core: Arc<MusicCore>,
    http: Arc<Timed>,
    sink: Arc<Sink>,
    player: Arc<swiftly_music_uniffi::PlayerVm>,
    log: Log,
}

async fn rig(server: &str, name: &str, password: &str) -> Rig {
    let log: Log = Arc::default();
    let http = Arc::new(Timed {
        client: swiftly_net::ReqwestTransport::new().unwrap(),
        io: Box::leak(Box::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        )),
        t0: Mutex::new(Instant::now()),
        log: Arc::clone(&log),
        quiet: AtomicBool::new(false),
    });
    let memory = Arc::new(Memory::default());
    let core = MusicCore::new(
        Arc::new(Platform),
        Arc::clone(&memory) as Arc<dyn SecretStore>,
        memory,
        Arc::clone(&http) as Arc<dyn HttpClient>,
        "first-sound-live".to_owned(),
        "1.0".to_owned(),
    )
    .expect("core");
    let vm = core.sign_in_vm("en".to_owned());
    vm.send(SignInIntent::SubmitAddress {
        address: server.to_owned(),
        headers: Vec::new(),
    });
    wait(|| vm.view().step == SignInStep::Credentials).await;
    vm.send(SignInIntent::SubmitCredentials {
        name: name.to_owned(),
        password: password.to_owned(),
    });
    wait(|| vm.view().step == SignInStep::SignedIn).await;
    let sink = Arc::new(Sink {
        t0: Mutex::new(Instant::now()),
        log: Arc::clone(&log),
        first_frame: Mutex::default(),
        last_item: Mutex::default(),
        started: Mutex::default(),
        playing: Mutex::default(),
        stop: AtomicBool::new(false),
    });
    let player = core
        .player_vm(Arc::clone(&sink) as Arc<dyn PcmSink>, None)
        .expect("player");
    Rig {
        core,
        http,
        sink,
        player,
        log,
    }
}

async fn wait(done: impl Fn() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("condition never held");
}

/// The feeder: pulls 20 ms blocks at real-time pace and notes the first frame.
fn spawn_feeder(sink: Arc<Sink>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(5));
            let reader = FEED.lock().unwrap().clone();
            let Some(reader) = reader else { continue };
            let chunk = reader.pull(960);
            if !chunk.samples.is_empty() {
                *sink.last_item.lock().unwrap() = chunk.item;
                let at = sink.ms();
                sink.first_frame.lock().unwrap().get_or_insert(at);
            }
        }
    });
}

fn out(line: &str) {
    println!("{line}");
    if let Ok(path) = std::env::var("SWIFTLY_FIRST_SOUND_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Plays row `index` of `album` and reports the steps until the first frame.
async fn first_sound(r: &Rig, label: &str, album: &str, index: u32) -> Option<u128> {
    let view = r
        .core
        .album_vm("en".to_owned(), album.to_owned(), Arc::clone(&r.player));
    view.send(AlbumIntent::Load);
    wait(|| matches!(view.view().screen, AlbumScreen::Loaded { .. })).await;
    r.log.lock().unwrap().clear();
    r.player.send(PlayerIntent::Stop);
    tokio::time::sleep(Duration::from_millis(300)).await;
    r.log.lock().unwrap().clear();
    r.sink.reset();
    r.http.mark();
    view.send(AlbumIntent::PlayFrom { index });
    let mut got = None;
    for _ in 0..1200 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if let Some(t) = *r.sink.first_frame.lock().unwrap() {
            got = Some(t);
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    out(&format!(
        "== {label}: first frame {} ms (sink.start {:?} ms, set_playing {:?} ms), state {:?}",
        got.map_or("NEVER".to_owned(), |t| t.to_string()),
        *r.sink.started.lock().unwrap(),
        *r.sink.playing.lock().unwrap(),
        r.player.now().state
    ));
    skip_to_next(r, label, false).await;
    let mut lines = r.log.lock().unwrap().clone();
    lines.sort();
    for l in lines {
        out(&format!("   {l}"));
    }
    got
}

/// "Next" while a song plays: the time until the next song is the running one and playing, and
/// until the first PCM frame of it reaches the sink (the second is what the ear hears).
/// `keep_log`: the request log stays (a timeline with the skip marked in it).
async fn skip_to_next(r: &Rig, label: &str, keep_log: bool) {
    let before = r.player.now().title;
    if keep_log {
        r.log
            .lock()
            .unwrap()
            .push(format!("+{:>6} ms  >>> NEXT", r.http.ms()));
    } else {
        r.log.lock().unwrap().clear();
    }
    let item_before = *r.sink.last_item.lock().unwrap();
    r.sink.reset();
    let began = Instant::now();
    r.player.send(PlayerIntent::Next);
    let mut took = None;
    let mut heard = None;
    for _ in 0..2000 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let now = r.player.now();
        if took.is_none() && now.title != before && now.state == PlayState::Playing {
            took = Some(began.elapsed().as_millis());
        }
        if heard.is_none() && *r.sink.last_item.lock().unwrap() != item_before {
            heard = Some(began.elapsed().as_millis());
        }
        if heard.is_some() && took.is_some() {
            break;
        }
    }
    out(&format!(
        "== {label}: skip to next: state {} ms, first PCM frame {} ms (target < 300)",
        took.map_or("NEVER".to_owned(), |t| t.to_string()),
        heard.map_or("NEVER".to_owned(), |t| t.to_string())
    ));
}

/// One plain request for discovery (not logged), answer parsed as JSON.
async fn json(
    method: swiftly_net::Method,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    use swiftly_net::{HttpRequest, HttpTransport, Url};
    let mut req = HttpRequest::new(method, Url::parse(url).unwrap());
    for (n, v) in headers {
        req.set_header(n, v);
    }
    if let Some(b) = body {
        req.set_header("Content-Type", "application/json");
        req.body = Some(b.to_string().into_bytes());
    }
    let t = swiftly_net::ReqwestTransport::new().unwrap();
    let r = t.send(req).await.unwrap();
    serde_json::from_slice(&r.body).unwrap()
}

#[derive(Debug)]
struct Song {
    suffix: String,
    album: String,
    id: String,
}

/// Songs of the Subsonic demo by file suffix, via the plain REST API.
async fn subsonic_songs(base: &str) -> Vec<Song> {
    let auth = "u=demo&p=demo&v=1.16.1&c=timing&f=json";
    let mut per: HashMap<String, Song> = HashMap::new();
    let v = json(
        swiftly_net::Method::Get,
        &format!("{base}/rest/getRandomSongs.view?{auth}&size=500"),
        &[],
        None,
    )
    .await;
    for s in v["subsonic-response"]["randomSongs"]["song"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let suffix = s["suffix"].as_str().unwrap_or("?").to_owned();
        per.entry(suffix.clone()).or_insert(Song {
            suffix,
            album: s["albumId"].as_str().unwrap_or("").to_owned(),
            id: s["id"].as_str().unwrap_or("").to_owned(),
        });
    }
    let mut all: Vec<_> = per.into_values().collect();
    all.sort_by(|a, b| a.suffix.cmp(&b.suffix));
    all
}

async fn index_in_album(base: &str, song: &Song) -> u32 {
    let v = json(
        swiftly_net::Method::Get,
        &format!(
            "{base}/rest/getAlbum.view?u=demo&p=demo&v=1.16.1&c=timing&f=json&id={}",
            song.album
        ),
        &[],
        None,
    )
    .await;
    v["subsonic-response"]["album"]["song"]
        .as_array()
        .and_then(|a| a.iter().position(|s| s["id"].as_str() == Some(&song.id)))
        .unwrap_or(0) as u32
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: https://demo.navidrome.org (demo/demo)"]
async fn navidrome_demo_first_sound_per_format() {
    let base = "https://demo.navidrome.org";
    let songs = subsonic_songs(base).await;
    out(&format!(
        "# navidrome demo: formats found {:?}",
        songs.iter().map(|s| s.suffix.as_str()).collect::<Vec<_>>()
    ));
    let r = rig(base, "demo", "demo").await;
    spawn_feeder(Arc::clone(&r.sink));
    for s in &songs {
        let index = index_in_album(base, s).await;
        first_sound(
            &r,
            &format!("navidrome {} song {}", s.suffix, s.id),
            &s.album,
            index,
        )
        .await;
    }
    let _ = (PlayState::Idle,);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: https://demo.jellyfin.org/stable (demo, no password)"]
async fn jellyfin_demo_first_sound() {
    let base = "https://demo.jellyfin.org/stable";
    let auth = json(
        swiftly_net::Method::Post,
        &format!("{base}/Users/AuthenticateByName"),
        &[(
            // Jellyfin 12 no longer reads `X-Emby-Authorization` (the demo answers 400 HTML).
            "Authorization",
            "MediaBrowser Client=\"timing\", Device=\"t\", DeviceId=\"first-sound\", Version=\"1\"",
        )],
        Some(serde_json::json!({"Username": "demo", "Pw": ""})),
    )
    .await;
    let token = auth["AccessToken"].as_str().unwrap().to_owned();
    let user = auth["User"]["Id"].as_str().unwrap().to_owned();
    let albums = json(
        swiftly_net::Method::Get,
        &format!("{base}/Items?UserId={user}&IncludeItemTypes=MusicAlbum&Recursive=true&Limit=3"),
        &[(
            "Authorization",
            &format!(
                "MediaBrowser Client=\"timing\", Device=\"t\", DeviceId=\"first-sound\", Version=\"1\", Token=\"{token}\""
            ),
        )],
        None,
    )
    .await;
    let r = rig(base, "demo", "").await;
    spawn_feeder(Arc::clone(&r.sink));
    for a in albums["Items"].as_array().cloned().unwrap_or_default() {
        let id = a["Id"].as_str().unwrap().to_owned();
        first_sound(&r, &format!("jellyfin album {}", a["Name"]), &id, 0).await;
    }
}

/// Ten skips in a row on the album with the most songs (a skip on a one-song album never changes the title).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: https://demo.jellyfin.org/stable (demo, no password)"]
async fn jellyfin_demo_ten_skips() {
    let base = "https://demo.jellyfin.org/stable";
    let header =
        "MediaBrowser Client=\"timing\", Device=\"t\", DeviceId=\"first-sound\", Version=\"1\"";
    let auth = json(
        swiftly_net::Method::Post,
        &format!("{base}/Users/AuthenticateByName"),
        &[("Authorization", header)],
        Some(serde_json::json!({"Username": "demo", "Pw": ""})),
    )
    .await;
    let token = auth["AccessToken"].as_str().unwrap().to_owned();
    let user = auth["User"]["Id"].as_str().unwrap().to_owned();
    let with_token = format!("{header}, Token=\"{token}\"");
    let albums = json(
        swiftly_net::Method::Get,
        &format!("{base}/Items?UserId={user}&IncludeItemTypes=MusicAlbum&Recursive=true&Limit=100"),
        &[("Authorization", &with_token)],
        None,
    )
    .await;
    let mut pick = None;
    for a in albums["Items"].as_array().cloned().unwrap_or_default() {
        let id = a["Id"].as_str().unwrap().to_owned();
        let songs = json(
            swiftly_net::Method::Get,
            &format!(
                "{base}/Items?UserId={user}&ParentId={id}&IncludeItemTypes=Audio&Recursive=true"
            ),
            &[("Authorization", &with_token)],
            None,
        )
        .await;
        let n = songs["Items"].as_array().map_or(0, Vec::len);
        out(&format!("# album {} has {n} songs", a["Name"]));
        if pick
            .as_ref()
            .is_none_or(|p: &(String, String, usize)| p.2 < n)
        {
            pick = Some((id, a["Name"].to_string(), n));
        }
    }
    let (id, name, _) = pick.expect("an album");
    let r = rig(base, "demo", "").await;
    spawn_feeder(Arc::clone(&r.sink));
    first_sound(&r, &format!("jellyfin album {name}"), &id, 0).await;
    // The demo has no album of more than 2 songs: repeat-all keeps "next" changing the song.
    r.player.send(PlayerIntent::SetRepeat {
        repeat: swiftly_music_uniffi::Repeat::All,
    });
    // The wait between skips (ms) is `SWIFTLY_SKIP_DWELL_MS` (default 1500).
    let dwell: u64 = std::env::var("SWIFTLY_SKIP_DWELL_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(dwell)).await;
        skip_to_next(&r, &format!("jellyfin album {name}"), true).await;
    }
    let mut lines = r.log.lock().unwrap().clone();
    lines.sort();
    for l in lines {
        out(&format!("   {l}"));
    }
}
