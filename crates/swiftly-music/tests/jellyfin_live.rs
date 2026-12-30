//! `JellyfinMusic` against the public Jellyfin demo. Never runs by default:
//! `cargo test -p swiftly-music --test jellyfin_live -- --ignored --nocapture`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use swiftly_jellyfin::without_secret;
use swiftly_music::jellyfin_source::{JellyfinMusic, client_config};
use swiftly_music::source::{AlbumSort, ListQuery, LoginStatus, MusicSource, TrackSort};
use swiftly_net::{ReqwestTransport, Url};

const DEMO: &str = "https://demo.jellyfin.org/stable";

fn block_on_tokio<F: std::future::Future>(f: F) -> F::Output {
    // reqwest needs a tokio runtime; futures-executor has none.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(f)
}

#[test]
#[ignore = "needs the internet: https://demo.jellyfin.org/stable (user demo, empty password)"]
fn demo_sign_in_home_lists_album_search_lyrics_and_stream_url() {
    block_on_tokio(async {
        let transport = ReqwestTransport::new().expect("transport");
        let source = JellyfinMusic::sign_in(
            transport,
            DEMO,
            "demo",
            "",
            client_config("live-test", "Live Test", "0"),
        )
        .await
        .expect("sign in");
        println!("signed in as {} ({:?})", source.user_name(), source.kind());
        assert_eq!(source.check_login().await, LoginStatus::Valid);

        let libraries = source.libraries().await.expect("libraries");
        println!(
            "music libraries: {:?}",
            libraries.iter().map(|l| &l.name).collect::<Vec<_>>()
        );

        // The home lists.
        let added = source.recently_added(8).await.expect("recently added");
        let played = source.recently_played(8).await.expect("recently played");
        let frequent = source.frequent_albums(8).await.expect("frequent");
        println!(
            "home: {} added, {} recently played, {} most played",
            added.len(),
            played.len(),
            frequent.len()
        );
        let artists = source
            .artists(ListQuery::new(swiftly_music::source::ArtistSort::Name))
            .await
            .expect("artists");
        println!("artists: {} of {:?}", artists.items.len(), artists.total);
        let first_page = source
            .albums(ListQuery::new(AlbumSort::Name))
            .await
            .expect("albums");
        println!(
            "albums: {} of {:?}",
            first_page.items.len(),
            first_page.total
        );

        let Some(album) = first_page.items.first().or(added.first()) else {
            println!("the demo has no music: nothing more to check");
            return;
        };

        // One album with its tracks.
        let detail = source.album(&album.id).await.expect("album");
        println!(
            "album {:?} by {:?}: {} tracks, cover {:?}",
            detail.album.title,
            detail.album.artist,
            detail.tracks.len(),
            detail
                .album
                .image
                .as_ref()
                .and_then(|i| source.image_url(i, 300))
                .map(|a| without_secret(&Url::parse(&a).unwrap()))
        );
        assert!(!detail.tracks.is_empty(), "an album without tracks");
        let track = &detail.tracks[0];
        println!("track {:?}: {:?}", track.title, track.format);

        // Search by the title of the album.
        let term: String = detail.album.title.chars().take(6).collect();
        let found = source.search(&term).await.expect("search");
        println!(
            "search {term:?}: {} tracks, {} albums, {} artists, {} playlists",
            found.tracks.len(),
            found.albums.len(),
            found.artists.len(),
            found.playlists.len()
        );

        // The lyrics call answers, with a text or with none.
        let lyrics = source.lyrics(track).await.expect("lyrics call");
        println!(
            "lyrics: {}",
            lyrics.as_ref().map_or_else(
                || "none".to_owned(),
                |l| format!("{} lines", l.lines().len())
            )
        );

        // Negotiate, then the stream address.
        source.prepare(std::slice::from_ref(track), None).await;
        let route = source
            .play_route(track, "live-test-session", None)
            .expect("play route");
        println!(
            "stream: {:?} {} mime {:?}",
            route.kind,
            without_secret(&Url::parse(&route.address).unwrap()),
            route.mime
        );
        assert!(route.address.contains("ApiKey="));

        let mixed = source
            .tracks(ListQuery::new(TrackSort::Random))
            .await
            .expect("random tracks");
        println!("random tracks: {}", mixed.items.len());
        source.sign_out().await;
    });
}
