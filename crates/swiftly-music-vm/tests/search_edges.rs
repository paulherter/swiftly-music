//! Search edges the browse tests leave open: stale answers after a newer keystroke, very long and
//! special-character terms, retyping a failed term, and the heart on a hit (twice fast, refused).

#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use common::{RecordingSink, Rig, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::library::SearchKind;
use swiftly_music::model::{Artist, Genre, SourceKind, Track};
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{
    EntityKind, OutsideItem, OutsideKind, OutsideSearch, SearchIntent, SearchScreen, SearchVm,
    Sleeper,
};
use swiftly_net::{ErrorKind, MockTransport};

/// A future that stays pending until its gate opens.
struct Gated(Arc<AtomicBool>);

impl Future for Gated {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.0.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// A debounce that ends only when the test opens the gate.
struct GatedSleep(Arc<AtomicBool>);

impl Sleeper for GatedSleep {
    fn sleep(&self, _seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(Gated(self.0.clone()))
    }
}

/// A catalogue outside the library that answers only when the gate opens; its hit names the term.
struct GatedOutside(Arc<AtomicBool>);

impl OutsideSearch for GatedOutside {
    fn search(&self, term: &str) -> Pin<Box<dyn Future<Output = Vec<OutsideItem>> + Send>> {
        let gate = Gated(self.0.clone());
        let term = term.to_owned();
        Box::pin(async move {
            gate.await;
            vec![OutsideItem {
                key: format!("album:{term}"),
                kind: OutsideKind::Album,
                title: format!("outside {term}"),
                line: None,
                year: None,
                image_url: None,
                in_library: false,
            }]
        })
    }
}

fn source() -> MockSource {
    let song = |id: &str, title: &str| Track {
        artist: Some("Die Ärzte".into()),
        ..Track::new(id, title)
    };
    MockSource::new(
        SourceKind::Jellyfin,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_artists(vec![
        Artist::new("k1", "Ärzte, Die"),
        Artist::new("k2", "Sabrina"),
    ])
    .with_tracks(vec![
        song("t1", "Espresso"),
        song("t2", "AC/DC – \"Highway\" & 100% ?#"),
        song("t3", "Schrei nach Liebe 💔"),
        song("t4", "Sabrina Song"),
    ])
}

fn search_vm(rig: &Rig, sleeper: Arc<dyn Sleeper>) -> SearchVm<MockTransport> {
    let vm = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
        sleeper,
    );
    vm.send(SearchIntent::Load);
    rig.spawner.run_all();
    vm
}

struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
}

fn typed(rig: &Rig, vm: &SearchVm<MockTransport>, text: &str) {
    vm.send(SearchIntent::SetText { text: text.into() });
    rig.spawner.run_all();
}

fn searches(source: &MockSource) -> Vec<String> {
    source
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("search "))
        .collect()
}

fn song_ids(vm: &SearchVm<MockTransport>) -> Vec<String> {
    match &vm.view().screen {
        SearchScreen::Results { results, .. } => {
            results.songs.iter().map(|r| r.id.clone()).collect()
        }
        other => panic!("expected Results, got {other:?}"),
    }
}

fn song_heart(vm: &SearchVm<MockTransport>, id: &str) -> bool {
    match &vm.view().screen {
        SearchScreen::Results { results, .. } => {
            results
                .songs
                .iter()
                .find(|r| r.id == id)
                .expect("song row")
                .favourite
        }
        other => panic!("expected Results, got {other:?}"),
    }
}

#[test]
fn clearing_the_field_during_the_debounce_voids_the_waiting_search() {
    let (rig, source) = rig_with(source());
    let gate = Arc::new(AtomicBool::new(false));
    let vm = search_vm(&rig, Arc::new(GatedSleep(gate.clone())));
    vm.send(SearchIntent::SetText {
        text: "espresso".into(),
    });
    rig.spawner.poll_all();
    assert!(matches!(vm.view().screen, SearchScreen::Searching { .. }));
    vm.send(SearchIntent::SetText {
        text: String::new(),
    });
    assert!(matches!(vm.view().screen, SearchScreen::Idle { .. }));
    gate.store(true, Ordering::SeqCst);
    rig.spawner.poll_all();
    assert!(searches(&source).is_empty(), "{:?}", source.calls());
    assert!(
        matches!(vm.view().screen, SearchScreen::Idle { .. }),
        "a late wake-up must not bring old hits back"
    );
}

#[test]
fn typing_during_the_debounce_searches_only_the_newest_term_once() {
    let (rig, source) = rig_with(source());
    let gate = Arc::new(AtomicBool::new(false));
    let vm = search_vm(&rig, Arc::new(GatedSleep(gate.clone())));
    for text in ["e", "es", "esp", "es", "espresso"] {
        vm.send(SearchIntent::SetText { text: text.into() });
        rig.spawner.poll_all();
    }
    gate.store(true, Ordering::SeqCst);
    rig.spawner.poll_all();
    assert_eq!(searches(&source), ["search espresso"]);
    assert_eq!(song_ids(&vm), ["t1"]);
}

#[test]
fn late_outside_hits_of_an_old_term_never_show_under_the_new_one() {
    let (rig, _source) = rig_with(source());
    let gate = Arc::new(AtomicBool::new(false));
    let vm = search_vm(&rig, Arc::new(NoSleep));
    vm.set_outside_search(Arc::new(GatedOutside(gate.clone())));
    vm.send(SearchIntent::SetText {
        text: "espresso".into(),
    });
    rig.spawner.poll_all();
    assert_eq!(song_ids(&vm), ["t1"], "library hits come first");
    vm.send(SearchIntent::SetText {
        text: "sabrina".into(),
    });
    rig.spawner.poll_all();
    gate.store(true, Ordering::SeqCst);
    rig.spawner.poll_all();
    let SearchScreen::Results { term, results } = &vm.view().screen else {
        panic!("expected Results, got {:?}", vm.view().screen);
    };
    assert_eq!(term, "sabrina");
    assert_eq!(
        results
            .outside
            .iter()
            .map(|o| o.title.as_str())
            .collect::<Vec<_>>(),
        ["outside sabrina"]
    );
}

/// One hit of every kind outside the library.
struct EveryKind;

impl OutsideSearch for EveryKind {
    fn search(&self, _term: &str) -> Pin<Box<dyn Future<Output = Vec<OutsideItem>> + Send>> {
        let item = |kind: OutsideKind, title: &str| OutsideItem {
            key: title.to_owned(),
            kind,
            title: title.to_owned(),
            line: None,
            year: None,
            image_url: None,
            in_library: false,
        };
        let items = vec![
            item(OutsideKind::Artist, "artist"),
            item(OutsideKind::Album, "album"),
            item(OutsideKind::Single, "single"),
            item(OutsideKind::Song, "song"),
        ];
        Box::pin(async move { items })
    }
}

#[test]
fn a_capsule_keeps_only_its_own_kind_of_outside_hits() {
    let (rig, _source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    vm.set_outside_search(Arc::new(EveryKind));
    typed(&rig, &vm, "sabrina");
    let shown = || match &vm.view().screen {
        SearchScreen::Results { results, .. } => results
            .outside
            .iter()
            .map(|o| o.title.clone())
            .collect::<Vec<_>>(),
        other => panic!("expected Results, got {other:?}"),
    };
    assert_eq!(shown(), ["artist", "album", "single", "song"]);
    for (kind, expected) in [
        (SearchKind::Artists, vec!["artist"]),
        (SearchKind::Albums, vec!["album", "single"]),
        (SearchKind::Songs, vec!["song"]),
    ] {
        vm.send(SearchIntent::ToggleKind { kind });
        assert_eq!(shown(), expected, "{kind:?}");
        vm.send(SearchIntent::ToggleKind { kind });
    }
}

#[test]
fn a_very_long_term_goes_out_whole_once_and_says_nothing_found() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    let long = "x".repeat(5000);
    typed(&rig, &vm, &format!("  {long}  "));
    assert_eq!(searches(&source), [format!("search {long}")]);
    let SearchScreen::NoResults { term, title } = &vm.view().screen else {
        panic!("expected NoResults, got {:?}", vm.view().screen);
    };
    assert_eq!(term.len(), 5000);
    assert_eq!(title, "Nichts gefunden");
}

#[test]
fn special_characters_and_emoji_are_searched_verbatim() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    typed(&rig, &vm, "\"highway\" & 100% ?#");
    assert_eq!(song_ids(&vm), ["t2"]);
    typed(&rig, &vm, "💔");
    assert_eq!(song_ids(&vm), ["t3"]);
    assert_eq!(
        searches(&source),
        ["search \"highway\" & 100% ?#", "search 💔"]
    );
}

#[test]
fn the_top_result_matches_an_umlaut_artist_in_any_case() {
    let (rig, _source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    typed(&rig, &vm, "ÄRZTE");
    let SearchScreen::Results { results, .. } = &vm.view().screen else {
        panic!("expected Results, got {:?}", vm.view().screen);
    };
    let top = results.top.as_ref().expect("top");
    assert_eq!(
        (top.row.kind, top.row.id.as_str()),
        (EntityKind::Artist, "k1")
    );
}

#[test]
fn recent_searches_drop_a_case_twin_with_umlauts_too() {
    let (rig, _source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    for term in ["Ärzte", "sabrina", "ärzte"] {
        typed(&rig, &vm, term);
        vm.send(SearchIntent::Submit);
    }
    typed(&rig, &vm, "");
    let SearchScreen::Idle { recents, .. } = &vm.view().screen else {
        panic!("expected Idle, got {:?}", vm.view().screen);
    };
    assert_eq!(recents, &["ärzte", "sabrina"]);
}

#[test]
fn retyping_a_failed_term_searches_again_instead_of_waiting_forever() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    source.fail_call("search", Some(MusicError::Http { status: 500 }));
    typed(&rig, &vm, "espresso");
    assert!(matches!(vm.view().screen, SearchScreen::Failed { .. }));
    source.fail_call("search", None);
    // The user adds a space: the term is the same, the failed search must run again.
    typed(&rig, &vm, "espresso ");
    assert_eq!(song_ids(&vm), ["t1"], "{:?}", vm.view().screen);
    assert_eq!(searches(&source).len(), 2);
}

#[test]
fn tapping_the_recent_term_that_just_went_offline_searches_again() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    source.fail_call(
        "search",
        Some(MusicError::Net(ErrorKind::Network { code: -1009 })),
    );
    typed(&rig, &vm, "espresso");
    assert!(matches!(vm.view().screen, SearchScreen::Offline { .. }));
    source.fail_call("search", None);
    vm.send(SearchIntent::TapRecent {
        term: "espresso".into(),
    });
    rig.spawner.run_all();
    assert_eq!(song_ids(&vm), ["t1"], "{:?}", vm.view().screen);
}

#[test]
fn a_heart_tapped_twice_fast_on_a_hit_sends_one_request() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    typed(&rig, &vm, "espresso");
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    assert!(song_heart(&vm, "t1"), "flips at once");
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    assert!(
        song_heart(&vm, "t1"),
        "the second tap waits for the first answer"
    );
    rig.spawner.run_all();
    assert!(song_heart(&vm, "t1"));
    let hearts: Vec<_> = source
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("set_favourite"))
        .collect();
    assert_eq!(hearts, ["set_favourite track:t1 true"]);
    // After the answer the next tap flips it back.
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    rig.spawner.run_all();
    assert!(!song_heart(&vm, "t1"));
}

#[test]
fn a_refused_heart_flips_back_on_the_hit_and_one_without_network_stays() {
    let (rig, source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    typed(&rig, &vm, "espresso");
    source.fail_call("set_favourite", Some(MusicError::Http { status: 500 }));
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    assert!(song_heart(&vm, "t1"));
    rig.spawner.run_all();
    assert!(!song_heart(&vm, "t1"), "rolled back");
    // The rollback freed the heart: a later tap goes out again.
    source.fail_call("set_favourite", None);
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    rig.spawner.run_all();
    assert!(song_heart(&vm, "t1"));
    // No network is no refusal: the heart stays as chosen and is sent later.
    source.fail_call(
        "set_favourite",
        Some(MusicError::Net(ErrorKind::Network { code: -1009 })),
    );
    vm.send(SearchIntent::ToggleFavourite { id: "t1".into() });
    rig.spawner.run_all();
    assert!(!song_heart(&vm, "t1"), "taken away, and it stays so");
}

fn punk() -> Genre {
    Genre {
        name: "Punk".into(),
        ..Genre::default()
    }
}

fn genre_names(vm: &SearchVm<MockTransport>) -> Vec<String> {
    match &vm.view().screen {
        SearchScreen::Idle { genres, .. } => genres.iter().map(|g| g.name.clone()).collect(),
        other => panic!("expected Idle, got {other:?}"),
    }
}

fn genre_calls(source: &MockSource) -> usize {
    source.calls().iter().filter(|c| *c == "genres").count()
}

#[test]
fn genres_that_could_not_be_read_without_a_network_come_with_it() {
    let (rig, source) = rig_with(source().with_genres(vec![punk()]));
    let gone = MusicError::Net(ErrorKind::Network { code: -1009 });
    source.fail_call("genres", Some(gone));
    let vm = search_vm(&rig, Arc::new(NoSleep));
    vm.send(SearchIntent::SetOnline { online: false });
    assert!(genre_names(&vm).is_empty());
    source.fail_call("genres", None);
    vm.send(SearchIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(genre_names(&vm), ["Punk"]);
    // Genres that are there are not asked for again.
    let before = genre_calls(&source);
    vm.send(SearchIntent::SetOnline { online: false });
    vm.send(SearchIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(genre_calls(&source), before);
}

#[test]
fn genres_on_their_way_that_fail_across_a_return_are_asked_for_once_more() {
    let (rig, source) = rig_with(source().with_genres(vec![punk()]));
    let gone = MusicError::Net(ErrorKind::Network { code: -1009 });
    source.fail_call("genres", Some(gone));
    let vm = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
        Arc::new(NoSleep),
    );
    vm.send(SearchIntent::Load);
    vm.send(SearchIntent::SetOnline { online: false });
    vm.send(SearchIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert_eq!(genre_calls(&source), 2, "once more, not for ever");
}

#[test]
fn a_search_opened_while_the_server_was_gone_says_so_and_recovers_quietly() {
    let (rig, source) = rig_with(source().with_genres(vec![punk()]));
    let gone = MusicError::Net(ErrorKind::Network { code: -1004 });
    source.fail_call("genres", Some(gone));
    let vm = search_vm(&rig, Arc::new(NoSleep));
    let loading = |vm: &SearchVm<MockTransport>| match &vm.view().screen {
        SearchScreen::Idle { genres_loading, .. } => *genres_loading,
        other => panic!("expected Idle, got {other:?}"),
    };
    assert!(
        vm.view().outage.is_some(),
        "the page can say why it is empty"
    );
    // The page asks again: no placeholders in between, and one request at a time.
    let before = genre_calls(&source);
    vm.send(SearchIntent::Load);
    vm.send(SearchIntent::Load);
    assert!(!loading(&vm));
    assert!(vm.view().outage.is_some(), "the words stay until an answer");
    rig.spawner.run_all();
    assert_eq!(genre_calls(&source), before + 1);
    source.fail_call("genres", None);
    vm.send(SearchIntent::Load);
    rig.spawner.run_all();
    assert_eq!(genre_names(&vm), ["Punk"]);
    assert_eq!(vm.view().outage, None);
}

#[test]
fn a_library_without_genres_is_no_outage() {
    let (rig, _source) = rig_with(source());
    let vm = search_vm(&rig, Arc::new(NoSleep));
    assert!(genre_names(&vm).is_empty());
    assert_eq!(vm.view().outage, None);
}
