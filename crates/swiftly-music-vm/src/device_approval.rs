//! **`DeviceApprovalVm`: Quick Connect, the approving side.** Another device shows a code; it is
//! typed in here and that device is signed in with the active account.
//!
//! Only a server that offers Quick Connect gets the page: [`DeviceApprovalView::offered`] says
//! whether the settings show the row at all. Send [`DeviceApprovalIntent::Load`] when the settings
//! or the page appear and after an account change. A Navidrome server never offers it.
//!
//! The server answers a wrong and an expired code the same way, so both share one sentence.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::error_text::page_error;
use swiftly_l10n::{Locale, Translator};
use swiftly_music::ids::AccountKey;
use swiftly_music::source::MusicError;
use swiftly_net::{ErrorKind, HttpTransport, TransportReason};
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::sign_in_text::music_error_text;

/// Bits of the parts of [`DeviceApprovalVm`].
pub mod device_approval_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The fewest characters worth sending.
const MIN_CODE: usize = 4;

/// Where the page stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceApprovalStep {
    /// The server has not said yet whether it offers Quick Connect.
    Checking,
    /// This server offers no Quick Connect: no row, no page.
    Unavailable,
    /// The code can be typed (`error` says why the last one failed).
    Enter,
    /// The code is on its way to the server.
    Sending,
    /// The other device is signed in now.
    Approved,
}

/// The one part of [`DeviceApprovalVm`], every text ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceApprovalView {
    /// Whether the settings show the row.
    pub offered: bool,
    /// Where the page stands.
    pub step: DeviceApprovalStep,
    /// "Quick Connect", for the row and the page.
    pub title: String,
    /// What to do, above the field.
    pub hint: String,
    /// "Code", the name of the field.
    pub code_label: String,
    /// "Freigeben", while sending "Wird freigegeben…".
    pub button_label: String,
    /// Why the last code was not approved.
    pub error: Option<String>,
    /// "Freigegeben. Das andere Gerät ist gleich angemeldet."
    pub done: Option<String>,
}

/// What the page can ask of [`DeviceApprovalVm`]. The code opens the account: never log it.
#[derive(Clone, PartialEq, Eq)]
pub enum DeviceApprovalIntent {
    /// The settings or the page appear, or the account changed.
    Load,
    /// "Freigeben".
    Submit {
        /// The code as typed; spaces do not matter.
        code: String,
    },
}

struct Live {
    /// The account the answers belong to.
    account: Option<AccountKey>,
    offered: bool,
    step: DeviceApprovalStep,
    error: Option<String>,
    /// Counts up whenever the page starts over; an answer of an older run is dropped.
    run: u64,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    live: Mutex<Live>,
    cell: Cell<DeviceApprovalView>,
}

/// The view model that approves another device.
pub struct DeviceApprovalVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for DeviceApprovalVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> DeviceApprovalVm<T> {
    /// On the core's active account. Send [`DeviceApprovalIntent::Load`] first.
    pub fn new(core: MusicCore<T>, locale: Locale) -> Self {
        let translator = Translator::new(locale);
        let live = Live {
            account: None,
            offered: false,
            step: DeviceApprovalStep::Checking,
            error: None,
            run: 0,
        };
        let cell = Cell::new(view_of(&translator, &live));
        Self {
            shell: Arc::new(Shell {
                core,
                translator,
                live: Mutex::new(live),
                cell,
            }),
        }
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<DeviceApprovalView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    /// An intent from the page. Never blocks.
    pub fn send(&self, intent: DeviceApprovalIntent) {
        match intent {
            DeviceApprovalIntent::Load => self.load(),
            DeviceApprovalIntent::Submit { code } => self.submit(&code),
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the state and shows it, under one lock.
    fn update(&self, change: impl FnOnce(&mut Live)) {
        let mut live = self.live();
        change(&mut live);
        self.shell.cell.put(view_of(&self.shell.translator, &live));
    }

    fn load(&self) {
        let source = self.shell.core.active_source();
        let account = source.as_ref().map(|s| s.account());
        let mut run = None;
        self.update(|live| {
            let same = live.account == account;
            if same && live.step == DeviceApprovalStep::Sending {
                return;
            }
            live.run += 1;
            live.error = None;
            if !same {
                live.account = account;
                live.offered = false;
            }
            // What the server said before stands until it answers again.
            live.step = if source.is_none() {
                DeviceApprovalStep::Unavailable
            } else if live.offered {
                DeviceApprovalStep::Enter
            } else {
                DeviceApprovalStep::Checking
            };
            run = Some(live.run);
        });
        let (Some(run), Some(source)) = (run, source) else {
            return;
        };
        let me = self.clone();
        self.spawn(async move {
            let answer = source.device_approval_offered().await;
            me.update(|live| {
                if live.run != run {
                    return;
                }
                // Without an answer the last one stays.
                live.offered = answer.unwrap_or(live.offered);
                live.step = match (live.step, live.offered) {
                    (DeviceApprovalStep::Checking, true) => DeviceApprovalStep::Enter,
                    (DeviceApprovalStep::Checking | DeviceApprovalStep::Enter, false) => {
                        DeviceApprovalStep::Unavailable
                    }
                    (step, _) => step,
                };
            });
        });
    }

    fn submit(&self, typed: &str) {
        let code: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        let Some(source) = self.shell.core.active_source() else {
            return;
        };
        let mut run = None;
        self.update(|live| {
            // A code typed for one account never approves a device for another.
            if live.step != DeviceApprovalStep::Enter || live.account != Some(source.account()) {
                return;
            }
            if code.chars().count() < MIN_CODE {
                live.error = Some(self.shell.translator.t("Der Code ist zu kurz."));
                return;
            }
            live.run += 1;
            live.error = None;
            live.step = DeviceApprovalStep::Sending;
            run = Some(live.run);
        });
        let Some(run) = run else {
            return;
        };
        let me = self.clone();
        self.spawn(async move {
            let result = source.approve_device(&code).await;
            me.shell.core.login_seen(&source, result.as_ref().err());
            me.answered(run, result);
        });
    }

    fn answered(&self, run: u64, result: Result<(), MusicError>) {
        self.update(|live| {
            if live.run != run {
                return;
            }
            match result {
                Ok(()) => live.step = DeviceApprovalStep::Approved,
                Err(error) => {
                    // Switched off since it was asked: the row goes, the page says why.
                    if matches!(
                        error,
                        MusicError::Unsupported
                            | MusicError::Net(ErrorKind::Transport(
                                TransportReason::QuickConnectDisabled
                            ))
                    ) {
                        live.offered = false;
                    }
                    live.step = DeviceApprovalStep::Enter;
                    let tr = &self.shell.translator;
                    // No password was typed here: a 401 is a sign-in that ended.
                    live.error = Some(match &error {
                        MusicError::Net(kind) => page_error(tr, kind),
                        MusicError::NotSignedIn => tr.t("Die Anmeldung gilt nicht mehr."),
                        other => music_error_text(tr, other),
                    });
                }
            }
        });
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }
}

fn view_of(tr: &Translator, live: &Live) -> DeviceApprovalView {
    DeviceApprovalView {
        offered: live.offered,
        step: live.step,
        title: tr.t("Quick Connect"),
        hint: tr.t("Auf dem anderen Gerät steht ein sechsstelliger Code. Gib ihn hier ein, dann meldet es sich mit deinem Konto an."),
        code_label: tr.t("Code"),
        button_label: if live.step == DeviceApprovalStep::Sending {
            tr.t("Wird freigegeben…")
        } else {
            tr.t("Freigeben")
        },
        error: live.error.clone(),
        done: (live.step == DeviceApprovalStep::Approved)
            .then(|| tr.t("Freigegeben. Das andere Gerät ist gleich angemeldet.")),
    }
}
