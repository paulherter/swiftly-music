//! Timing of the lyrics chain against the public servers (never runs by default):
//! `cargo test -p swiftly-music --test lyrics_timing_live -- --ignored --nocapture`.
//! Every request of the chain is logged with its start offset, its duration and its status, so
//! a slow step or a serial hop shows in the numbers.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::print_stdout)]

use std::sync::{Arc, Mutex};
use std::time::Instant;

use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_music::lrclib::LrcLibClient;
use swiftly_music::lyrics_lookup::LyricsLookup;
use swiftly_music::source::MusicSource;
use swiftly_music::{SubsonicMusic, Track};
use swiftly_net::{
    ErrorKind, HttpRequest, HttpResponse, HttpTransport, LayerConfig, LayeredTransport,
    ReqwestTransport, TokioTimer,
};
use swiftly_subsonic::{Credentials, SubsonicClient};

/// Logs every request that passes.
struct Timed<T> {
    inner: Arc<T>,
    t0: Instant,
    log: Arc<Mutex<Vec<String>>>,
}

impl<T> Clone for Timed<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            t0: self.t0,
            log: Arc::clone(&self.log),
        }
    }
}

impl<T: HttpTransport + 'static> HttpTransport for Timed<T> {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl std::future::Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        let me = self.clone();
        async move {
            let host = request.url.host_str().unwrap_or("").to_owned();
            let path = request.url.path().to_owned();
            let start = me.t0.elapsed();
            let began = Instant::now();
            let answer = me.inner.send(request).await;
            let status = match &answer {
                Ok(a) => a.status.to_string(),
                Err(e) => format!("ERR {e:?}"),
            };
            me.log.lock().unwrap().push(format!(
                "    +{:>5} ms  {:>5} ms  {host}{path}  {status}",
                start.as_millis(),
                began.elapsed().as_millis()
            ));
            answer
        }
    }
}

#[test]
#[ignore = "needs the internet: demo.navidrome.org (demo/demo) and lrclib.net"]
fn lyrics_chain_timing_against_the_demo() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let log = Arc::new(Mutex::new(Vec::new()));
            // As the app builds it (swiftly-uniffi `CoreTransport`): the layer in front of the host.
            let layered = LayeredTransport::with_config(
                ReqwestTransport::new().expect("transport"),
                Arc::new(TokioTimer),
                LayerConfig {
                    max_per_host: 12,
                    deadline: std::time::Duration::from_secs(21),
                    ..LayerConfig::default()
                },
            );
            let transport = Timed {
                inner: Arc::new(layered),
                t0: Instant::now(),
                log: Arc::clone(&log),
            };
            let credentials =
                Credentials::new("https://demo.navidrome.org", "demo", "demo").unwrap();
            let (client, _) = SubsonicClient::connect(transport.clone(), credentials)
                .await
                .expect("sign in");
            let source = SubsonicMusic::new(client);
            let cache = EntityCache::in_memory(CacheConfig::default()).unwrap();
            let lookup = LyricsLookup::new(
                cache,
                LrcLibClient::new(transport.clone(), "timing-test"),
                Arc::new(TokioTimer),
            );

            let mut tracks: Vec<Track> = Vec::new();
            for term in ["A Tooth For An Eye", "Full of Fire", "1/2 player game"] {
                let found = source.search(term).await.expect("search");
                tracks.push(found.tracks.into_iter().next().expect("a song"));
            }
            for track in &tracks {
                for round in ["cold", "second ask (cache)"] {
                    log.lock().unwrap().clear();
                    let began = Instant::now();
                    let out = lookup.find(&source, track, true).await;
                    let took = began.elapsed();
                    println!(
                        "TIMING {:?} / {:?} / {:?} ({:?} s): {round}: {} ms -> {}",
                        track.title,
                        track.artist,
                        track.album,
                        track.duration_secs,
                        took.as_millis(),
                        match &out {
                            Ok(o) => format!(
                                "found={:?} settled={}",
                                o.found.as_ref().map(|f| f.origin),
                                o.settled
                            ),
                            Err(e) => format!("error {e:?}"),
                        }
                    );
                    for line in log.lock().unwrap().iter() {
                        println!("{line}");
                    }
                }
            }
        });
}

/// A server that takes the connection and never answers (a NAS that fell asleep, a proxy that
/// holds the call): the song's text must still come from LrcLib in about a second.
#[test]
#[ignore = "needs the internet: lrclib.net"]
fn a_server_that_never_answers_does_not_hold_lrclib_back() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let held = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&held);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            keep.lock().unwrap().push(stream);
        }
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let log = Arc::new(Mutex::new(Vec::new()));
            let layered = LayeredTransport::with_config(
                ReqwestTransport::new().expect("transport"),
                Arc::new(TokioTimer),
                LayerConfig {
                    max_per_host: 12,
                    deadline: std::time::Duration::from_secs(21),
                    ..LayerConfig::default()
                },
            );
            let transport = Timed {
                inner: Arc::new(layered),
                t0: Instant::now(),
                log: Arc::clone(&log),
            };
            let credentials =
                Credentials::new(&format!("http://127.0.0.1:{port}"), "demo", "demo").unwrap();
            let source = SubsonicMusic::new(SubsonicClient::new(transport.clone(), credentials));
            let lookup = LyricsLookup::new(
                EntityCache::in_memory(CacheConfig::default()).unwrap(),
                LrcLibClient::new(transport.clone(), "timing-test"),
                Arc::new(TokioTimer),
            );
            let track = Track {
                artist: Some("The Knife".into()),
                album: Some("Shaking The Habitual".into()),
                duration_secs: Some(364.0),
                ..Track::new("blackhole", "A Tooth for an Eye")
            };
            let began = Instant::now();
            let out = lookup.find(&source, &track, true).await;
            println!(
                "TIMING blackhole server + live LrcLib: {} ms -> {}",
                began.elapsed().as_millis(),
                match &out {
                    Ok(o) => format!(
                        "found={:?} settled={}",
                        o.found.as_ref().map(|f| f.origin),
                        o.settled
                    ),
                    Err(e) => format!("error {e:?}"),
                }
            );
            for line in log.lock().unwrap().iter() {
                println!("{line}");
            }
        });
}
