//! Counts the albums of a real server over all pages, in every order. Never runs by default; the server is a throwaway one with
//! `LIVE_ALBUMS` albums "Count 001", "Count 002" … of two songs. `LIVE_SIGNIN` is `address|user|password`, only ever from the environment:
//! `cargo test -p swiftly-music --test library_count_live -- --ignored --nocapture`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashSet;
use std::sync::Arc;

use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_music::SubsonicMusic;
use swiftly_music::jellyfin_source::{JellyfinMusic, client_config};
use swiftly_music::library::{Capsule, Library};
use swiftly_music::library_order::{LibraryEntry, LibrarySort};
use swiftly_music::list_state::Paging;
use swiftly_music::source::MusicSource;
use swiftly_net::ReqwestTransport;
use swiftly_rules::natural_order::StandardCollator;
use swiftly_subsonic::{Credentials, SubsonicClient};

async fn sign_in() -> Box<dyn MusicSource> {
    let login = std::env::var("LIVE_SIGNIN").expect("LIVE_SIGNIN");
    let mut parts = login.trim().splitn(3, '|');
    let (address, user, password) = (
        parts.next().expect("address"),
        parts.next().expect("user"),
        parts.next().expect("password"),
    );
    let transport = ReqwestTransport::new().expect("transport");
    if std::env::var("LIVE_KIND").is_ok_and(|kind| kind == "navidrome") {
        let credentials = Credentials::new(address, user, password).expect("credentials");
        let (client, _) = SubsonicClient::connect(transport, credentials)
            .await
            .expect("sign in");
        return Box::new(SubsonicMusic::new(client));
    }
    let config = client_config("live-count", "Live Count", "0");
    let source = JellyfinMusic::sign_in(transport, address, user, password, config);
    Box::new(source.await.expect("sign in"))
}

fn titles(library: &Library) -> Vec<String> {
    let shelf = library.shelf(Some(Capsule::Albums));
    shelf
        .items()
        .iter()
        .map(|e: &LibraryEntry| e.name().to_owned())
        .collect()
}

async fn count(
    source: &dyn MusicSource,
    sort: LibrarySort,
    wanted: &HashSet<String>,
) -> Vec<String> {
    let cache = EntityCache::in_memory(CacheConfig::default()).expect("cache");
    let mut library = Library::new(Arc::new(StandardCollator::new("de").expect("collator")));
    library.set_sort(sort);
    library.refresh(source, &cache, true).await;
    let (mut stood, mut pages, mut found) = (titles(&library), 1, Vec::new());
    while library.has_more(Some(Capsule::Albums)) && pages < 200 {
        library
            .load_more(Some(Capsule::Albums), source, &cache)
            .await;
        let now = titles(&library);
        if !now.starts_with(&stood) {
            found.push(format!("{sort:?}: page {pages} moved what stood"));
        }
        (stood, pages) = (now, pages + 1);
    }
    if library.paging(Some(Capsule::Albums)) != Paging::Complete {
        found.push(format!("{sort:?}: the list did not come to its end"));
    }
    let counted: Vec<&String> = stood.iter().filter(|t| t.starts_with("Count ")).collect();
    let once: HashSet<String> = counted.iter().map(|t| (*t).clone()).collect();
    let mut missing: Vec<&String> = wanted.difference(&once).collect();
    missing.sort();
    let twice = counted.len() - once.len();
    println!(
        "{sort:?}: {} albums, {pages} pages, {twice} twice, {} missing",
        counted.len(),
        missing.len()
    );
    if twice > 0 || !missing.is_empty() {
        found.push(format!("{sort:?}: {twice} twice, missing {missing:?}"));
    }
    found
}

#[test]
#[ignore = "needs a throwaway server: LIVE_SIGNIN, LIVE_ALBUMS, LIVE_KIND"]
fn every_album_comes_once_over_all_pages() {
    let albums: usize = std::env::var("LIVE_ALBUMS")
        .expect("LIVE_ALBUMS")
        .parse()
        .expect("a number");
    assert!(albums > 200, "fewer albums do not fill three pages");
    let wanted: HashSet<String> = (1..=albums).map(|i| format!("Count {i:03}")).collect();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let found = runtime.block_on(async {
        let source = sign_in().await;
        let mut found = Vec::new();
        for sort in [
            LibrarySort::Recent,
            LibrarySort::RecentlyPlayed,
            LibrarySort::RecentlyAdded,
            LibrarySort::Name,
            LibrarySort::Artist,
            LibrarySort::Year,
        ] {
            found.extend(count(source.as_ref(), sort, &wanted).await);
        }
        found
    });
    assert!(found.is_empty(), "{found:#?}");
}
