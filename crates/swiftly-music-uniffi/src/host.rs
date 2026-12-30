//! The host's pieces turned into what the view models ask for: the task runner and the timer on
//! the core's tokio runtime, the secret store of the accounts, the engine seam.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use swiftly_accounts::SecretRead;
use swiftly_music_vm::{Sleeper, Spawner};
use swiftly_net::{Priority, RequestOptions, scoped};

use crate::runtime::CoreRuntime;
use crate::stores::SecretStore;

/// Runs view model effects on `handle`. Every effect belongs to a screen that is showing, so its
/// requests go out as `Priority::Visible` (ahead of prefetch and background work).
pub(crate) struct CoreSpawner {
    pub(crate) handle: tokio::runtime::Handle,
    /// Keeps an owned runtime alive as long as a view model can still spawn.
    pub(crate) _owner: Option<Arc<CoreRuntime>>,
}

impl Spawner for CoreSpawner {
    fn spawn(&self, task: Pin<Box<dyn Future<Output = ()> + Send>>) {
        // Detached on purpose: a view model aborts its own runs.
        drop(self.handle.spawn(scoped(
            RequestOptions::with_priority(Priority::Visible),
            task,
        )));
    }
}

/// The player's timers (tokio's `sleep`). The timer is created when the future is first polled, which is
/// inside a task of the core's runtime.
pub(crate) struct TokioSleeper;

impl Sleeper for TokioSleeper {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let wait = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::ZERO);
        Box::pin(async move { tokio::time::sleep(wait).await })
    }
}

/// The host's secret store as the account list's.
pub(crate) struct Secrets(pub(crate) Arc<dyn SecretStore>);

impl swiftly_accounts::SecretStore for Secrets {
    fn get(&self, name: &str) -> Option<String> {
        // The host's `get` may fail (device locked): the account list only knows present or absent.
        self.0.get(name.to_owned()).ok().flatten()
    }
    fn read(&self, name: &str) -> SecretRead {
        match self.0.get(name.to_owned()) {
            Ok(Some(value)) => SecretRead::Value(value),
            Ok(None) => SecretRead::Missing,
            Err(_) => SecretRead::Unreadable,
        }
    }
    fn set(&self, name: &str, value: &str) {
        let _ = self.0.set(name.to_owned(), value.to_owned());
    }
    fn remove(&self, name: &str) {
        let _ = self.0.remove(name.to_owned());
    }
}
