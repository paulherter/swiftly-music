//! Quick Connect, the approving side: a code of another device is typed in and that device is signed
//! in. The answers are those of a real Jellyfin: 200 `true` approves, an unknown code and an expired
//! one are both 404, Quick Connect switched off is 401 with a sentence.

#![allow(clippy::expect_used)]

mod common;

use common::{Rig, jellyfin, music, rig_with};
use swiftly_l10n::Locale;
use swiftly_music_vm::{DeviceApprovalIntent, DeviceApprovalStep, DeviceApprovalVm, SignInIntent};
use swiftly_net::{ErrorKind, MockTransport};

const AUTHORIZE: &str = "QuickConnect/Authorize";
const ENABLED: &str = "QuickConnect/Enabled";
const WRONG_OR_EXPIRED: &str = "Der Code ist abgelaufen oder falsch.";

/// Somebody is signed in to a Jellyfin with these answers.
fn signed_in(transport: MockTransport) -> Rig {
    let rig = Rig::new(transport);
    sign_in(&rig, "https://approve.example.de");
    rig
}

fn sign_in(rig: &Rig, address: &str) {
    let vm = rig.vm("de");
    vm.send(SignInIntent::SubmitAddress {
        address: address.into(),
        headers: vec![],
    });
    rig.spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    rig.spawner.poll_all();
    assert!(rig.core.accounts().signed_in());
    rig.transport.clear_requests();
}

fn page(rig: &Rig) -> DeviceApprovalVm<MockTransport> {
    let vm = DeviceApprovalVm::new(rig.core.clone(), Locale::parse("de"));
    vm.send(DeviceApprovalIntent::Load);
    rig.spawner.poll_all();
    vm
}

fn submit(rig: &Rig, vm: &DeviceApprovalVm<MockTransport>, code: &str) {
    vm.send(DeviceApprovalIntent::Submit { code: code.into() });
    rig.spawner.poll_all();
}

fn asked(rig: &Rig, path: &str) -> Vec<String> {
    rig.urls()
        .into_iter()
        .filter(|u| u.contains(path))
        .collect()
}

fn offering() -> MockTransport {
    jellyfin().route(ENABLED, 200, "true")
}

#[test]
fn the_right_code_approves_the_other_device() {
    let rig = signed_in(offering().route(AUTHORIZE, 200, "true"));
    let vm = page(&rig);
    assert!(vm.view().offered);
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter);

    vm.send(DeviceApprovalIntent::Submit {
        code: " 123 456 ".into(),
    });
    assert_eq!(vm.view().step, DeviceApprovalStep::Sending);
    assert_eq!(vm.view().button_label, "Wird freigegeben…");
    // A second tap sends nothing more.
    submit(&rig, &vm, "123456");

    let view = vm.view();
    assert_eq!(view.step, DeviceApprovalStep::Approved);
    assert_eq!(
        view.done.as_deref(),
        Some("Freigegeben. Das andere Gerät ist gleich angemeldet.")
    );
    assert_eq!(view.error, None);
    let sent = asked(&rig, AUTHORIZE);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].ends_with("?code=123456"), "{sent:?}");

    // Opened again, the page takes the next code.
    vm.send(DeviceApprovalIntent::Load);
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter);
    assert_eq!(vm.view().done, None);
}

#[test]
fn a_wrong_code_is_said_and_the_next_one_can_be_typed() {
    let rig = signed_in(
        offering()
            .route(AUTHORIZE, 404, "Error processing request.")
            .route(AUTHORIZE, 200, "true"),
    );
    let vm = page(&rig);
    submit(&rig, &vm, "000000");
    let view = vm.view();
    assert_eq!(view.step, DeviceApprovalStep::Enter);
    assert_eq!(view.error.as_deref(), Some(WRONG_OR_EXPIRED));
    assert!(view.offered);

    submit(&rig, &vm, "123456");
    assert_eq!(vm.view().step, DeviceApprovalStep::Approved);
    assert_eq!(vm.view().error, None);
}

/// A server that answers `false` instead of 404 for a code that ran out.
#[test]
fn an_expired_code_is_said() {
    let rig = signed_in(offering().route(AUTHORIZE, 200, "false"));
    let vm = page(&rig);
    submit(&rig, &vm, "123456");
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter);
    assert_eq!(vm.view().error.as_deref(), Some(WRONG_OR_EXPIRED));
    assert_eq!(vm.view().done, None);
}

#[test]
fn a_short_code_is_not_sent() {
    let rig = signed_in(offering().route(AUTHORIZE, 200, "true"));
    let vm = page(&rig);
    vm.send(DeviceApprovalIntent::Submit {
        code: " 1 2 3 ".into(),
    });
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter, "said at once");
    assert_eq!(vm.view().error.as_deref(), Some("Der Code ist zu kurz."));
    assert!(asked(&rig, AUTHORIZE).is_empty());
}

#[test]
fn a_server_without_quick_connect_offers_nothing_and_is_sent_nothing() {
    for transport in [
        jellyfin().route(ENABLED, 200, "false"),
        // Older servers do not know the address.
        jellyfin().route(ENABLED, 404, "Not Found"),
    ] {
        let rig = signed_in(transport);
        let vm = page(&rig);
        assert!(!vm.view().offered);
        assert_eq!(vm.view().step, DeviceApprovalStep::Unavailable);
        submit(&rig, &vm, "123456");
        assert!(asked(&rig, AUTHORIZE).is_empty());
    }
}

#[test]
fn navidrome_offers_nothing() {
    let (rig, _source) = rig_with(music());
    let vm = page(&rig);
    assert!(!vm.view().offered);
    assert_eq!(vm.view().step, DeviceApprovalStep::Unavailable);
}

/// Switched off between opening the page and sending: Jellyfin says so with a 401. That is no
/// refused sign-in, the account must not be marked as expired.
#[test]
fn quick_connect_switched_off_meanwhile_does_not_end_the_sign_in() {
    let rig = signed_in(
        offering()
            .route(AUTHORIZE, 401, "\"Quick connect is disabled\"")
            .route("Users/u1", 401, ""),
    );
    let vm = page(&rig);
    submit(&rig, &vm, "123456");
    rig.spawner.poll_all();
    let view = vm.view();
    assert_eq!(
        view.error.as_deref(),
        Some("Der Server hat Quick Connect abgeschaltet.")
    );
    assert!(!view.offered);
    assert!(!rig.core.accounts().active().expect("an account").expired);
}

/// A Swiftly Engine answers a wrong code with a bare 401. The sign-in still holds, so it is the code.
#[test]
fn a_bare_401_with_a_good_sign_in_is_a_wrong_code() {
    let rig = signed_in(offering().route(AUTHORIZE, 401, "").route(
        "Users/u1",
        200,
        r#"{"Id":"u1","Name":"anna"}"#,
    ));
    let vm = page(&rig);
    submit(&rig, &vm, "123456");
    rig.spawner.poll_all();
    let view = vm.view();
    assert_eq!(view.error.as_deref(), Some(WRONG_OR_EXPIRED));
    assert_eq!(view.step, DeviceApprovalStep::Enter);
    assert!(view.offered);
    assert!(!rig.core.accounts().active().expect("an account").expired);
}

/// A real refusal of the sign-in still marks the account.
#[test]
fn a_refused_sign_in_marks_the_account() {
    let rig = signed_in(
        offering()
            .route(AUTHORIZE, 401, "")
            .route("Users/u1", 401, ""),
    );
    let vm = page(&rig);
    submit(&rig, &vm, "123456");
    rig.spawner.poll_all();
    assert_eq!(
        vm.view().error.as_deref(),
        Some("Die Anmeldung gilt nicht mehr.")
    );
    assert!(rig.core.accounts().active().expect("an account").expired);
}

/// Without a network the last answer of the server stands: the row does not vanish.
#[test]
fn a_lost_connection_keeps_the_row() {
    let rig = signed_in(offering().route_error(ENABLED, ErrorKind::Network { code: -1009 }));
    // The sign-in asked once already; this page's first question is answered by the lost network.
    let vm = page(&rig);
    assert!(!vm.view().offered, "nothing known yet");

    let rig = signed_in(
        offering()
            .route(ENABLED, 200, "true")
            .route_error(ENABLED, ErrorKind::Network { code: -1009 }),
    );
    let vm = page(&rig);
    assert!(vm.view().offered);
    vm.send(DeviceApprovalIntent::Load);
    rig.spawner.poll_all();
    assert!(vm.view().offered);
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter);
}

/// A server that is starting has not said no.
#[test]
fn a_server_that_is_starting_keeps_the_row() {
    let rig = signed_in(
        offering()
            .route(ENABLED, 200, "true")
            .route(ENABLED, 503, ""),
    );
    let vm = page(&rig);
    assert!(vm.view().offered);
    vm.send(DeviceApprovalIntent::Load);
    rig.spawner.poll_all();
    assert!(vm.view().offered);
}

/// A code typed for one account never approves a device for another.
#[test]
fn an_account_change_starts_over() {
    let rig = signed_in(offering().route(AUTHORIZE, 200, "true"));
    let vm = page(&rig);
    sign_in(&rig, "https://other.example.de");
    submit(&rig, &vm, "123456");
    assert!(asked(&rig, AUTHORIZE).is_empty());
    vm.send(DeviceApprovalIntent::Load);
    rig.spawner.poll_all();
    assert_eq!(vm.view().step, DeviceApprovalStep::Enter);

    let _navidrome = common::sign_in_mock(&rig, music());
    vm.send(DeviceApprovalIntent::Load);
    rig.spawner.poll_all();
    assert!(!vm.view().offered);
    assert_eq!(vm.view().step, DeviceApprovalStep::Unavailable);
}
