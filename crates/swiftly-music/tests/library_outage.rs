//! The library page against a server that answered a moment ago and is gone now, through the real sources: what a source
//! remembers for paging is no answer of the server.
#![allow(clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_executor::block_on;
use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_jellyfin::{ClientConfig, JellyfinClient, ServerKind, Session};
use swiftly_music::jellyfin_source::JellyfinMusic;
use swiftly_music::library::Library;
use swiftly_music::source::MusicSource;
use swiftly_music::{MusicError, SubsonicMusic};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, MockTransport};
use swiftly_rules::natural_order::StandardCollator;
use swiftly_subsonic::{Credentials, SubsonicClient};

const SERVER: &str = "https://music.example.org";

/// A server that can be switched off.
struct Line {
    server: MockTransport,
    down: Arc<AtomicBool>,
}

impl HttpTransport for Line {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, ErrorKind> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ErrorKind::Network { code: -1004 });
        }
        self.server.send(request).await
    }
}

fn line(server: MockTransport) -> (Line, Arc<AtomicBool>) {
    let down = Arc::new(AtomicBool::new(false));
    let line = Line {
        server,
        down: Arc::clone(&down),
    };
    (line, down)
}

fn says_that_the_server_is_gone(source: &dyn MusicSource, down: &AtomicBool) {
    let cache = EntityCache::in_memory(CacheConfig::default()).expect("cache");
    let mut library = Library::new(Arc::new(StandardCollator::new("de").expect("collator")));
    block_on(library.refresh(source, &cache, true));
    assert_eq!(library.unreached(), None, "the server answered");

    down.store(true, Ordering::SeqCst);
    block_on(library.refresh(source, &cache, true));
    assert!(
        matches!(library.unreached(), Some(MusicError::Net(_))),
        "{:?}",
        library.unreached()
    );

    down.store(false, Ordering::SeqCst);
    block_on(library.refresh(source, &cache, true));
    assert_eq!(library.unreached(), None, "there again");
}

#[test]
fn a_subsonic_server_that_is_gone_is_told_although_its_artists_are_remembered() {
    let empty = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
    let artists = include_str!("../../swiftly-subsonic/tests/fixtures/getArtists.json");
    let (line, down) = line(
        MockTransport::new()
            .route("getArtists.view", 200, artists)
            .fallback(HttpResponse::new(200, empty)),
    );
    let credentials = Credentials::new(SERVER, "demo", "demo").expect("credentials");
    let source = SubsonicMusic::new(SubsonicClient::new(line, credentials));
    says_that_the_server_is_gone(&source, &down);
}

#[test]
fn a_jellyfin_server_and_the_engine_that_are_gone_are_told() {
    for kind in [ServerKind::Jellyfin, ServerKind::Swiftly] {
        let (line, down) = line(MockTransport::new());
        let config = ClientConfig::new("g", "iPhone", "1.0.0");
        let client = JellyfinClient::new(line, SERVER, config).expect("client");
        client.set_session(Some(Session {
            access_token: "tok".into(),
            user_id: "u1".into(),
            user_name: "Paula".into(),
            server_url: SERVER.into(),
            kind,
        }));
        let source = JellyfinMusic::from_client(client).expect("source");
        says_that_the_server_is_gone(&source, &down);
    }
}
