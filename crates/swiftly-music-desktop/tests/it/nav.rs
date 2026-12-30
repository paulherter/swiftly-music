//! Places, pages and the way back.

use swiftly_music_desktop::nav::{Place, Route, Trail};

#[test]
fn a_page_opens_over_the_place_and_goes_back() {
    let mut t = Trail::default();
    assert_eq!(t.marked(), Some(Place::Start));
    assert!(t.push(Route::Album("al1".to_owned())));
    assert_eq!(t.marked(), None);
    assert!(t.can_go_back());
    assert!(t.back());
    assert_eq!(t.marked(), Some(Place::Start));
    assert!(!t.back());
}

#[test]
fn the_page_in_front_does_not_open_twice() {
    let mut t = Trail::default();
    assert!(t.push(Route::Album("al1".to_owned())));
    assert!(!t.push(Route::Album("al1".to_owned())));
    assert!(t.push(Route::Album("al2".to_owned())));
    assert!(t.back());
    assert_eq!(t.front(), Some(&Route::Album("al1".to_owned())));
}

#[test]
fn choosing_the_place_closes_every_page() {
    let mut t = Trail::default();
    assert!(!t.choose(Place::Start));
    t.push(Route::Album("al1".to_owned()));
    t.push(Route::Album("al2".to_owned()));
    assert!(t.choose(Place::Start));
    assert!(!t.can_go_back());
}

#[test]
fn the_search_goes_back_to_where_it_was_opened() {
    let mut t = Trail::default();
    t.push(Route::Album("al1".to_owned()));
    assert!(t.open_search());
    assert!(!t.open_search());
    assert_eq!(t.front(), None);
    assert_eq!(t.marked(), None);
    assert!(t.push(Route::Artist("ar1".to_owned())));
    assert!(t.back());
    assert!(t.searching());
    assert!(t.back());
    assert!(!t.searching());
    assert_eq!(t.front(), Some(&Route::Album("al1".to_owned())));
}

#[test]
fn a_playlist_of_the_sidebar_takes_the_place_of_the_open_pages() {
    let mut t = Trail::default();
    t.push(Route::Album("al1".to_owned()));
    t.open_search();
    assert!(t.show(Route::Playlist("p1".to_owned())));
    assert!(!t.show(Route::Playlist("p1".to_owned())));
    assert!(!t.searching());
    assert!(t.back());
    assert_eq!(t.marked(), Some(Place::Start));
}

#[test]
fn the_library_is_a_place_and_what_is_on_this_computer_a_page() {
    let mut t = Trail::default();
    assert!(t.choose(Place::Library));
    assert_eq!(t.marked(), Some(Place::Library));
    assert!(!t.choose(Place::Library));
    assert!(t.show(Route::Downloaded));
    assert_eq!(t.marked(), None);
    assert_eq!(t.front(), Some(&Route::Downloaded));
}

#[test]
fn what_the_library_lacks_has_a_page() {
    let mut t = Trail::default();
    assert!(t.push(Route::Outside("artist:1".to_owned())));
    assert!(t.push(Route::Outside("album:1".to_owned())));
    assert!(t.back());
    assert_eq!(t.front(), Some(&Route::Outside("artist:1".to_owned())));
}

#[test]
fn a_page_this_app_does_not_have_does_not_open() {
    let mut t = Trail::default();
    assert!(!t.push(Route::Audiobook("b1".to_owned())));
    // A song the library lacks has no page, an album and an artist have.
    assert!(!t.push(Route::Outside("track:1".to_owned())));
    assert!(!t.can_go_back());
}
