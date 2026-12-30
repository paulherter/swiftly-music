#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]
//! The picker of the server's music libraries: when it shows, what a choice loads again, and that
//! it is remembered for the account.

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use common::{RecordingSink, Rig, music, now, rig_with, sign_in_mock};
use swiftly_l10n::Locale;
use swiftly_music::ids::AccountKey;
use swiftly_music::{MockSource, MusicError, MusicLibrary, MusicSource};
use swiftly_music_vm::{
    LibraryIntent, LibraryScreen, LibraryVm, SearchIntent, SearchVm, Sleeper, StartIntent,
    StartStatus, StartVm,
};
use swiftly_net::MockTransport;

struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
}

fn with_libraries(libraries: &[(&str, &str)]) -> MockSource {
    music().with_libraries(
        libraries
            .iter()
            .map(|(id, name)| MusicLibrary {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
            })
            .collect(),
    )
}

fn two() -> MockSource {
    // The key with the slash, like that of a source built from the stored account.
    with_libraries(&[("m1", "Musik"), ("m2", "Klassik")])
        .with_account(AccountKey::new("https://music.example.org/", "anna"))
}

fn library(rig: &Rig) -> LibraryVm<MockTransport> {
    let vm = LibraryVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    );
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    vm
}

fn choices(vm: &LibraryVm<MockTransport>) -> Vec<(String, bool)> {
    vm.view()
        .libraries
        .iter()
        .map(|l| (l.name.clone(), l.selected))
        .collect()
}

fn pick(id: Option<&str>) -> LibraryIntent {
    LibraryIntent::SelectLibrary {
        id: id.map(str::to_owned),
    }
}

#[test]
fn only_a_server_with_several_libraries_offers_the_picker() {
    let (rig, _source) = rig_with(with_libraries(&[("m1", "Musik")]));
    assert!(choices(&library(&rig)).is_empty());

    let (rig, _source) = rig_with(two());
    let vm = library(&rig);
    let named = |name: &str, selected: bool| (name.to_owned(), selected);
    assert_eq!(
        choices(&vm),
        [
            named("Alle", true),
            named("Musik", false),
            named("Klassik", false)
        ]
    );
    vm.send(pick(Some("m2")));
    rig.spawner.run_all();
    assert_eq!(
        choices(&vm),
        [
            named("Alle", false),
            named("Musik", false),
            named("Klassik", true)
        ]
    );
    // Without network the lists show the device: there is nothing to pick.
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    assert!(choices(&vm).is_empty());
}

#[test]
fn a_choice_loads_start_library_and_search_again_and_shows_nothing_of_the_old_one() {
    let (rig, source) = rig_with(two());
    let start = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    start.send(StartIntent::Load);
    let search = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
        Arc::new(NoSleep),
    );
    search.send(SearchIntent::Load);
    search.send(SearchIntent::SetText {
        text: "song".into(),
    });
    let vm = library(&rig);
    assert!(matches!(vm.view().screen, LibraryScreen::Loaded { .. }));
    let count = |name: &str| {
        source
            .calls()
            .iter()
            .filter(|c| c.split(' ').next() == Some(name))
            .count()
    };
    let names = ["albums", "artists", "genres", "search"];
    let before = names.map(count);

    vm.send(pick(Some("m2")));
    assert_eq!(source.selected_library().as_deref(), Some("m2"));
    assert!(
        matches!(vm.view().screen, LibraryScreen::Loading),
        "the other library's rows are gone at once"
    );
    assert_eq!(*start.status(), StartStatus::Loading);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, LibraryScreen::Loaded { .. }));
    assert_ne!(*start.status(), StartStatus::Loading);
    let after = names.map(count);
    // Albums: start and library. Genres: start and search.
    assert!(after[0] >= before[0] + 2, "{before:?} {after:?}");
    assert!(after[1] > before[1], "{before:?} {after:?}");
    assert!(after[2] >= before[2] + 2, "{before:?} {after:?}");
    assert_eq!(after[3], before[3] + 1, "{before:?} {after:?}");

    // The choice in use asks nobody.
    let calls = source.calls().len();
    vm.send(pick(Some("m2")));
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), calls);
}

#[test]
fn the_choice_is_remembered_and_set_before_anything_is_loaded() {
    let (rig, _source) = rig_with(two());
    library(&rig).send(pick(Some("m2")));

    // A restart builds the source of the stored account: the choice is on it, no request went out.
    let again = rig.restarted();
    let stored = again.core.active_source().expect("signed in");
    assert_eq!(stored.selected_library().as_deref(), Some("m2"));
    assert!(again.urls().is_empty());

    // Signing in again gives a new source: the same choice.
    let fresh = sign_in_mock(&again, two());
    assert_eq!(fresh.selected_library().as_deref(), Some("m2"));

    library(&again).send(pick(None));
    let third = again.restarted();
    let stored = third.core.active_source().expect("signed in");
    assert_eq!(stored.selected_library(), None);
}

#[test]
fn a_library_the_server_lost_goes_back_to_all_but_a_failed_answer_changes_nothing() {
    let (rig, source) = rig_with(two());
    rig.core.select_library(Some("gone".into()));
    source.fail_call("libraries", Some(MusicError::Http { status: 500 }));
    let vm = library(&rig);
    assert_eq!(source.selected_library().as_deref(), Some("gone"));
    source.fail_call("libraries", None);
    vm.send(LibraryIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(source.selected_library(), None);
    assert_eq!(choices(&vm)[0], ("Alle".to_owned(), true));
}

#[test]
fn the_start_page_notices_a_lost_library_by_itself() {
    let (rig, source) = rig_with(two());
    rig.core.select_library(Some("gone".into()));
    let start = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    start.send(StartIntent::Load);
    rig.spawner.run_all();
    assert_eq!(source.selected_library(), None);
}
