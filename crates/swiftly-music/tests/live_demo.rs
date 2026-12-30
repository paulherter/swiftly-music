//! Smoke test of `SubsonicMusic` against the public Navidrome demo. Never runs by default:
//! `cargo test -p swiftly-music -- --ignored`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use swiftly_music::source::{AlbumSort, ArtistSort, ListQuery, LoginStatus, MusicSource};
use swiftly_music::{Artist, SubsonicMusic};
use swiftly_net::ReqwestTransport;
use swiftly_subsonic::{Credentials, SubsonicClient, redact_url};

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
fn demo_home_lists_album_search_lyrics_and_stream_url() {
    block_on_tokio(async {
        let transport = ReqwestTransport::new().expect("transport");
        let credentials = Credentials::new(DEMO, "demo", "demo").expect("credentials");
        let (client, info) = SubsonicClient::connect(transport, credentials)
            .await
            .expect("sign in");
        println!("signed in: {}", info.display_name());
        let source = SubsonicMusic::new(client);
        assert_eq!(source.check_login().await, LoginStatus::Valid);

        // The home lists.
        let added = source.recently_added(6).await.expect("recently added");
        let played = source.recently_played(6).await.expect("recently played");
        let frequent = source.frequent_albums(6).await.expect("frequent");
        println!(
            "home: {} added, {} played, {} frequent",
            added.len(),
            played.len(),
            frequent.len()
        );
        assert!(!added.is_empty());
        let playlists = source.playlists().await.expect("playlists");
        println!("playlists: {}", playlists.len());
        let artists = source
            .artists(ListQuery::new(ArtistSort::Name))
            .await
            .expect("artists");
        println!("artists: {:?} in all", artists.total);
        assert!(!artists.items.is_empty());
        let albums = source
            .albums(ListQuery {
                count: 5,
                ..ListQuery::new(AlbumSort::Name)
            })
            .await
            .expect("albums");
        assert_eq!(albums.items.len(), 5);

        // One album with its tracks.
        let detail = source.album(&added[0].id).await.expect("album");
        println!(
            "album: {:?} with {} tracks",
            detail.album.title,
            detail.tracks.len()
        );
        assert!(!detail.tracks.is_empty());
        let first = &detail.tracks[0];

        // Search by the artist's name.
        let name = first
            .artist
            .clone()
            .or(detail.album.artist.clone())
            .expect("an artist name");
        let found = source.search(&name).await.expect("search");
        println!(
            "search {name:?}: {} tracks, {} albums, {} artists",
            found.tracks.len(),
            found.albums.len(),
            found.artists.len()
        );
        assert!(!found.is_empty());

        // Top tracks by the own counts, through the artist page.
        if let Some(id) = &first.artist_id {
            let top = source
                .top_tracks(&Artist::new(id.clone(), name.clone()), 5)
                .await
                .expect("top tracks");
            println!("top tracks: {}", top.len());
        }

        // The lyrics call: a track without lyrics is `None`, not an error.
        let lyrics = source.lyrics(first).await.expect("lyrics call");
        println!("lyrics: {:?}", lyrics.as_ref().map(|l| l.lines().len()));

        // The stream address (sign-in masked in the print).
        let route = source.play_route(first, "s", None).expect("route");
        let masked = swiftly_net::Url::parse(&route.address).expect("url");
        println!("stream: {} ({:?})", redact_url(&masked), route.kind);
        assert!(route.address.contains("/rest/stream.view?"));
        let download = source.download_route(first, None).expect("download route");
        assert!(download.address.contains("/rest/download.view?"));
    });
}
