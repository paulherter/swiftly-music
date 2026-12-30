//! Which page of the sign-in stands.

use swiftly_music_desktop::sign_in_way::{Back, ExpiredCard, Page, Way};
use swiftly_music_vm::{MusicService, PersonRow, SignInStep, SignInView};

fn view(step: SignInStep) -> SignInView {
    SignInView {
        step,
        title: String::new(),
        subtitle: String::new(),
        address: String::new(),
        address_label: String::new(),
        address_placeholder: String::new(),
        name_label: String::new(),
        password_label: String::new(),
        primary_label: String::new(),
        change_address_label: None,
        busy: matches!(step, SignInStep::Detecting | SignInStep::SigningIn),
        error: None,
        server_kind: None,
        services: Vec::new(),
        service: None,
        server_name: None,
        user_name: None,
        people_title: None,
        people: Vec::new(),
        chosen_name: None,
        quick_connect_label: None,
        quick_connect: None,
    }
}

fn with_people(chosen: Option<&str>) -> SignInView {
    let mut v = view(SignInStep::Credentials);
    v.people = ["Mara", "Gast"]
        .map(|name| PersonRow {
            id: name.to_lowercase(),
            name: name.to_owned(),
            image_url: None,
            chosen: chosen == Some(name),
        })
        .to_vec();
    v.chosen_name = chosen.map(str::to_owned);
    v
}

#[test]
fn a_tile_leads_to_the_address_and_back() {
    let mut way = Way::default();
    let start = view(SignInStep::Address);
    way.follow(&start, "");
    assert_eq!(way.page(&start, ""), Page::Services);
    assert_eq!(way.back(&start, ""), Back::Leave);
    way.pick(Some(MusicService::Navidrome));
    assert_eq!(way.page(&start, ""), Page::Address);
    assert_eq!(way.service(&start), Some(MusicService::Navidrome));
    assert_eq!(way.back(&start, ""), Back::Here);
    assert_eq!(way.page(&start, ""), Page::Services);
    assert_eq!(way.service(&start), None);
}

#[test]
fn who_signs_in_once_more_is_asked_for_the_password_alone() {
    let mut way = Way::once_more();
    for step in [SignInStep::Address, SignInStep::Detecting] {
        way.follow(&view(step), "Mara");
        assert_eq!(way.page(&view(step), "Mara"), Page::Password);
    }
    // A server that lists people changes nothing, and what is typed already stays.
    let people = with_people(None);
    let fields = way.follow(&people, "Mara");
    assert_eq!((fields.name, fields.no_password), (None, false));
    assert_eq!(way.page(&people, "Mara"), Page::Password);
    assert_eq!(way.back(&people, "Mara"), Back::Leave);
}

#[test]
fn a_server_that_moved_is_left_at_once_by_who_signs_in_once_more() {
    let moved = view(SignInStep::Moved);
    let mut again = Way::once_more();
    again.follow(&moved, "Mara");
    assert_eq!(again.page(&moved, "Mara"), Page::Moved);
    assert_eq!(again.back(&moved, "Mara"), Back::Leave);
    // Anybody else goes back to the address.
    let mut other = Way::to_known_server();
    other.follow(&moved, "");
    assert_eq!(other.back(&moved, ""), Back::ChangeAddress);
}

#[test]
fn a_server_that_is_off_keeps_the_password_page_and_is_tried_again() {
    let mut way = Way::once_more();
    let asks = view(SignInStep::Detecting);
    let mut failed = view(SignInStep::Address);
    failed.error = Some("nichts".to_owned());
    let step = |way: &mut Way, view: &SignInView| {
        let fields = way.follow(view, "Mara");
        assert_eq!(way.page(view, "Mara"), Page::Password);
        assert!(!fields.no_password, "what is typed stays");
        (fields.send, way.is_busy(view))
    };
    // Asked in the background: the button is free, and nothing goes out that nobody sent.
    assert_eq!(step(&mut way, &asks), (false, false));
    assert_eq!(step(&mut way, &failed), (false, false));
    assert_eq!(way.back(&failed, "Mara"), Back::Leave);
    // "Anmelden" asks the server again; off once more, the button is free again.
    way.press(SignInStep::Address);
    assert_eq!(step(&mut way, &asks), (false, true));
    assert_eq!(step(&mut way, &failed), (false, false));
    // Pressed while it is asked: the password goes out by itself, once.
    assert_eq!(step(&mut way, &asks), (false, false));
    way.press(SignInStep::Detecting);
    assert_eq!(step(&mut way, &asks), (false, true));
    let there = view(SignInStep::Credentials);
    assert_eq!(step(&mut way, &there), (true, false));
    assert_eq!(step(&mut way, &there), (false, false));
}

#[test]
fn the_card_stays_closed_until_a_sign_in_runs_out_again() {
    let mut card = ExpiredCard::default();
    assert!(!card.shows(false));
    assert!(card.shows(true));
    card.close();
    assert!(!card.shows(true));
    assert!(!card.shows(false));
    assert!(card.shows(true));
}

#[test]
fn a_remembered_address_skips_the_first_page() {
    let mut way = Way::default();
    let mut start = view(SignInStep::Address);
    start.address = "musik.beispiel.de".to_owned();
    let fields = way.follow(&start, "");
    assert_eq!(fields.address.as_deref(), Some("musik.beispiel.de"));
    assert_eq!(way.page(&start, ""), Page::Address);
}

#[test]
fn an_address_that_fails_is_not_written_over() {
    let mut way = Way::default();
    way.pick(None);
    way.follow(&view(SignInStep::Address), "");
    way.follow(&view(SignInStep::Detecting), "");
    let mut failed = view(SignInStep::Address);
    failed.address = "alt.beispiel.de".to_owned();
    failed.error = Some("nichts".to_owned());
    assert_eq!(way.follow(&failed, "").address, None);
    assert_eq!(way.page(&failed, ""), Page::Address);
}

#[test]
fn a_server_with_people_asks_who_listens() {
    let mut way = Way::default();
    way.pick(None);
    way.follow(&view(SignInStep::Detecting), "");
    let fields = way.follow(&with_people(None), "typed before");
    assert_eq!(fields.name.as_deref(), Some(""));
    assert!(fields.no_password);
    assert_eq!(way.page(&with_people(None), ""), Page::People);
    // Somebody already types a name.
    assert_eq!(way.page(&with_people(None), "Ma"), Page::Name);

    let mara = with_people(Some("Mara"));
    assert_eq!(way.follow(&mara, "").name.as_deref(), Some("Mara"));
    assert_eq!(way.page(&mara, "Mara"), Page::Password);
    assert_eq!(way.back(&mara, "Mara"), Back::LetGo("mara".to_owned()));
    let gone = way.follow(&with_people(None), "Mara");
    assert_eq!(gone.name.as_deref(), Some(""));
    assert_eq!(way.back(&with_people(None), ""), Back::ChangeAddress);

    way.someone_else();
    assert_eq!(way.page(&with_people(None), ""), Page::Name);
    assert_eq!(way.back(&with_people(None), "x"), Back::Here);
    assert_eq!(way.page(&with_people(None), ""), Page::People);
}

#[test]
fn a_known_server_is_only_waited_for() {
    let mut way = Way::to_known_server();
    way.follow(&view(SignInStep::Detecting), "");
    assert_eq!(way.page(&view(SignInStep::Detecting), ""), Page::Waiting);
    let mut none = view(SignInStep::Credentials);
    none.change_address_label = Some("Adresse ändern".to_owned());
    way.follow(&none, "");
    assert_eq!(way.page(&none, ""), Page::Name);
    assert_eq!(way.back(&none, ""), Back::Leave);
    way.follow(&with_people(None), "");
    assert_eq!(way.back(&with_people(None), ""), Back::Leave);
}

#[test]
fn the_way_back_stops_what_runs() {
    let mut way = Way::default();
    way.pick(None);
    way.follow(&view(SignInStep::Detecting), "");
    way.follow(&view(SignInStep::Credentials), "");
    assert_eq!(way.back(&view(SignInStep::SigningIn), "Mara"), Back::Stop);
    assert_eq!(
        way.back(&view(SignInStep::QuickConnect), ""),
        Back::CancelCode
    );
    assert_eq!(way.back(&view(SignInStep::Moved), ""), Back::ChangeAddress);
}
