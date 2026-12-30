mod common;

use common::{JELLYFIN_PUBLIC, Rig, SUBSONIC_WRONG_LOGIN, is_credentials, jellyfin, navidrome};
use swiftly_music::{AccountList, SourceKind};
use swiftly_music_vm::{
    MusicAccount, MusicService, SignInFailure, SignInIntent, SignInState, SignInStep,
};
use swiftly_net::{ErrorKind, MockTransport};

fn address(text: &str) -> SignInIntent {
    SignInIntent::SubmitAddress {
        address: text.into(),
        headers: Vec::new(),
    }
}

fn credentials(name: &str, password: &str) -> SignInIntent {
    SignInIntent::SubmitCredentials {
        name: name.into(),
        password: password.into(),
    }
}

#[test]
fn a_subsonic_server_is_found_by_its_ping_and_signed_in() {
    let rig = Rig::new(navidrome());
    let vm = rig.vm("de");
    assert_eq!(vm.view().step, SignInStep::Address);

    vm.send(address("https://music.example.org/"));
    assert!(matches!(vm.state(), SignInState::Detecting { .. }));
    assert!(vm.view().busy);
    assert_eq!(vm.view().primary_label, "Verbinde…");
    rig.spawner.run_all();

    let SignInState::Credentials {
        server, failure, ..
    } = vm.state()
    else {
        panic!("expected credentials, got {:?}", vm.state());
    };
    assert_eq!(failure, None);
    assert_eq!(server.kind, SourceKind::Subsonic);
    assert_eq!(server.address, "https://music.example.org");
    assert_eq!(server.description, "Navidrome 0.64.0");
    assert_eq!(vm.view().title, "music.example.org");
    assert_eq!(vm.view().subtitle, "", "the fields need no explanation");
    assert_eq!(
        vm.view().change_address_label.as_deref(),
        Some("Adresse ändern")
    );

    vm.send(credentials(" anna ", "pw-secret"));
    assert!(matches!(vm.state(), SignInState::SigningIn { .. }));
    rig.spawner.run_all();

    let SignInState::SignedIn { user_name, .. } = vm.state() else {
        panic!("expected signed in, got {:?}", vm.state());
    };
    assert_eq!(user_name, "anna");
    assert_eq!(vm.view().title, "Angemeldet als anna");

    // The core has the account, its source and the stored list.
    let accounts = rig.core.accounts();
    assert!(accounts.signed_in());
    assert_eq!(
        accounts.active().expect("active").kind,
        SourceKind::Subsonic
    );
    let source = rig.core.active_source().expect("source");
    assert_eq!(source.kind(), SourceKind::Subsonic);
    assert_eq!(source.user_name(), "anna");
    let stored: AccountList<MusicAccount> = AccountList::load(&*rig.secrets).expect("stored");
    assert_eq!(stored.active().user_name(), "anna");

    // The password reaches the secret store and nothing a screen reads.
    let shown = format!("{:?} {:?} {:?}", vm.state(), vm.view(), accounts);
    assert!(!shown.contains("pw-secret"), "{shown}");
    let urls = rig.urls().join(" ");
    assert!(
        !urls.contains("pw-secret"),
        "the password never stands in an address"
    );
}

#[test]
fn a_jellyfin_server_is_found_by_its_public_info_and_signed_in_as_swiftly_music() {
    let rig = Rig::new(jellyfin());
    let vm = rig.vm("en");
    vm.send(address("https://tv.example.de"));
    rig.spawner.run_all();

    let SignInState::Credentials { server, .. } = vm.state() else {
        panic!("expected credentials, got {:?}", vm.state());
    };
    assert_eq!(server.kind, SourceKind::Jellyfin);
    assert_eq!(server.name, "Home");
    assert_eq!(server.description, "Jellyfin 10.10.3");
    assert_eq!(vm.view().subtitle, "");

    vm.send(credentials("anna", "pw"));
    rig.spawner.run_all();
    assert!(
        matches!(vm.state(), SignInState::SignedIn { .. }),
        "{:?}",
        vm.state()
    );
    assert_eq!(vm.view().title, "Signed in as anna");

    let source = rig.core.active_source().expect("source");
    assert_eq!(source.kind(), SourceKind::Jellyfin);
    let account = rig.core.account_list().expect("list").active().clone();
    assert!(matches!(&account, MusicAccount::Jellyfin { token, .. } if token == "tok-secret"));

    // Its own client name and device id, never the player's.
    let sign_in = rig
        .transport
        .requests()
        .into_iter()
        .find(|r| r.url.path().ends_with("Users/AuthenticateByName"))
        .expect("sign-in request");
    let header = sign_in
        .headers
        .iter()
        .map(|(n, v)| format!("{n}: {v}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(header.contains("Swiftly Music"), "{header}");
    assert!(header.contains("swiftly-music-install1"), "{header}");
    assert!(
        header.contains("Paul's Gerat"),
        "an ASCII device name: {header}"
    );
}

#[test]
fn the_swiftly_engine_is_signed_in_over_jellyfin_not_subsonic() {
    // The Engine answers the Subsonic ping (type "Swiftly") and the Jellyfin public info, but refuses Subsonic tokens.
    let engine_ping = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","type":"Swiftly","serverVersion":"1.0","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#;
    let transport = MockTransport::new()
        .route("ping.view", 200, engine_ping)
        .route("System/Info/Public", 200, JELLYFIN_PUBLIC)
        .route(
            "swiftly/v1/system",
            200,
            r#"{"product":"swiftly-engine","name":"Keller","version":"1.2","serverId":"abc","features":["requests"]}"#,
        );
    let rig = Rig::new(transport);
    let vm = rig.vm("en");
    vm.send(address("https://engine.example.de"));
    rig.spawner.run_all();

    let SignInState::Credentials { server, .. } = vm.state() else {
        panic!("expected credentials, got {:?}", vm.state());
    };
    assert_eq!(server.kind, SourceKind::Jellyfin);
    assert_eq!(server.service, MusicService::Engine);
    assert_eq!(server.name, "Keller");
    assert_eq!(server.description, "Swiftly Engine 1.2");
}

#[test]
fn an_emby_server_is_no_server_for_this_app() {
    let transport = MockTransport::new()
        .route("ping.view", 404, "Not Found")
        .route(
            "System/Info/Public",
            200,
            r#"{"ServerName":"Old","Version":"4.8.0.0","Id":"e"}"#,
        );
    let rig = Rig::new(transport);
    let vm = rig.vm("de");
    vm.send(address("https://emby.example.de"));
    rig.spawner.run_all();
    assert_eq!(
        vm.state(),
        SignInState::Address {
            typed: "https://emby.example.de".into(),
            failure: Some(SignInFailure::NoServer),
        }
    );
}

#[test]
fn the_address_screen_names_the_three_services_in_order() {
    let rig = Rig::new(navidrome());
    let names: Vec<String> = rig
        .vm("de")
        .view()
        .services
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert_eq!(names, ["Swiftly Engine", "Jellyfin", "Navidrome"]);
}

#[test]
fn a_swiftly_ping_without_jellyfin_info_stays_subsonic() {
    let engine_ping = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","type":"Swiftly","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#;
    let transport = MockTransport::new()
        .route("ping.view", 200, engine_ping)
        .route("System/Info/Public", 404, "Not Found");
    let rig = Rig::new(transport);
    let vm = rig.vm("en");
    vm.send(address("https://engine.example.de"));
    rig.spawner.run_all();

    let SignInState::Credentials { server, .. } = vm.state() else {
        panic!("expected credentials, got {:?}", vm.state());
    };
    assert_eq!(server.kind, SourceKind::Subsonic);
}

#[test]
fn a_wrong_password_stays_on_the_credentials_screen_with_words() {
    let jelly = MockTransport::new()
        .route("ping.view", 404, "Not Found")
        .route("System/Info/Public", 200, JELLYFIN_PUBLIC)
        .route(
            "Users/AuthenticateByName",
            401,
            "Invalid username or password",
        );
    let sub = MockTransport::new()
        .route("ping.view", 200, common::SUBSONIC_ANONYMOUS)
        .route("ping.view", 200, SUBSONIC_WRONG_LOGIN);
    for (transport, kind) in [(jelly, SourceKind::Jellyfin), (sub, SourceKind::Subsonic)] {
        let rig = Rig::new(transport);
        let vm = rig.vm("de");
        vm.send(address("https://music.example.org"));
        rig.spawner.run_all();
        vm.send(credentials("anna", "falsch"));
        rig.spawner.run_all();

        assert!(is_credentials(&vm.state()), "{kind:?}: {:?}", vm.state());
        assert_eq!(
            vm.view().error.as_deref(),
            Some("Benutzername oder Passwort stimmt nicht."),
            "{kind:?}"
        );
        assert!(
            !rig.core.accounts().signed_in(),
            "nothing is stored on a refusal"
        );
        assert!(rig.secrets_empty());
        // The error does not erase the server or the address.
        assert_eq!(vm.view().address, "https://music.example.org");
    }
}

#[test]
fn an_unreachable_address_comes_back_to_the_address_field() {
    let transport =
        MockTransport::new().route_error("ping.view", ErrorKind::Network { code: -1004 });
    let rig = Rig::new(transport);
    let vm = rig.vm("de");
    // With a scheme typed there is no second try.
    vm.send(address("https://nowhere.example"));
    rig.spawner.run_all();
    let SignInState::Address { typed, failure } = vm.state() else {
        panic!("expected the address field, got {:?}", vm.state());
    };
    assert_eq!(typed, "https://nowhere.example");
    assert!(matches!(
        failure,
        Some(SignInFailure::Net(ErrorKind::Network { code: -1004 }))
    ));
    assert!(vm.view().error.is_some());
    assert_eq!(rig.urls().len(), 1, "{:?}", rig.urls());
}

#[test]
fn an_address_without_scheme_that_does_not_connect_on_https_is_tried_on_http() {
    let transport =
        MockTransport::new().route_error("ping.view", ErrorKind::Network { code: -1004 });
    let rig = Rig::new(transport);
    let vm = rig.vm("de");
    vm.send(address("nowhere.example"));
    rig.spawner.run_all();
    let urls = rig.urls();
    assert!(
        urls[0].starts_with("https://nowhere.example/rest/ping.view"),
        "{urls:?}"
    );
    assert!(
        urls[1].starts_with("http://nowhere.example/rest/ping.view"),
        "{urls:?}"
    );
    assert!(matches!(
        vm.state(),
        SignInState::Address {
            failure: Some(_),
            ..
        }
    ));
}

#[test]
fn a_server_that_is_neither_says_so() {
    let transport = MockTransport::new()
        .route("ping.view", 200, "<html>hello</html>")
        .route("System/Info/Public", 404, "nope");
    let rig = Rig::new(transport);
    let vm = rig.vm("de");
    vm.send(address("https://web.example"));
    rig.spawner.run_all();
    assert_eq!(
        vm.view().error.as_deref(),
        Some("Hier läuft weder Jellyfin noch ein Subsonic-Server. Stimmt die Adresse?")
    );
    assert_eq!(vm.view().address, "https://web.example");
}

/// A Swiftly Engine that starts, or rebuilds its database after an update: the address is right.
#[test]
fn a_starting_engine_is_not_called_a_wrong_address() {
    let starting = r#"{"code":"starting","message":"Starting.","requestId":""}"#;
    let rig = Rig::new(
        MockTransport::new()
            .route("swiftly/v1/system", 503, starting)
            .route("ping.view", 503, "Migrating")
            .route("System/Info/Public", 503, "Migrating"),
    );
    let vm = rig.vm("de");
    vm.send(address("https://engine-starts-music.test"));
    rig.spawner.run_all();
    assert_eq!(vm.view().step, SignInStep::Address);
    assert_eq!(
        vm.view().error.as_deref(),
        Some("Der Server startet gerade")
    );
}

#[test]
fn a_text_that_is_no_address_never_reaches_the_network() {
    let rig = Rig::new(MockTransport::new());
    let vm = rig.vm("de");
    vm.send(address("ftp://files.example"));
    assert_eq!(rig.spawner.pending(), 0);
    assert_eq!(
        vm.view().error.as_deref(),
        Some("Das ist keine gültige Adresse.")
    );
    assert!(rig.urls().is_empty());

    // An empty field changes nothing, not even the version.
    let before = vm.version();
    vm.send(address("   "));
    assert_eq!(vm.version(), before);
}

#[test]
fn a_result_of_a_run_that_was_left_is_dropped() {
    let rig = Rig::new(navidrome());
    let vm = rig.vm("de");
    vm.send(address("https://music.example.org"));
    vm.send(SignInIntent::Reset);
    assert_eq!(vm.state(), SignInState::start());
    rig.spawner.run_all();
    assert_eq!(
        vm.state(),
        SignInState::start(),
        "the old detection must not move the screen"
    );

    // While a request runs, other intents wait.
    vm.send(address("https://music.example.org"));
    vm.send(credentials("anna", "pw"));
    assert!(matches!(vm.state(), SignInState::Detecting { .. }));
}

#[test]
fn change_address_goes_back_and_keeps_the_address() {
    let rig = Rig::new(navidrome());
    let vm = rig.vm("de");
    vm.send(address("https://music.example.org"));
    rig.spawner.run_all();
    vm.send(SignInIntent::ChangeAddress);
    assert_eq!(
        vm.state(),
        SignInState::Address {
            typed: "https://music.example.org".into(),
            failure: None
        }
    );
}

#[test]
fn the_screen_speaks_german_and_english() {
    let rig = Rig::new(MockTransport::new());
    let de = rig.vm("de").view();
    let en = rig.vm("en").view();
    assert_eq!(de.title, "Wo läuft dein Musikserver?");
    assert_eq!(en.title, "Where does your music server run?");
    assert_eq!(de.primary_label, "Weiter");
    assert_eq!(en.primary_label, "Next");
    assert_eq!(en.address_label, "Address");
    assert_ne!(de.subtitle, en.subtitle);
}

#[test]
fn the_version_moves_with_every_change_and_changed_answers_at_once_when_behind() {
    let rig = Rig::new(navidrome());
    let vm = rig.vm("de");
    let seen = vm.version();
    vm.send(address("https://music.example.org"));
    assert!(vm.version() > seen);
    let change = futures_executor::block_on(vm.changed(seen));
    assert_eq!(change.parts & swiftly_music_vm::sign_in::part::VIEW, 1);
}

impl Rig {
    fn secrets_empty(&self) -> bool {
        use swiftly_accounts::SecretStore;
        self.secrets.get(swiftly_music::ACCOUNTS_KEY).is_none()
    }
}

#[test]
fn a_jellyfin_server_lists_who_listens_and_a_tap_fills_the_name() {
    let rig = Rig::new(jellyfin().route(
        "Users/Public",
        200,
        r#"[{"Id":"u1","Name":"anna","PrimaryImageTag":"tag1"},{"Id":"u2","Name":"ben"}]"#,
    ));
    let vm = rig.vm("de");
    vm.send(address("https://tv.example.de"));
    rig.spawner.run_all();
    let view = vm.view();
    assert_eq!(view.step, SignInStep::Credentials);
    assert_eq!(view.people_title.as_deref(), Some("Wer hört?"));
    assert_eq!(view.people.len(), 2);
    assert_eq!(view.people[0].name, "anna");
    assert!(
        view.people[0]
            .image_url
            .as_deref()
            .is_some_and(|u| u.contains("Users/u1/Images/Primary") && u.contains("tag=tag1"))
    );
    assert_eq!(view.people[1].image_url, None);
    assert_eq!(view.chosen_name, None);

    vm.send(SignInIntent::ChoosePerson { id: "u2".into() });
    assert_eq!(vm.view().chosen_name.as_deref(), Some("ben"));
    assert!(vm.view().people[1].chosen && !vm.view().people[0].chosen);
    vm.send(SignInIntent::ChoosePerson {
        id: "nobody".into(),
    });
    assert_eq!(
        vm.view().chosen_name.as_deref(),
        Some("ben"),
        "an unknown id changes nothing"
    );
    vm.send(SignInIntent::ChoosePerson { id: "u2".into() });
    assert_eq!(vm.view().chosen_name, None, "a second tap lets go");

    // The row survives a failed sign-in.
    vm.send(credentials("anna", "pw"));
    assert_eq!(vm.view().people.len(), 2);
}

#[test]
fn a_jellyfin_server_that_hides_its_users_and_every_subsonic_server_show_no_row() {
    let rig = Rig::new(jellyfin().route("Users/Public", 401, ""));
    let vm = rig.vm("de");
    vm.send(address("https://tv.example.de"));
    rig.spawner.run_all();
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert!(vm.view().people.is_empty() && vm.view().people_title.is_none());

    let rig = Rig::new(navidrome());
    let vm = rig.vm("de");
    vm.send(address("https://music.example.org"));
    rig.spawner.run_all();
    assert!(vm.view().people.is_empty());
    assert!(
        !rig.urls().iter().any(|u| u.contains("Users/Public")),
        "Subsonic is not asked"
    );
}

/// A home server with a certificate of its own: the sentence says what to do about it.
#[test]
fn a_certificate_nobody_trusts_comes_with_advice() {
    use swiftly_music_vm::sign_in_text::failure_text;
    use swiftly_net::CertificateReason::{
        AppliesNotYet, Expired, NotTrusted, OtherAddress, Otherwise,
    };
    let tr = swiftly_l10n::Translator::new(swiftly_l10n::Locale::parse("de"));
    let german = [NotTrusted, Expired, AppliesNotYet, OtherAddress, Otherwise].map(|reason| {
        let failure = SignInFailure::Net(ErrorKind::Certificate(reason));
        // Every sentence is in the catalogue: the English one is another.
        let en = swiftly_l10n::Translator::new(swiftly_l10n::Locale::parse("en"));
        let text = failure_text(&tr, &failure);
        assert_ne!(text, failure_text(&en, &failure));
        text
    });
    assert!(german[0].contains("selbst erstellt") && german[0].contains("http-Adresse"));
    assert!(
        german.iter().all(|t| t.matches('.').count() >= 2),
        "{german:?}"
    );
}
