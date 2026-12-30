//! What the host (an app or a test) brings: a task runner and a shareable transport.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, Timer};

/// Runs the effects of a view model. The task must not be polled inside `spawn` (the caller may
/// hold a lock); a tokio handle or a thread pool fits.
pub trait Spawner: Send + Sync {
    /// Starts the task and returns at once.
    fn spawn(&self, task: Pin<Box<dyn Future<Output = ()> + Send>>);
}

/// Sleeps for the timers of a view model (the player's ticks). The host implements it over its runtime
/// (tokio's `sleep`, a dispatch timer); tests over a fake clock.
pub trait Sleeper: Send + Sync {
    /// A future that completes after `seconds` (the time may be 0). Dropping it cancels the sleep.
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// The host's [`Sleeper`] as the [`Timer`] of the net layer and the lyrics lookup, so tests with a
/// fake clock drive their time limits too.
pub(crate) struct SleeperTimer(pub(crate) Arc<dyn Sleeper>);

impl Timer for SleeperTimer {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        self.0.sleep(duration.as_secs_f64())
    }
}

/// One transport shared by every source and every sign-in attempt of a [`crate::MusicCore`]
/// (the sources own their transport by value, the host's is one object).
pub(crate) struct Shared<T>(pub(crate) Arc<T>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: HttpTransport> HttpTransport for Shared<T> {
    fn send(
        &self,
        mut request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        crate::own_headers::apply(&mut request);
        self.0.send(request)
    }
}
