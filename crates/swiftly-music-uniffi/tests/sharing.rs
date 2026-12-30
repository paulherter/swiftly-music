//! Connecting devices through the exported surface of Music: the code of Music, and a purchase of Music that gives.
#![cfg(feature = "share-receive")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use swiftly_music_uniffi::{
    HttpClient, HttpFailure, KeyValueStore, MusicCore, MusicPlatform, NetRequest, NetResponse,
    ReceiveStep, ReceivedSupport, SecretError, SecretStore, ShareDevice, SharePurchase, ShareStep,
};

struct Platform(String);

impl MusicPlatform for Platform {
    fn device_name(&self) -> String {
        "Pauls Tablet".to_owned()
    }
    fn log(&self, _line: String) {}
    fn data_dir(&self) -> String {
        self.0.clone()
    }
}

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, String>>);

impl SecretStore for Secrets {
    fn get(&self, name: String) -> Result<Option<String>, SecretError> {
        Ok(self.0.lock().unwrap().get(&name).cloned())
    }
    fn set(&self, name: String, value: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(name, value);
        Ok(())
    }
    fn remove(&self, name: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(&name);
        Ok(())
    }
}

#[derive(Default)]
struct Values(Mutex<HashMap<String, Vec<u8>>>);

impl KeyValueStore for Values {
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

/// The service as far as these tests need it: it hands out one code, and names the device behind it.
#[derive(Default)]
struct Service(Mutex<Vec<(String, String)>>);

#[async_trait::async_trait]
impl HttpClient for Service {
    async fn send(&self, request: NetRequest) -> Result<NetResponse, HttpFailure> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let body = String::from_utf8(request.body.clone().unwrap_or_default()).unwrap();
        self.0.lock().unwrap().push((request.url.clone(), body));
        let answer = if request.url.ends_with("/transfer/open") {
            format!(
                r#"{{"code":"ABCD0123","expires":{},"now":{now}}}"#,
                now + 300
            )
        } else if request.url.ends_with("/transfer/peek") {
            format!(
                r#"{{"platform":"windows","name":"PC","expires":{},"now":{now},"seat":{{"state":"free"}}}}"#,
                now + 300
            )
        } else {
            String::new()
        };
        Ok(NetResponse {
            status: if answer.is_empty() { 404 } else { 200 },
            headers: Vec::new(),
            body: answer.into_bytes(),
            url: None,
        })
    }
}

fn core(name: &str) -> (Arc<MusicCore>, Arc<Service>) {
    let dir = std::env::temp_dir().join(format!("swiftly-music-{name}-{}", std::process::id()));
    let service = Arc::new(Service::default());
    let core = MusicCore::new(
        Arc::new(Platform(dir.to_string_lossy().into_owned())),
        Arc::new(Secrets::default()),
        Arc::new(Values::default()),
        Arc::clone(&service) as Arc<dyn HttpClient>,
        "install".to_owned(),
        "1.0.0".to_owned(),
    )
    .unwrap();
    (core, service)
}

#[tokio::test]
async fn music_shows_a_code_that_opens_music_and_says_who_asks() {
    let (core, service) = core("receive");
    let model = core
        .receive_model(ShareDevice::Android, "Pixel 9".to_owned(), "de".to_owned())
        .unwrap();
    let ReceiveStep::Showing { code, link } = model.open().await.unwrap() else {
        panic!("no code");
    };
    assert_eq!(code, "ABCD-0123");
    assert_eq!(link, "https://swiftlyplayer.com/t/music#ABCD0123");
    let asked = service.0.lock().unwrap()[0].1.clone();
    assert!(asked.contains(r#""app":"music""#), "{asked}");
    assert!(asked.contains("Pixel 9"), "{asked}");
    // The same receiver in another language: the code on screen is one and the same.
    let again = core
        .receive_model(ShareDevice::Android, "Pixel 9".to_owned(), "en".to_owned())
        .unwrap();
    assert!(matches!(again.state(), ReceiveStep::Showing { .. }));
    assert_eq!(model.received(String::new()).support, ReceivedSupport::None);
}

#[tokio::test]
async fn a_purchase_of_music_looks_at_the_device_behind_a_code() {
    let (core, service) = core("give");
    let model = core.share_model("de".to_owned()).unwrap();
    let bought = vec![SharePurchase::Apple {
        transaction: "made.for.test".to_owned(),
    }];
    let step = model
        .look(
            "https://swiftlyplayer.com/t/music#ABCD0123".to_owned(),
            bought,
        )
        .await
        .unwrap();
    let ShareStep::Confirm {
        device, replaces, ..
    } = step
    else {
        panic!("{step:?}");
    };
    assert_eq!(device, ShareDevice::Windows);
    assert!(replaces.is_empty());
    assert!(service.0.lock().unwrap()[0].1.contains("made.for.test"));
    // Without a purchase nothing is asked.
    let step = model.look("ABCD0123".to_owned(), Vec::new()).await.unwrap();
    assert!(matches!(step, ShareStep::Failed { .. }), "{step:?}");
    assert_eq!(service.0.lock().unwrap().len(), 1);
}
