//! A forward-only byte source over a body that is still arriving (a server transcode): no length, no
//! ranges. The decoder reads the first bytes while the server is still converting; a seek is a new
//! source (the item decides: a new request with a start time, or decode and drop).
//!
//! A worker thread pulls chunks from the fetcher's [`ByteStream`] into a buffer of at most
//! `read_ahead` bytes (`far_ahead` once the song has been heard for a while); when the buffer is full
//! it stops pulling, so the transfer slows down. Closing the source (drop) ends the worker, which
//! drops the stream and cancels the transfer.
//!
//! A line that breaks or falls silent ends the source with an error once its bytes are read; the item
//! then asks for a new stream at the place where it stands.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use swiftly_queue::player::FailKind;
use symphonia::core::io::MediaSource;

use crate::pieces::Pieces;
use crate::source::{
    ByteStream, Chunk, FetchError, Patience, RangeFetcher, SourceConfig, SourceStatus,
    decode_thread_marked, with_retry,
};

/// How often the worker looks at the close flag while the body is quiet.
const POLL: Duration = Duration::from_millis(100);

/// A line that says nothing for this long is not waited for any more once another place is asked for.
const SILENT: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Buf {
    data: Pieces,
    /// Bytes wanted in front of the reader.
    ahead: usize,
    /// The body is complete.
    done: bool,
    error: Option<FetchError>,
    closed: bool,
    /// Bytes handed to the reader so far.
    read: u64,
}

struct Shared {
    buf: Mutex<Buf>,
    cv: Condvar,
}

fn lock(m: &Mutex<Buf>) -> MutexGuard<'_, Buf> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `Read` over a streamed body. Create it with [`ProgressiveSource::open`].
pub(crate) struct ProgressiveSource {
    shared: Arc<Shared>,
    stall: Duration,
    abort: Option<Arc<AtomicU64>>,
    /// Bumped by every load, seek and stop.
    asked: Option<Arc<AtomicU64>>,
}

impl ProgressiveSource {
    /// Opens the stream (returns when status and headers are there) and starts the worker.
    pub(crate) fn open(
        fetcher: &Arc<dyn RangeFetcher>,
        url: &str,
        config: SourceConfig,
    ) -> Result<(Self, SourceStatus), FetchError> {
        // A server transcode is asked for once; only a server that did not answer at all gets more
        // tries, for a moment (nothing was started there).
        let stream = with_retry(&config, true, &|| false, || {
            fetcher.open_stream(url).map_err(|e| FetchError {
                retry: e.retry && e.patience != Patience::Full,
                ..e
            })
        })?;
        let near = config.read_ahead.max(64 * 1024);
        let shared = Arc::new(Shared {
            buf: Mutex::new(Buf {
                ahead: near,
                ..Buf::default()
            }),
            cv: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("swiftly-audio-stream".into())
            .spawn(move || pull(&worker, stream, config.stall))
            .map_err(|_| FetchError::permanent(FailKind::Other))?;
        let for_status = Arc::clone(&shared);
        let for_whole = Arc::clone(&shared);
        let for_far = Arc::clone(&shared);
        let status = SourceStatus::new(move || lock(&for_status.buf).error)
            .with_whole(move || lock(&for_whole.buf).done)
            .with_far(move |far| {
                let ahead = if far {
                    config.far_ahead.max(near)
                } else {
                    near
                };
                lock(&for_far.buf).ahead = ahead;
                for_far.cv.notify_all();
            });
        Ok((
            Self {
                shared,
                stall: config.stall,
                abort: None,
                asked: None,
            },
            status,
        ))
    }

    /// Lets a bump of `abort` cut short a read of the decoder thread that waits for bytes, and one of
    /// `asked` a read on a line that has fallen silent.
    #[must_use]
    pub(crate) fn with_abort(mut self, abort: Arc<AtomicU64>, asked: Arc<AtomicU64>) -> Self {
        self.abort = Some(abort);
        self.asked = Some(asked);
        self
    }
}

impl Drop for ProgressiveSource {
    fn drop(&mut self) {
        lock(&self.shared.buf).closed = true;
        self.shared.cv.notify_all();
    }
}

fn pull(shared: &Shared, mut stream: Box<dyn ByteStream>, stall: Duration) {
    let mut heard = Instant::now();
    loop {
        {
            let mut st = lock(&shared.buf);
            while !st.closed && st.data.len() >= st.ahead {
                st = shared
                    .cv
                    .wait_timeout(st, POLL)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                heard = Instant::now();
            }
            if st.closed {
                return; // the stream is dropped here: the transfer ends
            }
        }
        let next = stream.next_chunk(POLL);
        let mut st = lock(&shared.buf);
        if st.closed {
            return;
        }
        match next {
            Ok(Chunk::Data(bytes)) => {
                heard = Instant::now();
                st.data.push(bytes);
            }
            // Told while the reader still has bytes, so that a new line can be there in time.
            Ok(Chunk::Pending) if heard.elapsed() > stall => {
                st.error = Some(FetchError::slow());
                drop(st);
                shared.cv.notify_all();
                return;
            }
            Ok(Chunk::Pending) => {}
            Ok(Chunk::End) => {
                st.done = true;
                drop(st);
                shared.cv.notify_all();
                return;
            }
            Err(e) => {
                st.error = Some(e);
                drop(st);
                shared.cv.notify_all();
                return;
            }
        }
        drop(st);
        shared.cv.notify_all();
    }
}

impl Read for ProgressiveSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = lock(&self.shared.buf);
        let waiting_since = Instant::now();
        let abort_seen = self.abort.as_ref().map(|a| a.load(Ordering::Acquire));
        let asked_seen = self.asked.as_ref().map(|a| a.load(Ordering::Acquire));
        let interruptible = abort_seen.is_some() && decode_thread_marked();
        loop {
            if !st.data.is_empty() {
                let n = st.data.copy_to(0, out);
                st.data.drop_front(n);
                st.read += n as u64;
                drop(st);
                self.shared.cv.notify_all();
                return Ok(n);
            }
            if let Some(e) = st.error {
                return Err(io::Error::other(format!(
                    "progressive source failed: {:?}",
                    e.kind
                )));
            }
            if st.done {
                return Ok(0);
            }
            if st.closed {
                return Err(io::Error::other("progressive source closed"));
            }
            if interruptible
                && self
                    .abort
                    .as_ref()
                    .is_some_and(|a| Some(a.load(Ordering::Acquire)) != abort_seen)
            {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "progressive source: another song was asked for",
                ));
            }
            if interruptible
                && waiting_since.elapsed() > SILENT
                && self.asked.as_ref().map(|a| a.load(Ordering::Acquire)) != asked_seen
            {
                st.error = Some(FetchError::dropped());
                continue;
            }
            if waiting_since.elapsed() > self.stall {
                st.error = Some(FetchError::slow());
                continue;
            }
            st = self
                .shared
                .cv
                .wait_timeout(st, POLL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Seek for ProgressiveSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        // A forward-only source: only "where am I" is answered.
        match to {
            SeekFrom::Current(0) => Ok(lock(&self.shared.buf).read),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a progressive stream cannot seek",
            )),
        }
    }
}

impl MediaSource for ProgressiveSource {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::source::RangeBody;

    /// A converted song without an end; counts the pieces that were taken.
    struct Endless(Arc<AtomicUsize>);

    impl ByteStream for Endless {
        fn next_chunk(&mut self, _wait: Duration) -> Result<Chunk, FetchError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Chunk::Data(vec![0; 1024]))
        }
    }

    impl RangeFetcher for Endless {
        fn fetch(&self, _url: &str, _start: u64, _len: u64) -> Result<RangeBody, FetchError> {
            Err(FetchError::permanent(FailKind::Other))
        }
        fn open_stream(&self, _url: &str) -> Result<Box<dyn ByteStream>, FetchError> {
            Ok(Box::new(Endless(Arc::clone(&self.0))))
        }
    }

    #[test]
    fn a_converted_song_is_taken_further_ahead_only_when_asked_and_never_beyond_the_cap() {
        let taken = Arc::new(AtomicUsize::new(0));
        let fetcher: Arc<dyn RangeFetcher> = Arc::new(Endless(Arc::clone(&taken)));
        let config = SourceConfig {
            read_ahead: 64 * 1024,
            far_ahead: 512 * 1024,
            ..SourceConfig::default()
        };
        let (_source, status) = ProgressiveSource::open(&fetcher, "x", config).expect("open");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(taken.load(Ordering::SeqCst), 64);
        status.fetch_far(true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(taken.load(Ordering::SeqCst), 512);
    }
}
