//! Smoke test against the public Navidrome demo. Never runs by default:
//! `cargo test -p swiftly-subsonic -- --ignored`.
#![cfg(feature = "reqwest")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use swiftly_net::ReqwestTransport;
use swiftly_subsonic::{AlbumList, Credentials, StreamOptions, SubsonicClient};

const DEMO: &str = "https://demo.navidrome.org";

fn block_on_tokio<F: std::future::Future>(f: F) -> F::Output {
    // reqwest needs a tokio runtime; futures-executor has none.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(f)
}

#[test]
#[ignore = "needs the internet: https://demo.navidrome.org (user demo, password demo)"]
fn demo_ping_artists_album_and_stream_url() {
    block_on_tokio(async {
        let transport = ReqwestTransport::new().expect("transport");
        let found = SubsonicClient::detect(&transport, DEMO)
            .await
            .expect("detect");
        println!("detected: {}", found.display_name());

        let creds = Credentials::new(DEMO, "demo", "demo").expect("credentials");
        let (client, info) = SubsonicClient::connect(transport, creds)
            .await
            .expect("sign in");
        println!(
            "signed in: {} (mode {:?}, openSubsonic {})",
            info.display_name(),
            client.mode(),
            info.open_subsonic
        );
        client.ping().await.expect("ping");

        let artists = client.artists().await.expect("artists");
        println!("artists: {}", artists.len());
        assert!(!artists.is_empty());

        let albums = client
            .album_list(&AlbumList::Newest, 5, 0)
            .await
            .expect("album list");
        println!("album list: {}", albums.len());
        assert!(!albums.is_empty());

        let album = client.album(&albums[0].id).await.expect("album");
        println!("album: {:?} with {} songs", album.name, album.songs.len());
        assert!(!album.songs.is_empty());

        let url = client
            .stream_url(&album.songs[0].id, &StreamOptions::raw())
            .expect("stream url");
        println!("stream url: {}", swiftly_subsonic::redact_url(&url));
        assert!(url.path().ends_with("/rest/stream.view"));
    });
}
