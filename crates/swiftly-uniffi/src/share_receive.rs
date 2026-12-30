//! "Ich bin schon Unterstützer" for the host: this device shows a code and gets the support from another one. Only in
//! builds with the feature `share-receive` (Android) or `share-mac` (the Mac app outside the App Store); the core of the App
//! Store does not contain it. Compiled into `swiftly-music-uniffi` as well, like `share.rs`.

use std::sync::Arc;

use swiftly_accounts::SecretStore;
use swiftly_l10n::{Locale, Translator};
use swiftly_licence::codes;
use swiftly_licence::copy;
use swiftly_licence::hold::{Hold, follow};
use swiftly_licence::key::Plan;
use swiftly_licence::receive::{OneReceiver, ReceiveState, Receiver};
use swiftly_licence::standing::Standing;
use swiftly_licence::target;
use swiftly_licence::wire::{Asker, AskingApp, Problem};
use swiftly_runtime::clock::SystemClock;

use crate::error::CoreError;
use crate::share::{ShareDevice, ShareText, service, text, unix_now};
use crate::transport::{CoreTimer, ForeignTransport};

/// Where the screen with the code stands.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ReceiveStep {
    Idle,
    Opening,
    /// `code`: `ABCD-EFGH` to read; `link`: what the QR code carries.
    Showing {
        code: String,
        link: String,
    },
    Done,
    Failed {
        why: ShareText,
    },
}

/// The support this device has by being connected.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ReceivedSupport {
    None,
    /// Colours and app icons are open.
    Active {
        monthly: bool,
        yearly: bool,
        /// The purchase day, Unix seconds.
        since: f64,
    },
    /// It ended; `why` says it.
    Ended {
        why: ShareText,
    },
    /// The secure store could not be read: keep what was known before.
    Unreadable,
}

/// The support this device has by being connected, and what the host remembers about it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ReceivedNow {
    pub support: ReceivedSupport,
    /// For the setting `support.received`, to hand back with the next question.
    pub hold: String,
}

/// Whether the setting `support.received` says that the status of this device comes from another one.
#[uniffi::export]
pub fn received_support_held(hold: String) -> bool {
    Hold::parse(&hold).holds()
}

/// The status record (`support.status`) for a support received from another device. `since`: Unix seconds.
#[uniffi::export]
pub fn received_support_status(since: f64) -> String {
    swiftly_support::support::status_record(swiftly_support::support::Source::Key, Some(since))
}

/// One per app.
#[derive(uniffi::Object)]
pub struct ReceiveModel {
    receiver: Arc<Receiver<ForeignTransport>>,
    /// The app that shows the code: its QR code opens the same app on the phone.
    app: AskingApp,
    tr: Translator,
}

impl ReceiveModel {
    /// Getting the support from another device. `one`: the receiver the core of the app holds; `name`: what the host calls
    /// this device.
    pub(crate) fn build(
        one: &OneReceiver<ForeignTransport>,
        secrets: Arc<dyn SecretStore>,
        transport: ForeignTransport,
        app: AskingApp,
        (device, name): (ShareDevice, &str),
        locale: &str,
    ) -> Result<Arc<Self>, CoreError> {
        let service = service(transport)?;
        // The one of this app, in whatever language it is asked for.
        let receiver = one.get(&target::address(), || {
            let receiver = Receiver::new(
                service,
                secrets,
                device.into(),
                Some(name),
                target::trust(),
                Arc::new(SystemClock::new()),
                Arc::new(CoreTimer),
            );
            Some(receiver.asking(Asker {
                app,
                // From the website: no store brings this app a purchase by itself.
                from_store: !cfg!(any(feature = "share-web", feature = "share-mac")),
            }))
        });
        Ok(Arc::new(Self {
            receiver: receiver.ok_or_else(|| CoreError::Failed {
                message: "no receiver".to_owned(),
            })?,
            app,
            tr: Translator::new(Locale::parse(locale)),
        }))
    }
}

impl ReceiveModel {
    fn step(&self, state: ReceiveState) -> ReceiveStep {
        match state {
            ReceiveState::Idle => ReceiveStep::Idle,
            ReceiveState::Opening => ReceiveStep::Opening,
            ReceiveState::Showing { code } => ReceiveStep::Showing {
                link: codes::qr_text_of(self.app, &code),
                code: codes::display(&code),
            },
            ReceiveState::Done => ReceiveStep::Done,
            ReceiveState::Failed(problem) => ReceiveStep::Failed {
                why: text(&self.tr, copy::receiving(problem)),
            },
        }
    }

    fn now(&self, standing: Result<Standing, Problem>, hold: String) -> ReceivedNow {
        let Ok(standing) = standing else {
            return ReceivedNow {
                support: ReceivedSupport::Unreadable,
                hold,
            };
        };
        let (next, _) = follow(Hold::parse(&hold), &standing, unix_now());
        ReceivedNow {
            support: match standing {
                Standing::Active { plan, since, .. } => ReceivedSupport::Active {
                    monthly: plan == Plan::Monthly,
                    yearly: plan == Plan::Yearly,
                    since: since as f64,
                },
                Standing::Lapsed { why, .. } => ReceivedSupport::Ended {
                    why: text(&self.tr, copy::lapse(why)),
                },
                Standing::None if next == Hold::Lost => ReceivedSupport::Ended {
                    why: text(&self.tr, copy::lost()),
                },
                Standing::None => ReceivedSupport::None,
            },
            hold: next.text(),
        }
    }
}

#[uniffi::export]
impl ReceiveModel {
    pub fn state(&self) -> ReceiveStep {
        self.step(self.receiver.state())
    }

    /// The support as stored here, without asking anyone. `hold`: the setting `support.received`. The host takes the
    /// status away on `Ended` when that setting said it is held ([`received_support_held`]), and stores the new one.
    pub fn received(&self, hold: String) -> ReceivedNow {
        self.now(self.receiver.standing(), hold)
    }

    /// Asks for a code.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn open(&self) -> Result<ReceiveStep, CoreError> {
        Ok(self.step(self.receiver.open().await))
    }

    /// Waits until the code on screen is confirmed or closed. A code that ran out is replaced by a new one, which this
    /// answers with: call it again for as long as it says `Showing`.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn wait(&self) -> Result<ReceiveStep, CoreError> {
        Ok(self.step(self.receiver.wait_or_renew().await))
    }

    /// Seconds left for the code on screen; nothing without a code.
    pub fn left(&self) -> Option<u32> {
        let left = self.receiver.left()?.as_secs();
        Some(u32::try_from(left).unwrap_or(u32::MAX))
    }

    pub fn close(&self) {
        self.receiver.close();
    }

    /// At start: asks whether the support still counts, when it is time.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn check(&self, hold: String) -> Result<ReceivedNow, CoreError> {
        Ok(self.now(self.receiver.check().await, hold))
    }

    /// Gives the support back. Answers with what went wrong, or nothing.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn leave(&self) -> Result<Option<ShareText>, CoreError> {
        Ok(self
            .receiver
            .leave()
            .await
            .err()
            .map(|p| text(&self.tr, copy::receiving(p))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hosts never withdraw a store's status for it.
    #[test]
    fn a_received_support_is_never_taken_for_a_store_purchase() {
        let record: serde_json::Value =
            serde_json::from_str(&received_support_status(1_798_000_000.0)).unwrap_or_default();
        assert_eq!(
            record,
            serde_json::json!({ "kind": "supporter", "since": 1_798_000_000, "source": "key" })
        );
    }
}
