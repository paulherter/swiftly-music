//! Quick Connect, the user's own headers and a server that has moved, over the sign-in flow.
//! The table of the own headers is one for the whole process: every test here has a host name of its own.

#![allow(clippy::expect_used)]

mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{JELLYFIN_AUTH, JELLYFIN_PUBLIC, Rig, jellyfin, navidrome};
use swiftly_accounts::SecretStore;
use swiftly_jellyfin::OwnHeaders;
use swiftly_music::SourceKind;
use swiftly_music_vm::own_headers::OWN_HEADERS_KEY;
use swiftly_music_vm::{
    OwnHeader, QuickEnd, QuickPhase, SignInFailure, SignInIntent, SignInState, SignInStep,
};
use swiftly_net::{ErrorKind, HttpResponse, MockTransport, Url};
use swiftly_runtime::FakeClock;

const INITIATE: &str = r#"{"Secret":"made-up-secret","Code":"123456"}"#;
const OPEN: &str = r#"{"Authenticated":false}"#;
const APPROVED: &str = r#"{"Authenticated":true}"#;

fn address(text: &str, headers: Vec<OwnHeader>) -> SignInIntent {
    SignInIntent::SubmitAddress {
        address: text.into(),
        headers,
    }
}

fn gate() -> Vec<OwnHeader> {
    vec![OwnHeader::new("X-Gate", "made-up-value")]
}

fn with_quick() -> MockTransport {
    jellyfin()
        .route("QuickConnect/Enabled", 200, "true")
        .route("QuickConnect/Initiate", 200, INITIATE)
        .route("Users/AuthenticateWithQuickConnect", 200, JELLYFIN_AUTH)
}

/// One second of the wait.
fn second(rig: &Rig, clock: &FakeClock) {
    clock.advance(Duration::from_secs(1));
    rig.spawner.poll_all();
}

fn phase(state: &SignInState) -> &QuickPhase {
    match state {
        SignInState::QuickConnect { phase, .. } => phase,
        other => panic!("expected Quick Connect, got {other:?}"),
    }
}

/// Own headers live in one table for the whole process, and a restart empties it: a test that fills or reads the table holds this,
/// so none of them empties it under another.
fn table() -> MutexGuard<'static, ()> {
    static TABLE: Mutex<()> = Mutex::new(());
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn registered(server: &str) -> usize {
    OwnHeaders::registered(&Url::parse(server).expect("url")).len()
}

#[test]
fn an_approved_code_signs_in_and_the_secret_is_never_shown() {
    let rig = Rig::new(with_quick().route("QuickConnect/Connect", 200, OPEN).route(
        "QuickConnect/Connect",
        200,
        APPROVED,
    ));
    let clock = FakeClock::new();
    let vm = rig.timed_vm("de", &clock);
    vm.send(address("https://quick1.example.de", vec![]));
    rig.spawner.poll_all();
    assert_eq!(
        vm.view().quick_connect_label.as_deref(),
        Some("Mit Quick Connect anmelden")
    );

    vm.send(SignInIntent::StartQuickConnect);
    assert!(vm.view().busy);
    rig.spawner.poll_all();
    let view = vm.view();
    assert_eq!(view.step, SignInStep::QuickConnect);
    let quick = view.quick_connect.as_ref().expect("the panel");
    assert_eq!(quick.code.as_deref(), Some("123456"));
    assert_eq!(
        quick.wait_line.as_deref(),
        Some("Warte auf Freigabe · noch 5:00")
    );
    assert!(!format!("{:?} {view:?}", vm.state()).contains("made-up-secret"));

    second(&rig, &clock);
    assert_eq!(
        phase(&vm.state()),
        &QuickPhase::Waiting {
            code: "123456".into(),
            seconds_left: 299
        }
    );
    for _ in 0..6 {
        second(&rig, &clock);
    }
    assert!(
        matches!(vm.state(), SignInState::SignedIn { .. }),
        "{:?}",
        vm.state()
    );
    let active = rig.core.accounts().active().cloned().expect("an account");
    assert_eq!(
        (active.user_name.as_str(), active.kind),
        ("anna", SourceKind::Jellyfin)
    );
}

#[test]
fn a_code_nobody_approves_runs_out_and_a_new_one_can_be_asked_for() {
    let rig = Rig::new(with_quick().route("QuickConnect/Connect", 200, OPEN));
    let clock = FakeClock::new();
    let vm = rig.timed_vm("de", &clock);
    vm.send(address("https://quick2.example.de", vec![]));
    rig.spawner.poll_all();
    vm.send(SignInIntent::StartQuickConnect);
    rig.spawner.poll_all();
    clock.advance(Duration::from_secs(301));
    rig.spawner.poll_all();
    assert_eq!(phase(&vm.state()), &QuickPhase::Ended(QuickEnd::Expired));
    let quick = vm.view().quick_connect.clone().expect("the panel");
    assert_eq!(quick.code, None);
    assert_eq!(
        (quick.title.as_str(), quick.expired),
        ("Code abgelaufen", true)
    );
    assert_eq!(quick.new_code_label.as_deref(), Some("Neuen Code holen"));
    assert_eq!(rig.spawner.pending(), 0, "nobody asks any more");

    vm.send(SignInIntent::StartQuickConnect);
    rig.spawner.poll_all();
    assert!(matches!(phase(&vm.state()), QuickPhase::Waiting { .. }));
}

#[test]
fn a_code_approved_after_the_way_back_signs_nobody_in() {
    let rig = Rig::new(with_quick().route("QuickConnect/Connect", 200, APPROVED));
    let clock = FakeClock::new();
    let vm = rig.timed_vm("de", &clock);
    vm.send(address("https://quick3.example.de", vec![]));
    rig.spawner.poll_all();
    vm.send(SignInIntent::StartQuickConnect);
    rig.spawner.poll_all();
    vm.send(SignInIntent::CancelQuickConnect);
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert!(vm.view().quick_connect_label.is_some());
    for _ in 0..5 {
        second(&rig, &clock);
    }
    assert_eq!(rig.spawner.pending(), 0, "the wait has ended");
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert!(!rig.core.accounts().signed_in());
}

#[test]
fn a_server_without_quick_connect_offers_none() {
    for (transport, server) in [
        (
            jellyfin().route("QuickConnect/Enabled", 200, "false"),
            "https://quick4.example.de",
        ),
        (navidrome(), "https://quick5.example.de"),
    ] {
        let rig = Rig::new(transport);
        let vm = rig.vm("de");
        vm.send(address(server, vec![]));
        rig.spawner.poll_all();
        assert_eq!(vm.view().step, SignInStep::Credentials);
        assert_eq!(vm.view().quick_connect_label, None);
        vm.send(SignInIntent::StartQuickConnect);
        assert_eq!(vm.view().step, SignInStep::Credentials);
    }
}

#[test]
fn a_refused_start_says_why() {
    let rig = Rig::new(jellyfin().route("QuickConnect/Enabled", 200, "true").route(
        "QuickConnect/Initiate",
        401,
        "",
    ));
    let vm = rig.vm("de");
    vm.send(address("https://quick6.example.de", vec![]));
    rig.spawner.poll_all();
    vm.send(SignInIntent::StartQuickConnect);
    rig.spawner.poll_all();
    assert!(matches!(
        phase(&vm.state()),
        QuickPhase::Ended(QuickEnd::Failed(SignInFailure::Net(ErrorKind::Transport(
            _
        ))))
    ));
    assert!(
        vm.view()
            .quick_connect
            .as_ref()
            .is_some_and(|q| q.error.is_some())
    );
}

#[test]
fn typed_headers_go_with_every_request_and_survive_a_restart() {
    let _table = table();
    let server = "https://gate1.example.de";
    let rig = Rig::new(jellyfin());
    let vm = rig.vm("de");
    vm.send(address(server, gate()));
    rig.spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    rig.spawner.poll_all();
    assert!(rig.core.accounts().signed_in());
    for request in rig.transport.requests() {
        assert!(
            request
                .headers
                .iter()
                .any(|(n, v)| n == "X-Gate" && v == "made-up-value"),
            "{}",
            request.url.path()
        );
    }
    assert!(!format!("{:?} {:?}", vm.state(), vm.view()).contains("made-up-value"));

    // A new process starts with an empty table and reads the stored one.
    OwnHeaders::set_down(&[], &Url::parse(server).expect("url"));
    let again = rig.restarted();
    let key = again.core.accounts().active().expect("account").key.clone();
    assert_eq!(again.core.own_headers(&key), gate());

    // The last account at the server takes them along when it goes.
    again.core.sign_out(&key);
    assert_eq!(registered(server), 0);
    assert!(
        !again
            .secrets
            .get(OWN_HEADERS_KEY)
            .is_some_and(|t| t.contains("gate1"))
    );
}

#[test]
fn headers_of_a_failed_check_do_not_stay() {
    let _table = table();
    let server = "https://gate2.example.de";
    let rig =
        Rig::new(MockTransport::new().route_error("ping.view", ErrorKind::Network { code: -1001 }));
    let vm = rig.vm("de");
    vm.send(address(server, gate()));
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, SignInStep::Address);
    assert_eq!(registered(server), 0);
    assert_eq!(registered("http://gate2.example.de"), 0);
}

#[test]
fn headers_of_a_sign_in_that_was_left_go_again() {
    let _table = table();
    let left = "https://gate4.example.de";
    let rig = Rig::new(jellyfin());
    let vm = rig.vm("de");
    // Left at the password.
    vm.send(address(left, gate()));
    rig.spawner.poll_all();
    assert_eq!(registered(left), 1);
    vm.send(SignInIntent::ChangeAddress);
    assert_eq!(registered(left), 0);
    // Left before the check was done.
    vm.send(address(left, gate()));
    vm.send(SignInIntent::Reset);
    rig.spawner.poll_all();
    assert_eq!(registered(left), 0);
    // Signing in elsewhere stores nothing of it.
    vm.send(address("https://gate5.example.de", gate()));
    rig.spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    rig.spawner.poll_all();
    let stored = rig.secrets.get(OWN_HEADERS_KEY).expect("stored");
    assert!(stored.contains("gate5") && !stored.contains("gate4"));
    // Reset after the sign-in leaves the account its headers.
    vm.send(SignInIntent::Reset);
    assert_eq!(registered("https://gate5.example.de"), 1);
}

#[test]
fn a_wrong_header_typed_again_does_not_stay_with_the_running_account() {
    let _table = table();
    let server = "https://gate6.example.de";
    let rig = Rig::new(jellyfin());
    let vm = rig.vm("de");
    vm.send(address(server, gate()));
    rig.spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    rig.spawner.poll_all();
    vm.send(SignInIntent::Reset);
    vm.send(address(
        server,
        vec![OwnHeader::new("X-Gate", "typed-wrong")],
    ));
    rig.spawner.poll_all();
    vm.send(SignInIntent::Reset);
    let key = rig.core.accounts().active().expect("account").key.clone();
    assert_eq!(rig.core.own_headers(&key), gate());
}

#[test]
fn headers_can_be_changed_and_taken_away_later() {
    let _table = table();
    let server = "https://gate3.example.de";
    let rig = Rig::new(jellyfin());
    let vm = rig.vm("de");
    vm.send(address(server, vec![]));
    rig.spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    rig.spawner.poll_all();
    let key = rig.core.accounts().active().expect("account").key.clone();
    rig.core.set_own_headers(&key, &gate());
    assert_eq!(rig.core.own_headers(&key), gate());
    assert!(
        rig.secrets
            .get(OWN_HEADERS_KEY)
            .is_some_and(|t| t.contains("gate3"))
    );
    rig.core.set_own_headers(&key, &[]);
    assert!(rig.core.own_headers(&key).is_empty());
    assert!(
        !rig.secrets
            .get(OWN_HEADERS_KEY)
            .is_some_and(|t| t.contains("gate3"))
    );
}

fn answered_from(url: &str) -> HttpResponse {
    let mut response = HttpResponse::new(200, JELLYFIN_PUBLIC);
    response.url = Some(Url::parse(url).expect("url"));
    response
}

#[test]
fn a_server_that_moved_under_its_name_is_taken_there_with_its_headers() {
    let _table = table();
    let rig = Rig::new(
        MockTransport::new()
            .route("ping.view", 404, "Not Found")
            .route_response(
                "System/Info/Public",
                answered_from("https://moved1.example.de/System/Info/Public"),
            ),
    );
    let vm = rig.vm("de");
    vm.send(address("http://moved1.example.de", gate()));
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert_eq!(vm.view().address, "https://moved1.example.de");
    assert_eq!(registered("https://moved1.example.de"), 1);
    assert_eq!(registered("http://moved1.example.de"), 0);
}

#[test]
fn another_name_is_asked_for_first_and_gets_no_headers() {
    let _table = table();
    let rig = Rig::new(
        MockTransport::new()
            .route("ping.view", 404, "Not Found")
            .route_response(
                "System/Info/Public",
                answered_from("https://moved2b.example.org/System/Info/Public"),
            ),
    );
    let vm = rig.vm("de");
    vm.send(address("https://moved2a.example.de", gate()));
    rig.spawner.poll_all();
    let view = vm.view();
    assert_eq!(view.step, SignInStep::Moved);
    assert_eq!(view.address, "https://moved2b.example.org");
    assert_eq!(registered("https://moved2a.example.de"), 0);

    vm.send(SignInIntent::AnswerMove { take: false });
    assert_eq!(vm.view().address, "https://moved2a.example.de");
    assert_eq!(vm.view().step, SignInStep::Address);

    vm.send(address("https://moved2a.example.de", gate()));
    rig.spawner.poll_all();
    rig.transport.clear_requests();
    vm.send(SignInIntent::AnswerMove { take: true });
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert_eq!(vm.view().address, "https://moved2b.example.org");
    assert!(
        rig.transport
            .requests()
            .iter()
            .all(|r| r.headers.iter().all(|(n, _)| n != "X-Gate"))
    );
}

#[test]
fn a_server_that_did_not_answer_about_quick_connect_is_asked_again_after_a_failed_sign_in() {
    let rig = Rig::new(
        MockTransport::new()
            .route("ping.view", 404, "Not Found")
            .route("System/Info/Public", 200, JELLYFIN_PUBLIC)
            .route("Users/AuthenticateByName", 401, "")
            .route_error("QuickConnect/Enabled", ErrorKind::Network { code: -1001 })
            .route("QuickConnect/Enabled", 200, "true"),
    );
    let vm = rig.vm("de");
    vm.send(address("https://quick7.example.de", vec![]));
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert_eq!(vm.view().quick_connect_label, None);
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "wrong".into(),
    });
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, SignInStep::Credentials);
    assert!(vm.view().quick_connect_label.is_some());
}
