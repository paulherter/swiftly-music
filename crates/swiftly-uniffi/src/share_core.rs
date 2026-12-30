//! The sharing models of Swiftly Player: its core over `share.rs` and `share_receive.rs`, which Swiftly Music has too.

use std::sync::Arc;

use crate::accounts::SecretsAdapter;
use crate::core::Core;
use crate::error::CoreError;
#[cfg(feature = "share-receive")]
use crate::share::ShareDevice;
use crate::share::ShareModel;
#[cfg(feature = "share-receive")]
use crate::share_receive::ReceiveModel;

#[uniffi::export]
impl Core {
    /// Connecting devices to the support of this one.
    pub fn share_model(&self, locale: String) -> Result<Arc<ShareModel>, CoreError> {
        ShareModel::build(
            &self.support_giver,
            Arc::new(SecretsAdapter::new(self.secrets_handle())),
            self.transport_handle().foreign().clone(),
            &locale,
        )
    }
}

#[cfg(feature = "share-receive")]
#[uniffi::export]
impl Core {
    /// Getting the support from another device.
    pub fn receive_model(
        &self,
        device: ShareDevice,
        locale: String,
    ) -> Result<Arc<ReceiveModel>, CoreError> {
        ReceiveModel::build(
            &self.support_receiver,
            Arc::new(SecretsAdapter::new(self.secrets_handle())),
            self.transport_handle().foreign().clone(),
            swiftly_licence::wire::AskingApp::Player,
            (device, &self.device_name_of_host()),
            &locale,
        )
    }
}

#[cfg(all(test, feature = "share-receive"))]
mod tests {
    /// The hosts read the record with `legacy_support_source` and never withdraw a store's status for it.
    #[test]
    fn a_received_support_is_never_taken_for_a_store_purchase() {
        let record = crate::share_receive::received_support_status(1_798_000_000.0);
        assert_eq!(crate::legacy_support::legacy_support_source(record), "key");
    }
}
