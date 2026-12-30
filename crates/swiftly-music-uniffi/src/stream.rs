//! Streamed HTTP for the player: a server transcode has no end to wait for, so the host delivers its
//! body chunk by chunk (`URLSession` data task on Apple) and the core plays the first bytes at once.
//!
//! The host implements [`StreamHttp`]. `open` starts a GET and returns an id at once; the host then calls
//! [`StreamSink::head`] with status and headers, [`StreamSink::chunk`] for every piece of the body and
//! [`StreamSink::finish`] or [`StreamSink::fail`] at the end. `cancel` ends a transfer (the core calls it
//! when the song stops or a new one starts); the host then sends nothing more for that id.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use futures_util::Stream;
use swiftly_net::{
    CertificateReason, ErrorKind, HttpRequest, HttpResponse, HttpStream, HttpTransport, Method,
    Url, certificate_reason, url_error,
};
use tokio::sync::oneshot;

use crate::backlog::Backlog;
use crate::transport::{CoreTimer, CoreTransport, NetHeader, NetMethod, NetRequest};

/// The host's streaming HTTP. Implemented in Swift with a `URLSession` data task and a delegate.
#[uniffi::export(with_foreign)]
pub trait StreamHttp: Send + Sync {
    /// Starts the request; returns an id for [`cancel`](Self::cancel) without waiting for the answer.
    /// The answer goes to `sink`: `head`, then `chunk` as often as bytes arrive, then `finish` or `fail`.
    fn open(&self, request: NetRequest, sink: Arc<StreamSink>) -> u64;
    /// Ends the transfer with this id (cancels the task). Unknown or finished ids are ignored.
    fn cancel(&self, id: u64);
}

type Head = (u16, Vec<(String, String)>, Option<Url>);

/// The body between the host, which delivers it, and the player, which takes it.
struct Body {
    backlog: Backlog,
    /// Nothing more comes; with an error when the body broke.
    end: Option<Result<(), ErrorKind>>,
    waiting: Option<Waker>,
    /// The player has let go of it.
    dropped: bool,
}

#[derive(Clone)]
struct SharedBody(Arc<Mutex<Body>>);

impl SharedBody {
    fn new(dir: PathBuf) -> Self {
        Self(Arc::new(Mutex::new(Body {
            backlog: Backlog::new(dir),
            end: None,
            waiting: None,
            dropped: false,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Body> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the body unless it is over, then wakes the player.
    fn put(&self, change: impl FnOnce(&mut Body)) {
        let waiting = {
            let mut body = self.lock();
            if body.end.is_some() || body.dropped {
                return;
            }
            change(&mut body);
            body.waiting.take()
        };
        if let Some(waiting) = waiting {
            waiting.wake();
        }
    }
}

/// Where the host delivers one streamed answer.
#[derive(uniffi::Object)]
pub struct StreamSink {
    head: Mutex<Option<oneshot::Sender<Result<Head, ErrorKind>>>>,
    body: SharedBody,
}

#[uniffi::export]
impl StreamSink {
    /// Status and headers are there (after redirects; `url` is the final address).
    pub fn head(&self, status: u16, headers: Vec<NetHeader>, url: Option<String>) {
        let sender = self
            .head
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(sender) = sender {
            let headers = headers.into_iter().map(|h| (h.name, h.value)).collect();
            let _ = sender.send(Ok((status, headers, url.and_then(|u| Url::parse(&u).ok()))));
        }
    }

    /// The next piece of the body.
    pub fn chunk(&self, data: Vec<u8>) {
        self.body.put(|body| body.backlog.push(data));
    }

    /// The body is complete.
    pub fn finish(&self) {
        self.body.put(|body| body.end = Some(Ok(())));
    }

    /// The request or the body failed. `code` is the `NSURLErrorDomain` code (-999 = cancelled).
    pub fn fail(&self, code: i32, text: String) {
        let kind = match code {
            -999 => ErrorKind::Cancelled,
            -1206..=-1200 => ErrorKind::Certificate(
                certificate_reason(code, &text).unwrap_or(CertificateReason::Otherwise),
            ),
            _ => ErrorKind::Network { code },
        };
        let sender = self
            .head
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(Err(kind.clone()));
        }
        self.body.put(|body| body.end = Some(Err(kind)));
    }
}

/// Cancels the host's transfer when the body is dropped.
struct CancelOnDrop {
    host: Arc<dyn StreamHttp>,
    id: u64,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.host.cancel(self.id);
    }
}

struct HostBody {
    body: SharedBody,
    _cancel: CancelOnDrop,
}

impl Stream for HostBody {
    type Item = Result<Vec<u8>, ErrorKind>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut body = self.body.lock();
        if let Some(piece) = body.backlog.pop() {
            // A piece the disk does not give back is a broken body: the player asks for the rest anew.
            return Poll::Ready(Some(piece.map_err(|_| ErrorKind::Network {
                code: url_error::NETWORK_CONNECTION_LOST,
            })));
        }
        match &mut body.end {
            Some(end) => Poll::Ready(std::mem::replace(end, Ok(())).err().map(Err)),
            None => {
                body.waiting = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Drop for HostBody {
    fn drop(&mut self) {
        // The host may hold the sink a little longer: what waits goes now.
        let mut body = self.body.lock();
        body.dropped = true;
        body.backlog = Backlog::new(PathBuf::new());
    }
}

/// The core's transport plus the host's streaming: plain calls go through the shared layer as before,
/// a streamed call goes to the host. Without a host, a stream is the whole body delivered at once.
#[derive(Clone)]
pub struct StreamTransport {
    inner: CoreTransport,
    host: Option<Arc<dyn StreamHttp>>,
    /// Where a long body waits (see [`Backlog`]).
    dir: PathBuf,
}

impl StreamTransport {
    pub fn new(inner: CoreTransport, host: Option<Arc<dyn StreamHttp>>, dir: PathBuf) -> Self {
        Self { inner, host, dir }
    }
}

fn net_request(request: HttpRequest, elsewhere: bool) -> NetRequest {
    NetRequest {
        method: match request.method {
            Method::Get => NetMethod::Get,
            Method::Post => NetMethod::Post,
            Method::Put => NetMethod::Put,
            Method::Delete => NetMethod::Delete,
            Method::Patch => NetMethod::Patch,
        },
        url: request.url.to_string(),
        headers: request
            .headers
            .into_iter()
            .map(|(name, value)| NetHeader { name, value })
            .collect(),
        body: request.body,
        timeout_ms: request
            .timeout
            .map(|t| u64::try_from(t.as_millis()).unwrap_or(u64::MAX)),
        keep_method: request.keep_method,
        no_redirects: request.no_redirects,
        no_own_headers: elsewhere,
    }
}

impl HttpTransport for StreamTransport {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl std::future::Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        self.inner.send(request)
    }

    async fn send_stream(&self, mut request: HttpRequest) -> Result<HttpStream, ErrorKind> {
        swiftly_music_vm::own_headers::apply(&mut request);
        let Some(host) = &self.host else {
            return self
                .inner
                .send(request)
                .await
                .map(HttpStream::from_response);
        };
        // The host checks every certificate, so an https answer says whose server it is.
        swiftly_net::follow(
            request,
            (&CoreTimer, swiftly_net::WHOLE_WAY),
            |_| true,
            |request, elsewhere| Self::open_once(host, request, elsewhere, self.dir.clone()),
        )
        .await
    }
}

impl StreamTransport {
    /// One transfer from one address. `elsewhere`: the way has led over another server.
    async fn open_once(
        host: &Arc<dyn StreamHttp>,
        request: HttpRequest,
        elsewhere: bool,
        dir: PathBuf,
    ) -> Result<HttpStream, ErrorKind> {
        let (head_tx, head_rx) = oneshot::channel();
        let body = SharedBody::new(dir);
        let sink = Arc::new(StreamSink {
            head: Mutex::new(Some(head_tx)),
            body: body.clone(),
        });
        let id = host.open(net_request(request, elsewhere), sink);
        // From here on the transfer ends when this value is dropped (also while waiting for the head).
        let cancel = CancelOnDrop {
            host: Arc::clone(host),
            id,
        };
        let (status, headers, url) = match head_rx.await {
            Ok(answer) => answer?,
            Err(_) => return Err(ErrorKind::Cancelled),
        };
        Ok(HttpStream {
            status,
            headers,
            url,
            elsewhere: false,
            body: Box::pin(HostBody {
                body,
                _cancel: cancel,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{HttpClient, HttpFailure, NetResponse};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    struct NoPlainCalls;

    #[async_trait::async_trait]
    impl HttpClient for NoPlainCalls {
        async fn send(&self, _request: NetRequest) -> Result<NetResponse, HttpFailure> {
            Err(HttpFailure::Cancelled)
        }
    }

    /// Delivers `chunks` pieces of 1000 bytes, `gap` apart, from its own thread.
    struct SlowHost {
        chunks: usize,
        gap: Duration,
        finished: Arc<AtomicBool>,
        cancelled: Arc<AtomicU64>,
        asked: Mutex<Vec<String>>,
    }

    impl StreamHttp for SlowHost {
        fn open(&self, request: NetRequest, sink: Arc<StreamSink>) -> u64 {
            self.asked.lock().unwrap().push(request.url);
            let (chunks, gap, finished) = (self.chunks, self.gap, Arc::clone(&self.finished));
            std::thread::spawn(move || {
                sink.head(200, Vec::new(), None);
                for _ in 0..chunks {
                    sink.chunk(vec![7; 1000]);
                    std::thread::sleep(gap);
                }
                sink.finish();
                finished.store(true, Ordering::SeqCst);
            });
            42
        }
        fn cancel(&self, id: u64) {
            self.cancelled.store(id, Ordering::SeqCst);
        }
    }

    fn rig(chunks: usize, gap: Duration) -> (StreamTransport, Arc<SlowHost>) {
        let host = Arc::new(SlowHost {
            chunks,
            gap,
            finished: Arc::default(),
            cancelled: Arc::default(),
            asked: Mutex::default(),
        });
        let transport = StreamTransport::new(
            CoreTransport::new(Arc::new(NoPlainCalls)),
            Some(Arc::clone(&host) as Arc<dyn StreamHttp>),
            std::env::temp_dir(),
        );
        (transport, host)
    }

    fn request() -> HttpRequest {
        HttpRequest::new(Method::Get, Url::parse("http://127.0.0.1/s?id=1").unwrap())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_first_chunk_is_here_long_before_the_body_is_complete() {
        let (transport, host) = rig(20, Duration::from_millis(50));
        let began = Instant::now();
        let mut stream = transport.send_stream(request()).await.unwrap();
        let first = stream.next_chunk().await.unwrap().unwrap();
        assert_eq!(first.len(), 1000);
        assert!(began.elapsed() < Duration::from_millis(400));
        assert!(!host.finished.load(Ordering::SeqCst));
        let mut total = first.len();
        while let Some(chunk) = stream.next_chunk().await {
            total += chunk.unwrap().len();
        }
        assert_eq!(total, 20_000);
        assert_eq!(host.asked.lock().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_body_that_comes_later_wakes_the_player() {
        let body = SharedBody::new(std::env::temp_dir());
        let mut reader = HostBody {
            body: body.clone(),
            _cancel: CancelOnDrop {
                host: rig(0, Duration::ZERO).1,
                id: 1,
            },
        };
        let taken = tokio::spawn(async move {
            let mut pieces = Vec::new();
            while let Some(piece) =
                std::future::poll_fn(|cx| Pin::new(&mut reader).poll_next(cx)).await
            {
                pieces.push(piece);
            }
            pieces
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        body.put(|b| b.backlog.push(vec![1, 2]));
        tokio::time::sleep(Duration::from_millis(100)).await;
        body.put(|b| b.end = Some(Err(ErrorKind::Cancelled)));
        body.put(|b| b.backlog.push(vec![3]));
        let pieces = tokio::time::timeout(Duration::from_secs(5), taken)
            .await
            .expect("the player sleeps on")
            .unwrap();
        assert_eq!(pieces.len(), 2, "one piece, then the error, then nothing");
        assert_eq!(pieces[0].as_deref().unwrap(), [1, 2]);
        assert!(matches!(pieces[1], Err(ErrorKind::Cancelled)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_stream_cancels_the_hosts_transfer() {
        let (transport, host) = rig(200, Duration::from_millis(20));
        let mut stream = transport.send_stream(request()).await.unwrap();
        let _ = stream.next_chunk().await;
        assert_eq!(host.cancelled.load(Ordering::SeqCst), 0);
        drop(stream);
        assert_eq!(host.cancelled.load(Ordering::SeqCst), 42);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_request_is_an_error_not_an_empty_stream() {
        struct Failing;
        impl StreamHttp for Failing {
            fn open(&self, _request: NetRequest, sink: Arc<StreamSink>) -> u64 {
                sink.fail(-1009, "offline".into());
                1
            }
            fn cancel(&self, _id: u64) {}
        }
        let transport = StreamTransport::new(
            CoreTransport::new(Arc::new(NoPlainCalls)),
            Some(Arc::new(Failing) as Arc<dyn StreamHttp>),
            std::env::temp_dir(),
        );
        let err = transport.send_stream(request()).await.unwrap_err();
        assert!(matches!(err, ErrorKind::Network { code: -1009 }), "{err:?}");
    }

    /// Leads every address but `end.test` on to `to`.
    struct Leads(&'static str, Mutex<Vec<NetRequest>>);

    impl StreamHttp for Leads {
        fn open(&self, request: NetRequest, sink: Arc<StreamSink>) -> u64 {
            let ends = request.url.contains("end.test") || request.url.contains(":8920");
            self.1.lock().unwrap().push(request);
            let to = NetHeader {
                name: "Location".into(),
                value: self.0.into(),
            };
            if ends {
                sink.head(200, Vec::new(), None);
            } else {
                sink.head(307, vec![to], None);
            }
            sink.finish();
            1
        }
        fn cancel(&self, _id: u64) {}
    }

    #[tokio::test]
    async fn content_leaves_for_the_own_server_only() {
        for (to, status, asked) in [
            ("https://end.test/s", 307, 1),
            ("https://own.test:8920/s", 200, 2),
        ] {
            let host = Arc::new(Leads(to, Mutex::default()));
            let transport = StreamTransport::new(
                CoreTransport::new(Arc::new(NoPlainCalls)),
                Some(Arc::clone(&host) as Arc<dyn StreamHttp>),
                std::env::temp_dir(),
            );
            let url = Url::parse("http://own.test/s").unwrap();
            let mut r = HttpRequest::new(Method::Post, url);
            r.body = Some(b"made-up".to_vec());
            let answer = transport.send_stream(r).await.unwrap();
            let seen = host.1.lock().unwrap();
            assert_eq!((answer.status, seen.len()), (status, asked), "{to}");
            assert!(seen.iter().all(|r| r.no_redirects), "{to}");
        }
    }

    /// A value the user set for the own server under a name every request has stays there, whatever the way.
    #[tokio::test]
    async fn an_own_header_stays_with_its_server() {
        for (to, theirs) in [
            ("https://end.test/s", None),
            ("https://ua-own.test:8920/s", Some("made-up")),
        ] {
            let host = Arc::new(Leads(to, Mutex::default()));
            let transport = StreamTransport::new(
                CoreTransport::new(Arc::new(NoPlainCalls)),
                Some(Arc::clone(&host) as Arc<dyn StreamHttp>),
                std::env::temp_dir(),
            );
            let url = Url::parse("http://ua-own.test/s").unwrap();
            let own = swiftly_jellyfin::OwnHeader::new("User-Agent", "made-up");
            swiftly_jellyfin::OwnHeaders::set_down(&[own], &url);
            let answer = transport
                .send_stream(HttpRequest::new(Method::Get, url))
                .await
                .unwrap();
            assert_eq!(answer.elsewhere, theirs.is_none(), "{to}");
            let seen = host.1.lock().unwrap();
            let agent = |r: &NetRequest| {
                let named = |h: &&NetHeader| h.name.eq_ignore_ascii_case("User-Agent");
                r.headers.iter().find(named).map(|h| h.value.clone())
            };
            assert_eq!(agent(&seen[0]).as_deref(), Some("made-up"), "{to}");
            assert_eq!(agent(&seen[1]).as_deref(), theirs, "{to}");
        }
    }
}
