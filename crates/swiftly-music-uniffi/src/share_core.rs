//! The sharing models of Swiftly Music: its core over `share.rs` and `share_receive.rs` of the Player. A purchase counts in
//! both apps; what differs is the app that asks, and with it the QR code (`/t/music`), which opens Music on the phone.

use std::sync::Arc;

use swiftly_licence::give::OneGiver;
#[cfg(feature = "share-receive")]
use swiftly_licence::{receive::OneReceiver, wire::AskingApp};

use crate::core::MusicCore;
use crate::error::CoreError;
use crate::host::Secrets;
#[cfg(feature = "share-receive")]
use crate::share::ShareDevice;
use crate::share::ShareModel;
#[cfg(feature = "share-receive")]
use crate::share_receive::ReceiveModel;
use crate::stores::SecretStore;
use crate::transport::ForeignTransport;

/// What the core keeps for connecting devices.
pub(crate) struct Sharing {
    secrets: Arc<dyn SecretStore>,
    giver: OneGiver<ForeignTransport>,
    #[cfg(feature = "share-receive")]
    receiver: OneReceiver<ForeignTransport>,
}

impl Sharing {
    pub(crate) fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            giver: OneGiver::default(),
            #[cfg(feature = "share-receive")]
            receiver: OneReceiver::default(),
        }
    }
}

#[uniffi::export]
impl MusicCore {
    /// Connecting devices to the support of this one.
    pub fn share_model(&self, locale: String) -> Result<Arc<ShareModel>, CoreError> {
        ShareModel::build(
            &self.sharing.giver,
            Arc::new(Secrets(Arc::clone(&self.sharing.secrets))),
            self.foreign(),
            &locale,
        )
    }
}

#[cfg(feature = "share-receive")]
#[uniffi::export]
impl MusicCore {
    /// Getting the support from another device. `name`: what the person knows this device by, its model for example; not
    /// `MusicPlatform::device_name`, which is the name of the app at the music server.
    pub fn receive_model(
        &self,
        device: ShareDevice,
        name: String,
        locale: String,
    ) -> Result<Arc<ReceiveModel>, CoreError> {
        ReceiveModel::build(
            &self.sharing.receiver,
            Arc::new(Secrets(Arc::clone(&self.sharing.secrets))),
            self.foreign(),
            AskingApp::Music,
            (device, &name),
            &locale,
        )
    }
}
