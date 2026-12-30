//! "Ich bin schon Unterstützer" on Windows and Linux: this device shows a QR code and a short code, a phone with the
//! support confirms, and the looks open here as well. Rules, states and problem texts are `swiftly-licence`; the page
//! talks to [`ConnectLink`], the real app to [`LiveConnect`] over its [`Link`]. Swiftly Music uses the same with its own
//! stores and network. Only with the feature `share`.

use std::sync::{Arc, Mutex, PoisonError};

use swiftly_accounts::SecretStore;
use swiftly_licence::call::Service;
use swiftly_licence::codes;
use swiftly_licence::copy::{self, Sentence};
use swiftly_licence::device::DeviceClass;
use swiftly_licence::hold::{self, HOLD_NAME, Hold, Step};
use swiftly_licence::key::Plan;
use swiftly_licence::receive::{OneReceiver, ReceiveState, Receiver};
use swiftly_licence::standing::Standing;
use swiftly_licence::target;
use swiftly_licence::wire::{Asker, AskingApp};
use swiftly_net::{HttpTransport, TokioTimer};
use swiftly_runtime::SystemClock;
use swiftly_settings::{KeyValueStore, Value};
use swiftly_support::support::{Source, SupportPlan, SupportStatus, SupportStore};
use swiftly_vm::Shared;

use crate::live::Core;
use crate::net::AppTransport;

/// Where connecting stands. One look per case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConnectStep {
    /// The page shows its normal content.
    #[default]
    Closed,
    /// The code is on its way.
    Opening,
    /// The code is on screen.
    Showing {
        /// `ABCDEFGH`.
        code: String,
        /// What the QR code carries.
        link: String,
        /// Seconds left.
        left: u64,
    },
    /// Connected.
    Done,
    /// It did not work, and why.
    Failed(String),
}

/// What the support page shows about connecting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectState {
    /// Where connecting stands.
    pub step: ConnectStep,
    /// Why a support this device had by connecting ended.
    pub ended: Option<String>,
}

/// Connecting as the support page uses it.
pub trait ConnectLink {
    /// The current state (polled every frame; cheap).
    fn state(&self) -> ConnectState;
    /// Asks for a code; the one before is void.
    fn open(&self);
    /// The page was left.
    fn close(&self);
}

/// No network (the demo, goldens): a fixed state.
#[derive(Default)]
pub struct ScriptedConnect(pub Arc<Mutex<ConnectState>>);

impl ConnectLink for ScriptedConnect {
    fn state(&self) -> ConnectState {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn open(&self) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.step = ConnectStep::Showing {
            code: "ABCDEFGH".to_owned(),
            link: codes::qr_text("ABCDEFGH"),
            left: 272,
        };
    }
    fn close(&self) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.step = ConnectStep::Closed;
    }
}

const CLASS: DeviceClass = if cfg!(target_os = "windows") {
    DeviceClass::Windows
} else {
    DeviceClass::Linux
};

/// The connecting of one app: its one receiver, its settings and the runtime it waits on.
pub struct Link<T, S> {
    run: Arc<Receiver<T>>,
    store: S,
    handle: tokio::runtime::Handle,
    app: AskingApp,
}

impl<T, S: Clone> Clone for Link<T, S> {
    fn clone(&self) -> Self {
        Self {
            run: Arc::clone(&self.run),
            store: self.store.clone(),
            handle: self.handle.clone(),
            app: self.app,
        }
    }
}

impl<T, S> Link<T, S>
where
    T: HttpTransport + 'static,
    S: KeyValueStore + Clone + Send + Sync + 'static,
{
    /// `one`: where the app keeps its receiver; `store`: the settings with the support status; `app`: whose code it is, so
    /// that the camera of the phone opens the same app. `None` when the address of the service is no address.
    pub fn new(
        one: &OneReceiver<T>,
        net: T,
        secrets: Arc<dyn SecretStore>,
        store: S,
        handle: tokio::runtime::Handle,
        app: AskingApp,
    ) -> Option<Self> {
        let address = target::address();
        let run = one.get(&address, || {
            let wall = Arc::new(|| crate::support_key::wall_ms() / 1000);
            let service = Service::new(net, &address, wall)?;
            let receiver = Receiver::new(
                service,
                secrets,
                CLASS,
                crate::live::own_name().as_deref(),
                target::trust(),
                Arc::new(SystemClock::new()),
                Arc::new(TokioTimer),
            );
            Some(receiver.asking(Asker {
                app,
                ..Asker::default()
            }))
        })?;
        Some(Self {
            run,
            store,
            handle,
            app,
        })
    }

    /// At start, in the background: asks whether the support still counts, when it is time, and follows the answer.
    /// Nothing happens on a device that was never connected.
    pub fn check_at_start(&self) {
        // An error means the secure store could not be read: what was known before stays.
        let Ok(standing) = self.run.standing() else {
            return;
        };
        carry(&self.store, &standing, crate::support_key::wall_ms());
        if standing != Standing::None {
            let (run, store) = (Arc::clone(&self.run), self.store.clone());
            self.handle.spawn(async move {
                if let Ok(standing) = run.check().await {
                    carry(&store, &standing, crate::support_key::wall_ms());
                }
            });
        }
    }
}

type Settings = crate::support_card::Shared;

fn link(core: &Core) -> Option<Link<Shared<AppTransport>, Settings>> {
    Link::new(
        &core.support,
        Shared(Arc::clone(&core.net)),
        Arc::clone(&core.secrets),
        crate::support_card::Shared(Arc::clone(&core.settings)),
        core.rt().handle().clone(),
        AskingApp::Player,
    )
}

/// What the settings say about where the support comes from.
pub(crate) fn held<S: KeyValueStore>(store: &S) -> Hold {
    Hold::parse(&store.get_string(HOLD_NAME).unwrap_or_default())
}

fn sentence(s: Sentence) -> String {
    // The sentences of this side carry no day.
    swiftly_l10n::t(s.key)
}

/// Brings the status every other part of the app reads (looks, icons, cards) in line with the licence; the rule is the
/// core's ([`hold::follow`]). A key pasted on this device keeps counting by itself.
pub fn carry<S: KeyValueStore + Clone>(store: &S, standing: &Standing, now_ms: i64) {
    let support = SupportStore::new(store.clone());
    let before = held(store);
    let (hold, step) = hold::follow(before, standing, now_ms / 1000);
    if hold != before {
        let _ = store.set(HOLD_NAME, Value::Str(hold.text()));
    }
    match step {
        Step::Stay => {}
        Step::Grant { plan, since } => {
            let _ = support.set_status(SupportStatus::Supporter {
                source: Source::Key,
                since: Some(since as f64),
            });
            let _ = support.set_plan(Some(match plan {
                Plan::Monthly => SupportPlan::Monthly,
                Plan::Yearly => SupportPlan::Yearly,
                Plan::Lifetime => SupportPlan::Lifetime,
            }));
        }
        Step::Withdraw => {
            let _ = support.set_status(SupportStatus::None);
            let _ = support.set_plan(None);
            // Gives it back when a pasted key still counts.
            crate::support_key::opening(store, now_ms);
        }
    }
}

/// [`Link::check_at_start`] of the Player.
pub fn check_at_start(core: &Core) {
    if let Some(link) = link(core) {
        link.check_at_start();
    }
}

/// The real thing over a [`Link`]. Dropping it (the screen goes) ends the wait.
pub struct LiveConnect<T: HttpTransport, S> {
    link: Option<Link<T, S>>,
    ended: Option<String>,
}

impl LiveConnect<Shared<AppTransport>, Settings> {
    /// Connecting for this device in the Player.
    pub fn new(core: &Core) -> Self {
        Self::over(link(core))
    }
}

impl<T, S> LiveConnect<T, S>
where
    T: HttpTransport + 'static,
    S: KeyValueStore + Clone + Send + Sync + 'static,
{
    /// Connecting for this device; without a link the page stays closed.
    pub fn over(link: Option<Link<T, S>>) -> Self {
        let ended = link.as_ref().and_then(|link| {
            let lost = held(&link.store) == Hold::Lost;
            match link.run.standing().ok()? {
                Standing::Lapsed { why, .. } => Some(sentence(copy::lapse(why))),
                Standing::None if lost => Some(sentence(copy::lost())),
                _ => None,
            }
        });
        Self { link, ended }
    }
}

impl<T, S> ConnectLink for LiveConnect<T, S>
where
    T: HttpTransport + 'static,
    S: KeyValueStore + Clone + Send + Sync + 'static,
{
    fn state(&self) -> ConnectState {
        let Some(link) = &self.link else {
            return ConnectState::default();
        };
        let step = match link.run.state() {
            ReceiveState::Idle => ConnectStep::Closed,
            ReceiveState::Opening => ConnectStep::Opening,
            ReceiveState::Showing { code } => ConnectStep::Showing {
                link: codes::qr_text_of(link.app, &code),
                left: link.run.left().unwrap_or_default().as_secs(),
                code,
            },
            ReceiveState::Done => ConnectStep::Done,
            ReceiveState::Failed(problem) => {
                ConnectStep::Failed(sentence(copy::receiving(problem)))
            }
        };
        ConnectState {
            step,
            ended: self.ended.clone(),
        }
    }

    fn open(&self) {
        let Some(link) = self.link.clone() else {
            return;
        };
        let (run, store) = (link.run, link.store);
        link.handle.spawn(async move {
            // The status follows the licence even when the page was left in the last second.
            let mut now = run.open().await;
            if matches!(now, ReceiveState::Showing { .. }) {
                while matches!(now, ReceiveState::Showing { .. }) {
                    now = run.wait_or_renew().await;
                }
                if let Ok(standing) = run.standing() {
                    carry(&store, &standing, crate::support_key::wall_ms());
                }
            }
        });
    }

    fn close(&self) {
        if let Some(link) = &self.link {
            link.run.close();
        }
    }
}

impl<T: HttpTransport, S> Drop for LiveConnect<T, S> {
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            link.run.close();
        }
    }
}

/// The dark runs of a QR code: per row the lengths of light and dark in turn, beginning with light. `None` when the
/// text does not fit.
pub fn qr_rows(text: &str) -> Option<Vec<Vec<i32>>> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let row = |y: i32| {
        let (mut runs, mut dark) = (vec![0], false);
        for x in 0..code.size() {
            if code.get_module(x, y) != dark {
                dark = !dark;
                runs.push(0);
            }
            if let Some(last) = runs.last_mut() {
                *last += 1;
            }
        }
        runs
    };
    Some((0..code.size()).map(row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_screen::Mem;
    use swiftly_licence::standing::Lapse;
    use swiftly_settings::MemoryStore;

    fn supporter(store: &Mem) -> bool {
        SupportStore::new(store.clone()).status().is_supporter()
    }

    #[test]
    fn the_status_follows_the_licence_and_silence_changes_nothing() {
        let store = Mem::shared(Arc::new(MemoryStore::new()));
        carry(&store, &Standing::None, 0);
        assert!(!supporter(&store));
        let active = Standing::Active {
            licence: "a".into(),
            plan: Plan::Monthly,
            since: 1_798_000_000,
            period_end: None,
            expires: None,
            answered: 0,
            tried: 0,
        };
        carry(&store, &active, 0);
        assert!(supporter(&store));
        assert_eq!(
            SupportStore::new(store.clone()).plan(),
            Some(SupportPlan::Monthly)
        );
        carry(&store, &Standing::None, 0);
        assert!(supporter(&store));
        let lapsed = Standing::Lapsed {
            licence: "a".into(),
            plan: Plan::Monthly,
            why: Lapse::Refunded,
            answered: 0,
            tried: 0,
        };
        carry(&store, &lapsed, 0);
        assert!(!supporter(&store));
    }

    #[test]
    fn a_support_without_its_licence_ends_after_the_days_of_grace() {
        const START: i64 = 1_798_000_000_000;
        const DAY: i64 = 86_400_000;
        let store = Mem::shared(Arc::new(MemoryStore::new()));
        let active = Standing::Active {
            licence: "a".into(),
            plan: Plan::Lifetime,
            since: 1_798_000_000,
            period_end: None,
            expires: None,
            answered: 0,
            tried: 0,
        };
        carry(&store, &active, START);
        // The key ring is new, or the settings came from another device: the licence is not there.
        for day in 1..=10 {
            carry(&store, &Standing::None, START + day * DAY);
            assert!(supporter(&store), "day {day}");
        }
        carry(&store, &Standing::None, START + 11 * DAY);
        assert!(!supporter(&store));
        assert_eq!(held(&store), Hold::Lost);
        // Connected anew.
        carry(&store, &active, START + 12 * DAY);
        assert!(supporter(&store));
    }

    /// The monthly key of the test pair (`swiftly-support/tests/it/supporter_key.rs`); it ran out on 2026-11-18.
    const RUN_OUT: &str = "SS2-AIAACAKRBBISOAAREIZUIVLGO6EJTKV3ZTO65722N7B2WICNF3VXWHLLDQOVVU6UNFIEFEBC2EJZ7HTDYFTQ63RSH5W55ZLFZZL5AY2GQEBGUIFKT5DSDMC7WI4FHJSAAXDLBFOKR2DH2NC5565OHLIP";

    #[test]
    fn a_key_that_ran_out_does_not_end_the_support_from_another_device() {
        const NOW: i64 = 1_798_000_000_000;
        let store = Mem::shared(Arc::new(MemoryStore::new()));
        store
            .set("support.key", Value::Str(RUN_OUT.to_owned()))
            .unwrap();
        // The key is read and is over: without another device there is no support.
        SupportStore::new(store.clone())
            .set_status(SupportStatus::Supporter {
                source: Source::Key,
                since: None,
            })
            .unwrap();
        crate::support_key::opening(&store, NOW);
        assert!(!supporter(&store), "the test key is the expired one");
        let active = Standing::Active {
            licence: "a".into(),
            plan: Plan::Lifetime,
            since: 1_798_000_000,
            period_end: None,
            expires: None,
            answered: 0,
            tried: 0,
        };
        carry(&store, &active, NOW);
        // Opening the support page, again and again.
        for _ in 0..2 {
            crate::support_key::opening(&store, NOW);
            assert!(supporter(&store));
        }
        let lapsed = Standing::Lapsed {
            licence: "a".into(),
            plan: Plan::Lifetime,
            why: Lapse::Removed,
            answered: 0,
            tried: 0,
        };
        carry(&store, &lapsed, NOW);
        assert!(!supporter(&store));
    }

    #[test]
    fn a_support_of_this_device_itself_is_not_touched_by_a_missing_licence() {
        let store = Mem::shared(Arc::new(MemoryStore::new()));
        SupportStore::new(store.clone())
            .set_status(SupportStatus::Supporter {
                source: Source::Key,
                since: None,
            })
            .unwrap();
        for day in 0..100 {
            carry(
                &store,
                &Standing::None,
                1_798_000_000_000 + day * 86_400_000,
            );
        }
        assert!(supporter(&store));
    }

    #[test]
    fn the_qr_code_has_its_corners_and_whole_rows() {
        let rows = qr_rows(&codes::qr_text("ABCDEFGH")).unwrap_or_default();
        assert_eq!(rows.len(), 29);
        assert!(rows.iter().all(|r| r.iter().sum::<i32>() == 29));
        // The finder pattern at the top left begins with 7 dark modules.
        assert_eq!(rows[0][..2], [0, 7]);
        assert_eq!(rows[1][..4], [0, 1, 5, 1]);
    }
}
