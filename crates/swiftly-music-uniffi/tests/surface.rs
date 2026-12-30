//! The exported surface end to end on fake host pieces: platform, stores and HTTP client are
//! implemented here the way the Swift host implements them.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use swiftly_music_uniffi::{
    AlbumIntent, AlbumScreen, AudioEvent, CoreError, HttpClient, HttpFailure, KeyValueStore,
    MusicCore, MusicPlatform, NetRequest, NetResponse, PcmFormat, PcmReader, PcmSink, PlayState,
    PlayerIntent, SecretStore, SignInIntent, SignInStep, SourceKind, StartIntent, StartStatus,
};

const PING_ANONYMOUS: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#;
const PING_OK: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.64.0","openSubsonic":true}}"#;

struct Platform;

impl MusicPlatform for Platform {
    fn device_name(&self) -> String {
        "Test iPhone".to_owned()
    }
    fn log(&self, _line: String) {}
    fn data_dir(&self) -> String {
        std::env::temp_dir()
            .join(format!("swiftly-music-uniffi-{}", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, String>>);

impl SecretStore for Secrets {
    fn get(&self, name: String) -> Result<Option<String>, swiftly_music_uniffi::SecretError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&name)
            .cloned())
    }
    fn set(&self, name: String, value: String) -> Result<(), swiftly_music_uniffi::SecretError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, value);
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

#[derive(Default)]
struct Values(Mutex<HashMap<String, Vec<u8>>>);

impl KeyValueStore for Values {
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

/// A Subsonic server that only knows `ping`: anonymous it answers "parameter missing", with a name it says ok.
struct Http;

#[async_trait::async_trait]
impl HttpClient for Http {
    async fn send(&self, request: NetRequest) -> Result<NetResponse, HttpFailure> {
        let (status, body) = if request.url.contains("ping.view") {
            if request.url.contains("u=") {
                (200, PING_OK)
            } else {
                (200, PING_ANONYMOUS)
            }
        } else {
            (404, "")
        };
        Ok(NetResponse {
            status,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
            url: None,
        })
    }
}

/// A sink that only records what the engine tells it.
#[derive(Default)]
struct Sink(Mutex<Vec<String>>);

impl PcmSink for Sink {
    fn start(&self, format: PcmFormat, _reader: Arc<PcmReader>) {
        self.note(format!("start {}", format.rate));
    }
    fn stop(&self) {
        self.note("stop".to_owned());
    }
    fn set_playing(&self, playing: bool) {
        self.note(format!("playing {playing}"));
    }
    fn flush(&self) {
        self.note("flush".to_owned());
    }
    fn buffered_seconds(&self) -> f64 {
        0.0
    }
}

impl Sink {
    fn note(&self, call: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

fn core(secrets: Arc<Secrets>) -> Arc<MusicCore> {
    MusicCore::new(
        Arc::new(Platform),
        secrets,
        Arc::new(Values::default()),
        Arc::new(Http),
        "install-1".to_owned(),
        "1.0".to_owned(),
    )
    .expect("core")
}

async fn until<F: Fn() -> bool>(wait: impl AsyncFn(u64) -> Result<u64, CoreError>, done: F) {
    let mut seen = 0;
    for _ in 0..40 {
        if done() {
            return;
        }
        let next = tokio::time::timeout(Duration::from_secs(5), wait(seen))
            .await
            .expect("a change within 5 s")
            .expect("changed");
        seen = next;
    }
    assert!(done(), "the condition never held");
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_through_the_exported_objects() {
    let secrets = Arc::new(Secrets::default());
    let core = core(Arc::clone(&secrets));
    assert!(core.accounts().rows.is_empty());

    let vm = core.sign_in_vm("de".to_owned());
    assert_eq!(vm.view().step, SignInStep::Address);
    vm.send(SignInIntent::SubmitAddress {
        address: "https://music.example.org".to_owned(),
        headers: Vec::new(),
    });
    until(
        async |seen| vm.changed(seen).await.map(|c| c.version),
        || vm.view().step == SignInStep::Credentials,
    )
    .await;
    assert_eq!(vm.view().server_kind, Some(SourceKind::Subsonic));

    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".to_owned(),
        password: "pw".to_owned(),
    });
    until(
        async |seen| vm.changed(seen).await.map(|c| c.version),
        || vm.view().step == SignInStep::SignedIn,
    )
    .await;

    let accounts = core.accounts();
    assert_eq!(accounts.rows.len(), 1);
    assert_eq!(accounts.rows[0].kind, SourceKind::Subsonic);
    assert!(accounts.rows[0].active);
    assert!(secrets.get("musik.konten".to_owned()).unwrap().is_some());

    // A second core over the same secret store finds the account again.
    let again = self::core(secrets);
    assert_eq!(again.accounts().rows.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_view_models_start_in_their_first_state() {
    let core = core(Arc::new(Secrets::default()));

    let start = core.start_vm("de".to_owned());
    start.send(StartIntent::Load);
    assert_eq!(start.status(), StartStatus::SignedOut);
    assert!(start.rails().rails.is_empty());

    let sink = Arc::new(Sink::default());
    let player = core
        .player_vm(Arc::clone(&sink) as Arc<dyn PcmSink>, None)
        .expect("player");
    assert_eq!(player.now().state, PlayState::Idle);
    assert!(player.queue().rows.is_empty());
    assert!(player.mono_now() >= 0.0);
    player.send(PlayerIntent::Seek { seconds: 3.0 });
    player.engine_event(AudioEvent::Paused);

    let album = core.album_vm("de".to_owned(), "a1".to_owned(), Arc::clone(&player));
    album.send(AlbumIntent::Load);
    assert!(matches!(
        album.view().screen,
        AlbumScreen::Loading | AlbumScreen::Error { .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cover_is_tinted_once_and_remembered() {
    let core = core(Arc::new(Secrets::default()));
    let red: Vec<u8> = [200u8, 30, 30, 255].repeat(16 * 16);
    let key = "https://music.example.org/cover.jpg".to_owned();

    assert!(core.tint(key.clone()).is_none());
    let tint = core
        .cover_seen(key.clone(), red.clone(), 16, 16)
        .expect("tint");
    assert_eq!(core.tint(key.clone()), Some(tint));
    assert!(tint.hue < 40.0 || tint.hue > 320.0, "red hue {}", tint.hue);
    // A buffer that does not fit its size gives nothing.
    assert!(core.cover_seen("x".to_owned(), red, 5, 5).is_none());
}

/// Music's looks: only the original and the season's, which is worn over a restart and given back after the season.
#[test]
fn a_seasons_look_is_offered_worn_and_given_back() {
    const NOVEMBER: f64 = 1_795_176_000.0; // 2026-11-20, noon
    const DECEMBER: f64 = 1_798_372_800.0; // 2026-12-27, noon
    const JANUARY: f64 = 1_800_100_800.0; // 2027-01-16, noon
    let values = Arc::new(Values::default());
    // Each call is a fresh start of the app over the same device.
    let started = || {
        MusicCore::new(
            Arc::new(Platform),
            Arc::new(Secrets::default()),
            Arc::clone(&values) as Arc<dyn KeyValueStore>,
            Arc::new(Http),
            "install-1".to_owned(),
            "1.0".to_owned(),
        )
        .expect("core")
        .look_model()
    };

    let looks = started();
    assert_eq!(looks.free_looks(NOVEMBER, 0), ["original"]);
    assert_eq!(looks.free_looks(DECEMBER, 0), ["original", "winter"]);
    looks.claim("winter".to_owned()).unwrap();

    let looks = started();
    assert!(!looks.end_season(DECEMBER, 0).unwrap());
    assert_eq!(looks.saved().look_id, "winter");
    assert_eq!(looks.selection().look_id, "winter");

    let looks = started();
    assert!(looks.end_season(JANUARY, 0).unwrap());
    assert_eq!(looks.saved().look_id, "original");
    assert_eq!(looks.free_looks(JANUARY, 0), ["original"]);
    assert_eq!(started().selection().look_id, "original");
}
