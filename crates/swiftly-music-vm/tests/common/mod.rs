#![allow(dead_code, clippy::expect_used, clippy::clone_on_ref_ptr)]

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use swiftly_accounts::MemorySecretStore;
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, Genre, ImageRef, Playlist, SourceKind, Track};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::{AccountKey, MockSource, MusicSource};
use swiftly_music_vm::{
    MusicAccount, MusicCore, MusicHost, Now, PlayRequest, PlaySink, SignInState, SignInVm, Sleeper,
    Spawner, StoredMode,
};
use swiftly_net::MockTransport;
use swiftly_runtime::{Clock, FakeClock};
use swiftly_settings::MemoryStore;

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Holds the effects until the test runs them: no thread, no clock.
#[derive(Default)]
pub struct ManualSpawner(Mutex<Vec<Task>>);

impl Spawner for ManualSpawner {
    fn spawn(&self, task: Task) {
        self.0.lock().expect("lock").push(task);
    }
}

impl ManualSpawner {
    pub fn pending(&self) -> usize {
        self.0.lock().expect("lock").len()
    }

    /// Polls every spawned effect once, again and again while one finishes or spawns another; an
    /// effect that waits (a timer on a fake clock) stays for the next call. No thread, no blocking.
    pub fn poll_all(&self) {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            let tasks: Vec<Task> = std::mem::take(&mut *self.0.lock().expect("lock"));
            if tasks.is_empty() {
                return;
            }
            let mut waiting = Vec::new();
            let mut progressed = false;
            for mut task in tasks {
                match task.as_mut().poll(&mut cx) {
                    std::task::Poll::Ready(()) => progressed = true,
                    std::task::Poll::Pending => waiting.push(task),
                }
            }
            let mut held = self.0.lock().expect("lock");
            let spawned = !held.is_empty();
            held.extend(waiting);
            if !progressed && !spawned {
                return;
            }
        }
    }

    /// Polls the effects spawned so far once each; what they spawn waits for the next call. For
    /// tests that put something in between an effect and the one it starts.
    pub fn poll_once(&self) {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let tasks: Vec<Task> = std::mem::take(&mut *self.0.lock().expect("lock"));
        let mut waiting = Vec::new();
        for mut task in tasks {
            if task.as_mut().poll(&mut cx).is_pending() {
                waiting.push(task);
            }
        }
        let mut held = self.0.lock().expect("lock");
        let spawned = std::mem::take(&mut *held);
        held.extend(waiting);
        held.extend(spawned);
    }

    /// Runs every spawned effect to its end (an effect may spawn the next).
    pub fn run_all(&self) {
        loop {
            let tasks: Vec<Task> = std::mem::take(&mut *self.0.lock().expect("lock"));
            if tasks.is_empty() {
                return;
            }
            for task in tasks {
                futures_executor::block_on(task);
            }
        }
    }
}

/// Completes when the fake clock has moved far enough; the test polls it.
pub struct ClockSleeper(pub FakeClock);

impl Sleeper for ClockSleeper {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let clock = self.0.clone();
        let until = clock.now() + Duration::from_secs_f64(seconds);
        Box::pin(std::future::poll_fn(move |_| {
            if clock.now() >= until {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }))
    }
}

pub struct Rig {
    pub core: MusicCore<MockTransport>,
    pub transport: Arc<MockTransport>,
    pub secrets: Arc<MemorySecretStore>,
    pub store: Arc<MemoryStore>,
    pub spawner: Arc<ManualSpawner>,
    pub dir: PathBuf,
}

fn fresh_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "swiftly-music-vm-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

impl Rig {
    pub fn new(transport: MockTransport) -> Self {
        let dir = fresh_dir();
        Self::with(
            Arc::new(transport),
            Arc::new(MemorySecretStore::default()),
            Arc::new(MemoryStore::new()),
            dir,
        )
    }

    pub fn with(
        transport: Arc<MockTransport>,
        secrets: Arc<MemorySecretStore>,
        store: Arc<MemoryStore>,
        dir: PathBuf,
    ) -> Self {
        let spawner = Arc::new(ManualSpawner::default());
        let core = MusicCore::new(MusicHost {
            transport: Arc::clone(&transport),
            secrets: secrets.clone(),
            store: store.clone(),
            spawner: spawner.clone(),
            data_dir: dir.clone(),
            install_id: "install1".into(),
            device_name: "Paul\u{2019}s Ger\u{e4}t".into(),
            app_version: "1.0.0".into(),
        })
        .expect("core");
        Self {
            core,
            transport,
            secrets,
            store,
            spawner,
            dir,
        }
    }

    /// The same host data after an app restart (a new core over the same stores).
    pub fn restarted(&self) -> Self {
        Self::with(
            Arc::clone(&self.transport),
            Arc::clone(&self.secrets),
            Arc::clone(&self.store),
            self.dir.clone(),
        )
    }

    pub fn vm(&self, tag: &str) -> SignInVm<MockTransport> {
        self.timed_vm(tag, &FakeClock::new())
    }

    /// The sign-in flow on a clock the test moves.
    pub fn timed_vm(&self, tag: &str, clock: &FakeClock) -> SignInVm<MockTransport> {
        self.core.sign_in_vm(
            Locale::parse(tag),
            Arc::new(ClockSleeper(clock.clone())),
            Arc::new(clock.clone()),
        )
    }

    pub fn urls(&self) -> Vec<String> {
        self.transport
            .requests()
            .iter()
            .map(|r| r.url.to_string())
            .collect()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn is_credentials(state: &SignInState) -> bool {
    matches!(state, SignInState::Credentials { .. })
}

/// A Subsonic server that says "missing parameter" to the anonymous ping (how it gives itself
/// away) and answers the signed ping.
pub fn navidrome() -> MockTransport {
    MockTransport::new()
        .route("ping.view", 200, SUBSONIC_ANONYMOUS)
        .route("ping.view", 200, SUBSONIC_OK)
}

pub const SUBSONIC_ANONYMOUS: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#;
pub const SUBSONIC_OK: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0","openSubsonic":true}}"#;
pub const SUBSONIC_WRONG_LOGIN: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#;
pub const JELLYFIN_PUBLIC: &str =
    r#"{"ServerName":"Home","Version":"10.10.3","Id":"abc","ProductName":"Jellyfin Server"}"#;
pub const JELLYFIN_AUTH: &str =
    r#"{"AccessToken":"tok-secret","ServerId":"abc","User":{"Id":"u1","Name":"anna"}}"#;

/// A Jellyfin server: no Subsonic envelope at the rest address, public info, a sign-in.
pub fn jellyfin() -> MockTransport {
    MockTransport::new()
        .route("ping.view", 404, "Not Found")
        .route("System/Info/Public", 200, JELLYFIN_PUBLIC)
        .route("Users/AuthenticateByName", 200, JELLYFIN_AUTH)
}

// ---- the start and album screens

/// The fixed "now" of the tests.
pub const NOW: i64 = 1_700_000_000_000;
pub const DAY: i64 = 86_400_000;

pub fn now() -> Now {
    Arc::new(|| NOW)
}

pub fn account() -> MusicAccount {
    MusicAccount::Subsonic {
        server: "https://music.example.org".into(),
        user: "anna".into(),
        password: "pw".into(),
        api_key: None,
        mode: StoredMode::Token,
        server_name: "Navidrome".into(),
        server_description: "Navidrome 0.64.0".into(),
    }
}

fn album(id: &str, title: &str, artist: &str, artist_id: &str) -> Album {
    Album {
        artist: Some(artist.into()),
        artist_id: Some(artist_id.into()),
        image: Some(ImageRef::new(id)),
        genres: vec!["Pop".into()],
        ..Album::new(id, title)
    }
}

fn track(id: &str, album_id: &str, number: u32, secs: f64, favourite: bool) -> Track {
    Track {
        album_id: Some(album_id.into()),
        track_number: Some(number),
        duration_secs: Some(secs),
        favourite,
        ..Track::new(id, format!("Song {id}"))
    }
}

/// Three albums (a1 added two days ago and never heard, a2 the most played, a3 old), three tracks
/// on a1 (41 minutes), one favourite track, one playlist, two genres.
pub fn music() -> MockSource {
    let a1 = Album {
        year: Some(2023),
        added: Some(NOW - 2 * DAY),
        last_played: Some(NOW - DAY),
        ..album("a1", "Alpha", "Anna", "ar1")
    };
    let a2 = Album {
        play_count: Some(9),
        added: Some(NOW - 90 * DAY),
        last_played: Some(NOW - 2 * DAY),
        ..album("a2", "Beta", "Ben", "ar2")
    };
    let a3 = Album {
        play_count: Some(3),
        added: Some(NOW - 100 * DAY),
        last_played: Some(NOW - 3 * DAY),
        ..album("a3", "Gamma", "Cleo", "ar3")
    };
    let playlist = Playlist {
        track_count: Some(2),
        ..Playlist::new("p1", "Road trip")
    };
    MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![a1, a2, a3])
    .with_tracks(vec![
        track("t1", "a1", 1, 600.0, true),
        Track {
            artists: vec!["Anna".into(), "Dora".into()],
            ..track("t2", "a1", 2, 900.0, false)
        },
        track("t3", "a1", 3, 960.0, false),
    ])
    .with_playlists(vec![PlaylistDetail::with_positions(playlist, vec![])])
    .with_genres(vec![
        Genre {
            album_count: Some(2),
            image: Some(ImageRef::new("a1")),
            ..named_genre("Pop")
        },
        named_genre("Rock"),
    ])
}

/// Signs the mock in as the active account and hands it back for the test to steer.
pub fn sign_in_mock(rig: &Rig, source: MockSource) -> Arc<MockSource> {
    let source = Arc::new(source);
    let dynamic: Arc<dyn MusicSource> = source.clone();
    rig.core.adopt(account(), dynamic);
    source
}

pub fn rig_with(source: MockSource) -> (Rig, Arc<MockSource>) {
    let rig = Rig::new(swiftly_net::MockTransport::new());
    let source = sign_in_mock(&rig, source);
    (rig, source)
}

/// Records what a screen asks the player to play.
#[derive(Default)]
pub struct RecordingSink(Mutex<Vec<PlayRequest>>, Mutex<Vec<(Vec<String>, bool)>>);

impl PlaySink for RecordingSink {
    fn play(&self, request: PlayRequest) {
        self.0.lock().expect("lock").push(request);
    }

    fn enqueue(&self, tracks: Vec<Track>, next: bool) {
        let ids = tracks.into_iter().map(|t| t.id).collect();
        self.1.lock().expect("lock").push((ids, next));
    }
}

impl RecordingSink {
    /// The track ids of every "play next" (`true`) or "add to queue" (`false`).
    pub fn enqueued(&self) -> Vec<(Vec<String>, bool)> {
        self.1.lock().expect("lock").clone()
    }

    pub fn requests(&self) -> Vec<PlayRequest> {
        self.0.lock().expect("lock").clone()
    }
}

fn named_genre(name: &str) -> Genre {
    Genre {
        name: name.into(),
        ..Genre::default()
    }
}
