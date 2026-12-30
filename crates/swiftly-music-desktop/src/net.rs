//! The network of the app: reqwest on the app's own tokio runtime, awaited from whatever thread asked.

use std::sync::{Arc, PoisonError, RwLock};

use swiftly_net::{
    ErrorKind, HttpRequest, HttpResponse, HttpStream, HttpTransport, ReqwestTransport,
    TransportReason,
};

use crate::stored_covers::StoredCovers;

/// One transport for the core, the pictures and the sound.
#[derive(Clone)]
pub struct MusicTransport {
    inner: Arc<ReqwestTransport>,
    handle: tokio::runtime::Handle,
    lent: Arc<RwLock<Option<Lent>>>,
    covers: StoredCovers,
}

/// What opens the pictures of a server that lends them only to the person who is signed in. The value is a secret: it goes
/// to addresses below `base` and is never logged.
#[derive(PartialEq, Eq)]
struct Lent {
    base: String,
    authorization: String,
}

impl MusicTransport {
    /// A transport whose requests run on `handle`.
    pub fn new(handle: tokio::runtime::Handle) -> Result<Self, String> {
        let inner = ReqwestTransport::new().map_err(|e| format!("network: {e:?}"))?;
        Ok(Self {
            inner: Arc::new(inner),
            handle,
            lent: Arc::default(),
            covers: StoredCovers::default(),
        })
    }

    /// The covers of the downloads, which stand in while the server is away.
    pub fn covers(&self) -> &StoredCovers {
        &self.covers
    }

    /// The pictures below an address want this `Authorization` value from now on; `None`: no picture wants one.
    pub fn lend(&self, base_and_value: Option<(String, String)>) {
        let new = base_and_value.map(|(base, authorization)| Lent {
            base,
            authorization,
        });
        if *self.lent.read().unwrap_or_else(PoisonError::into_inner) != new {
            *self.lent.write().unwrap_or_else(PoisonError::into_inner) = new;
        }
    }

    /// The headers a request needs that the core did not make itself: of a picture the server lends, and of a server behind
    /// a gateway. A second call changes nothing.
    fn prepare(&self, request: &mut HttpRequest) {
        if request.header("Authorization").is_none()
            && let Some(lent) = &*self.lent.read().unwrap_or_else(PoisonError::into_inner)
            && crate::asking::is_below(request.url.as_str(), &lent.base)
        {
            request.set_header("Authorization", &lent.authorization);
        }
        swiftly_music_vm::own_headers::apply(request);
    }
}

fn gone() -> ErrorKind {
    ErrorKind::Transport(TransportReason::Other(
        "the request was given up".to_owned(),
    ))
}

/// Ends the task on the runtime when nobody waits for its answer any more.
struct Guard<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for Guard<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl HttpTransport for MusicTransport {
    async fn send(&self, mut request: HttpRequest) -> Result<HttpResponse, ErrorKind> {
        // The core sets the headers on its own requests; pictures and sound come here directly.
        self.prepare(&mut request);
        let picture = StoredCovers::picture(&request);
        let inner = Arc::clone(&self.inner);
        let mut run = Guard(self.handle.spawn(async move { inner.send(request).await }));
        let answer = (&mut run.0).await.unwrap_or_else(|_| Err(gone()));
        match picture {
            Some(url) => self.covers.or_stored(&url, answer),
            None => answer,
        }
    }

    async fn send_stream(&self, mut request: HttpRequest) -> Result<HttpStream, ErrorKind> {
        self.prepare(&mut request);
        let inner = Arc::clone(&self.inner);
        let mut run = Guard(
            self.handle
                .spawn(async move { inner.send_stream(request).await }),
        );
        (&mut run.0).await.unwrap_or_else(|_| Err(gone()))
    }
}
