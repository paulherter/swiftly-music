//! A seekable byte source over HTTP `Range` requests with a read-ahead window.
//!
//! [`RangeFetcher`] is the one call the network side must offer (a blocking fetch of a byte range);
//! [`RangeSource`] wraps it into `Read + Seek` for Symphonia.
//!
//! **Time to the first sound is the number of serial round trips before the probe is done.** A
//! probe jumps around (MP3 reads the ID3v1 tag at the end, MP4 walks its atoms, FLAC asks for the
//! length with `SeekFrom::End(0)`) and comes back to the start. Therefore:
//! - a seek never throws data away: the window the cursor leaves is parked (the start of the file
//!   up to 2 MiB, other windows up to 1 MiB, three at most) and a seek back into it costs nothing;
//! - a seek to the end of the file (`End(0)`) only moves the cursor;
//! - the end of the file is fetched at the same time as the first chunk (suffix range), so the
//!   probe's jump to the tag at the end is already answered when it comes;
//! - the first request is small (`first_chunk`), the following ones are `chunk` big;
//! - a seek that misses starts its own worker at once instead of waiting for the fetch that is
//!   still running for the old position (that one lands in a parked window when it is done).
//!
//! **How far ahead.** A source starts with the near window (`read_ahead`): that is all a prepared song
//! and one that is skipped at once ever load. The engine widens it to `far_ahead` once the song has
//! really been heard for a while ([`SourceStatus::fetch_far`]), so that it plays on without a network.

use std::cell::Cell;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use swiftly_queue::player::FailKind;
use symphonia::core::io::MediaSource;

use crate::pieces::Pieces;

/// How long the start of a song keeps trying after a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patience {
    /// Plainly nobody there (no network, refused, no such name): `start_patience`.
    Moment,
    /// The line broke before an answer (a dying server, or a phone that changes from Wi-Fi to mobile
    /// data): `drop_patience`.
    Short,
    /// Somebody is there or may be, only slow: all `attempts`.
    Full,
}

/// Why a range could not be fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchError {
    pub kind: FailKind,
    /// A network problem or a 5xx answer: worth another try.
    pub retry: bool,
    pub patience: Patience,
}

impl FetchError {
    const fn again(kind: FailKind, patience: Patience) -> Self {
        Self {
            kind,
            retry: true,
            patience,
        }
    }
    /// The server answered with a failure of its own.
    pub const fn network() -> Self {
        Self::again(FailKind::Network, Patience::Full)
    }
    /// Nobody there.
    pub const fn unreachable() -> Self {
        Self::again(FailKind::Unreachable, Patience::Moment)
    }
    /// The line broke.
    pub const fn dropped() -> Self {
        Self::again(FailKind::Unreachable, Patience::Short)
    }
    /// No answer in time, or only one of a server that is overloaded or not there behind its gateway.
    pub const fn slow() -> Self {
        Self::again(FailKind::Unreachable, Patience::Full)
    }
    /// What a status of failure means: is the server away for every song, or does this one fail there (a file
    /// it cannot convert answers 500 for ever)?
    #[cfg(feature = "net")]
    const fn refused(status: u16) -> Self {
        match status {
            404 | 410 => Self::permanent(FailKind::NotFound),
            408 | 429 | 502..=504 => Self::slow(),
            500.. => Self::network(),
            _ => Self::permanent(FailKind::Other),
        }
    }
    pub const fn permanent(kind: FailKind) -> Self {
        Self {
            kind,
            retry: false,
            patience: Patience::Full,
        }
    }
}

/// The answer to one range request.
#[derive(Debug, Clone)]
pub struct RangeBody {
    /// The bytes starting at the requested offset (fewer than asked at the end of the file).
    pub data: Vec<u8>,
    /// The full size of the file, when the server told it.
    pub total: Option<u64>,
}

/// Fetches `len` bytes from `start` of `url`, blocking. Implemented over the core's HTTP transport
/// (`TransportFetcher`, feature `net`), for local files (`FileFetcher`) and by tests.
pub trait RangeFetcher: Send + Sync + 'static {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError>;

    /// The last `len` bytes (a suffix range), with `total` set. Optional: the default says no, and the
    /// source then asks for the end with a normal range once it knows the size.
    fn fetch_suffix(&self, _url: &str, _len: u64) -> Result<RangeBody, FetchError> {
        Err(FetchError::permanent(FailKind::Other))
    }

    /// Opens `url` as one body that is delivered while it arrives (no range, no length): returns when
    /// status and headers are there. Optional: the default says no.
    fn open_stream(&self, _url: &str) -> Result<Box<dyn ByteStream>, FetchError> {
        Err(FetchError::permanent(FailKind::Other))
    }
}

/// What the next wait for a streamed body found.
#[derive(Debug)]
pub enum Chunk {
    /// Bytes of the body.
    Data(Vec<u8>),
    /// Nothing came within the wait; ask again.
    Pending,
    /// The body is complete.
    End,
}

/// A body that arrives chunk by chunk (a server transcode). Dropping it cancels the transfer.
pub trait ByteStream: Send {
    /// Waits up to `wait` for the next chunk.
    fn next_chunk(&mut self, wait: Duration) -> Result<Chunk, FetchError>;
}

/// How long the end of the file may take that is asked for along with the first chunk.
const TAIL_PATIENCE: Duration = Duration::from_secs(2);

/// Tuning of a [`RangeSource`].
#[derive(Debug, Clone, Copy)]
pub struct SourceConfig {
    /// Size of one range request (after the first). Also with the far window: on a weak line a bigger one
    /// would run into the time limit of a request, and a break or a seek costs no more than this.
    pub chunk: usize,
    /// Size of the first request of a source and of the first one after a seek that missed: small, so
    /// the first bytes are there early on a slow line.
    pub first_chunk: usize,
    /// Bytes of the end of the file fetched together with the first chunk (0: off).
    pub tail: usize,
    /// How many bytes are kept ready in front of the read cursor.
    pub read_ahead: usize,
    /// The same for the song that has been heard for `far_after`: it is fetched whole up to here.
    pub far_ahead: usize,
    /// Seconds of the song that are heard before the far window opens.
    pub far_after: f64,
    /// Bytes behind the cursor that stay buffered (cheap short backward seeks while probing).
    pub back_keep: usize,
    /// The same once the far window was open: a step back must not throw the fetched rest away.
    pub far_back: usize,
    /// Tries per chunk before the source fails (the first try included).
    pub attempts: u32,
    /// Wait before the second try; doubles every time.
    pub backoff: Duration,
    /// How long the start of a song keeps trying where plainly nobody is
    /// ([`FetchError::unreachable`]). A try that still runs is never cut short, a slow answer is
    /// waited for, and a song that runs always gets all its `attempts`.
    pub start_patience: Duration,
    /// The same for a line that broke ([`FetchError::dropped`]).
    pub drop_patience: Duration,
    /// Longest time one `read` waits for bytes that do not come (a stream the server or the host's
    /// HTTP client holds back for ever). Then the source fails like a server that is gone.
    pub stall: Duration,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            chunk: 256 * 1024,
            first_chunk: 128 * 1024,
            tail: 64 * 1024,
            read_ahead: 4 * 1024 * 1024,
            // Seven minutes of a CD in FLAC, 20 of MP3 at 320, two of hi-res, more than 50 of an
            // audiobook. Hi-res files of 150 MB and books of several hundred would get a phone's app
            // ended in the background, so no song is held beyond this, whatever its size.
            far_ahead: 48 * 1024 * 1024,
            // Who skips from song to song pays for the near window only, as ever; after that a skip
            // costs at most the rest of the song.
            far_after: 10.0,
            back_keep: 512 * 1024,
            far_back: 8 * 1024 * 1024,
            attempts: 5,
            backoff: Duration::from_millis(200),
            start_patience: Duration::from_secs(2),
            drop_patience: Duration::from_secs(5),
            stall: Duration::from_secs(20),
        }
    }
}

thread_local! {
    /// Set on the decoder thread: only its reads may be cut short by a new `load`/`stop`.
    static DECODE_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// The calling thread is the decoder thread (see [`mark_decode_thread`]).
pub(crate) fn decode_thread_marked() -> bool {
    DECODE_THREAD.with(Cell::get)
}

/// Marks the calling thread as the decoder thread (see [`RangeSource::with_abort`]).
pub(crate) fn mark_decode_thread() {
    DECODE_THREAD.with(|f| f.set(true));
}

/// After a round of failed tries the worker rests at least this long while the reader still has bytes.
/// With more than the near window left it doubles with every round, up to 16 times.
const REST: Duration = Duration::from_secs(2);

/// Tries after the first one where the server answers with a failure of its own: it will hardly think again,
/// and the next song waits.
const ANSWERED_RETRIES: u32 = 2;

/// What a parked window may keep: the start of the file, and any other window.
const PARK_HEAD: usize = 2 * 1024 * 1024;
const PARK_OTHER: usize = 1024 * 1024;
const MAX_PARKED: usize = 3;

/// A run of bytes `start..start + data.len()`.
#[derive(Default)]
struct Window {
    start: u64,
    data: Pieces,
}

impl Window {
    fn of(start: u64, bytes: Vec<u8>) -> Self {
        let mut data = Pieces::default();
        data.push(bytes);
        Self { start, data }
    }
    fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }
    /// The cursor can read here or wait for the next bytes here.
    fn reaches(&self, pos: u64) -> bool {
        pos >= self.start && pos <= self.end()
    }
    fn drop_front(&mut self, n: usize) {
        self.data.drop_front(n);
        self.start += n as u64;
    }
}

#[derive(Default)]
struct Buf {
    /// The window the cursor reads from and the worker extends.
    cur: Window,
    parked: Vec<Window>,
    pos: u64,
    total: Option<u64>,
    error: Option<FetchError>,
    closed: bool,
    /// Bumped when the window the worker extends changes; a worker of an older generation ends.
    era: u64,
    /// Ranges being fetched now (no two threads fetch the same bytes).
    inflight: Vec<(u64, u64)>,
    /// The suffix request of the start is still running, since then.
    tail_pending: Option<Instant>,
    /// Bytes wanted in front of the cursor, and kept behind it.
    ahead: usize,
    back: usize,
}

impl Buf {
    /// Keeps `w` for a later seek back into it.
    fn park(&mut self, mut w: Window) {
        if w.data.is_empty() {
            return;
        }
        w.data
            .truncate(if w.start == 0 { PARK_HEAD } else { PARK_OTHER });
        // Same bytes twice are no use: a window inside another one goes away.
        self.parked
            .retain(|p| !(p.start >= w.start && p.end() <= w.end()));
        if self.parked.len() >= MAX_PARKED {
            let evict = self.parked.iter().position(|p| p.start != 0).unwrap_or(0);
            self.parked.remove(evict);
        }
        self.parked.push(w);
    }

    /// Makes `target` readable from `cur`. True when the worker has to be started again.
    fn locate(&mut self, target: u64) -> bool {
        if self.cur.reaches(target) {
            return false;
        }
        let incoming = match self.parked.iter().position(|w| w.reaches(target)) {
            Some(i) => self.parked.remove(i),
            None => Window {
                start: target,
                data: Pieces::default(),
            },
        };
        let old = std::mem::replace(&mut self.cur, incoming);
        self.park(old);
        self.era += 1;
        self.error = None;
        true
    }

    /// Bytes arrived for offset `at`: they go where they continue a window, else where the cursor waits.
    fn deliver(&mut self, at: u64, mut data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        if self.cur.end() == at {
            self.cur.data.push(data);
            // Only a cursor inside the window moves its back edge (a cursor parked at the end of the
            // file must not eat the start of the window).
            let behind = self.pos.saturating_sub(self.cur.start) as usize;
            if self.cur.reaches(self.pos) && behind > self.back {
                self.cur.drop_front(behind - self.back);
            }
            self.absorb();
        } else if let Some(w) = self.parked.iter_mut().find(|w| w.end() == at) {
            let room = if w.start == 0 { PARK_HEAD } else { PARK_OTHER };
            data.truncate(room.saturating_sub(w.data.len()));
            w.data.push(data);
        } else if self.cur.data.is_empty()
            && at <= self.cur.start
            && self.cur.start < at + data.len() as u64
        {
            // The cursor waits inside what came (a late answer for the old position).
            self.cur = Window::of(at, data);
        } else {
            self.park(Window::of(at, data));
        }
    }

    /// The window grew into a parked one: join them.
    fn absorb(&mut self) {
        while let Some(i) = self.parked.iter().position(|w| {
            w.start <= self.cur.end() && w.end() > self.cur.end() && w.start >= self.cur.start
        }) {
            let mut w = self.parked.remove(i);
            w.drop_front((self.cur.end() - w.start) as usize);
            self.cur.data.append(w.data);
        }
        let (s, e) = (self.cur.start, self.cur.end());
        self.parked.retain(|w| !(w.start >= s && w.end() <= e));
    }
}

struct Shared {
    buf: Mutex<Buf>,
    cv: Condvar,
    fetcher: Arc<dyn RangeFetcher>,
    url: String,
    config: SourceConfig,
}

fn lock(m: &Mutex<Buf>) -> MutexGuard<'_, Buf> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Handle to read why a source failed, and whether a stream has arrived to its end.
#[derive(Clone)]
pub struct SourceStatus {
    error: Arc<dyn Fn() -> Option<FetchError> + Send + Sync>,
    whole: Arc<dyn Fn() -> bool + Send + Sync>,
    far: Arc<dyn Fn(bool) + Send + Sync>,
}

impl SourceStatus {
    pub(crate) fn new(error: impl Fn() -> Option<FetchError> + Send + Sync + 'static) -> Self {
        Self {
            error: Arc::new(error),
            whole: Arc::new(|| false),
            far: Arc::new(|_| {}),
        }
    }

    pub(crate) fn with_whole(mut self, whole: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.whole = Arc::new(whole);
        self
    }

    pub(crate) fn with_far(mut self, far: impl Fn(bool) + Send + Sync + 'static) -> Self {
        self.far = Arc::new(far);
        self
    }

    /// Opens the far window (`far_ahead`), or goes back to the near one; what is there stays there.
    pub fn fetch_far(&self, far: bool) {
        (self.far)(far);
    }

    /// The error that stopped the source, if any.
    pub fn error(&self) -> Option<FetchError> {
        (self.error)()
    }

    /// The body of a stream is here to its end: no line can break in it any more.
    pub(crate) fn is_whole(&self) -> bool {
        (self.whole)()
    }
}

/// `Read + Seek` over a URL. Create it with [`RangeSource::open`].
pub struct RangeSource {
    shared: Arc<Shared>,
    /// Bumped by the engine on `load`/`stop`: a read of the decoder thread that waits for bytes
    /// then returns at once (the thread has to serve the command, the stream is not wanted any more).
    abort: Option<Arc<AtomicU64>>,
    /// The same, bumped by a seek too: the bytes of the old place are not wanted any more.
    asked: Option<Arc<AtomicU64>>,
}

impl RangeSource {
    /// Fetches the first chunk (this learns the size; the end of the file is asked for at the same
    /// time) and starts the read-ahead worker.
    pub fn open(
        fetcher: Arc<dyn RangeFetcher>,
        url: &str,
        config: SourceConfig,
    ) -> Result<(Self, SourceStatus), FetchError> {
        let first = config.first_chunk.max(1024) as u64;
        let shared = Arc::new(Shared {
            buf: Mutex::new(Buf {
                era: 1,
                tail_pending: (config.tail > 0).then(Instant::now),
                ahead: config.read_ahead,
                back: config.back_keep,
                ..Buf::default()
            }),
            cv: Condvar::new(),
            fetcher,
            url: url.to_string(),
            config,
        });
        if config.tail > 0 {
            let sh = Arc::clone(&shared);
            let spawned = std::thread::Builder::new()
                .name("swiftly-audio-tail".into())
                .spawn(move || run_tail(&sh));
            if spawned.is_err() {
                lock(&shared.buf).tail_pending = None;
            }
        }
        lock(&shared.buf).inflight.push((0, first));
        let head = with_retry(&config, true, &|| false, || {
            shared.fetcher.fetch(url, 0, first)
        });
        let mut st = lock(&shared.buf);
        st.inflight.retain(|r| *r != (0, first));
        let body = match head {
            Ok(body) => body,
            Err(e) => {
                st.closed = true;
                drop(st);
                shared.cv.notify_all();
                return Err(e);
            }
        };
        if body.total.is_some() {
            st.total = body.total;
        }
        if body.data.is_empty() && st.total.is_none() {
            st.total = Some(0);
        }
        st.deliver(0, body.data);
        drop(st);
        shared.cv.notify_all();
        // The first chunk is in: the worker goes on with the second.
        spawn_worker(&shared, 1, 1)?;
        let for_status = Arc::clone(&shared);
        let for_far = Arc::clone(&shared);
        let status = SourceStatus::new(move || lock(&for_status.buf).error).with_far(move |far| {
            let mut st = lock(&for_far.buf);
            if far {
                st.ahead = config.far_ahead.max(config.read_ahead);
                st.back = config.far_back.max(config.back_keep);
            } else {
                st.ahead = config.read_ahead;
            }
            drop(st);
            for_far.cv.notify_all();
        });
        Ok((
            Self {
                shared,
                abort: None,
                asked: None,
            },
            status,
        ))
    }

    /// Lets a bump of `abort` or `asked` cut short a read of the decoder thread that waits for bytes.
    #[must_use]
    pub(crate) fn with_abort(mut self, abort: Arc<AtomicU64>, asked: Arc<AtomicU64>) -> Self {
        self.abort = Some(abort);
        self.asked = Some(asked);
        self
    }

    /// How often load, stop and seek were asked for.
    fn commands(&self) -> [Option<u64>; 2] {
        [&self.abort, &self.asked].map(|a| a.as_ref().map(|a| a.load(Ordering::Acquire)))
    }
}

impl Drop for RangeSource {
    fn drop(&mut self) {
        lock(&self.shared.buf).closed = true;
        self.shared.cv.notify_all();
    }
}

fn spawn_worker(shared: &Arc<Shared>, era: u64, done: u32) -> Result<(), FetchError> {
    let sh = Arc::clone(shared);
    std::thread::Builder::new()
        .name("swiftly-audio-range".into())
        .spawn(move || run_worker(&sh, era, done))
        .map(|_| ())
        .map_err(|_| FetchError::permanent(FailKind::Other))
}

/// Asks until it works, for `config.attempts` tries. At the `start` of a song a server that cannot be
/// reached is given up as soon as the next try would begin after the patience of the config.
pub(crate) fn with_retry<R>(
    config: &SourceConfig,
    start: bool,
    cancelled: &dyn Fn() -> bool,
    ask: impl Fn() -> Result<R, FetchError>,
) -> Result<R, FetchError> {
    let began = Instant::now();
    let mut wait = config.backoff;
    let mut last = FetchError::network();
    for attempt in 0..config.attempts.max(1) {
        if attempt > 0 {
            let patience = match last.patience {
                Patience::Moment => config.start_patience,
                Patience::Short => config.drop_patience,
                Patience::Full => Duration::MAX,
            };
            if start && began.elapsed() + wait > patience {
                return Err(last);
            }
            std::thread::sleep(wait);
            wait = wait.saturating_mul(2).min(Duration::from_secs(5));
        }
        if cancelled() {
            return Err(last);
        }
        match ask() {
            Ok(answer) => return Ok(answer),
            Err(e) if !e.retry => return Err(e),
            Err(e) if e.kind == FailKind::Network && attempt >= ANSWERED_RETRIES => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The end of the file, fetched in parallel with the first chunk. A failure is not an error: the
/// probe then asks for the end itself.
fn run_tail(sh: &Shared) {
    let want = sh.config.tail as u64;
    let answer = sh.fetcher.fetch_suffix(&sh.url, want);
    let mut st = lock(&sh.buf);
    st.tail_pending = None;
    if let Ok(body) = answer
        && !st.closed
        && let Some(total) = body.total
        && total >= body.data.len() as u64
        && st.total.is_none_or(|t| t == total)
    {
        st.total = Some(total);
        let at = total - body.data.len() as u64;
        let covered = st.cur.start <= at && st.cur.end() >= total;
        if !covered {
            st.deliver(at, body.data);
        }
    }
    drop(st);
    sh.cv.notify_all();
}

fn run_worker(sh: &Shared, era: u64, done: u32) {
    let cfg = sh.config;
    let mut requests = done;
    // When the last round of tries failed, where the reader was then, and how many failed in a row.
    let mut failed: Option<(Instant, u64)> = None;
    let mut rounds = 0u32;
    // The window is full. The far one is filled up again only when a quarter of it is played: a phone's
    // radio sleeps in between, instead of waking for every single request.
    let mut full = false;
    loop {
        let (at, len) = {
            let mut st = lock(&sh.buf);
            loop {
                if st.closed || st.era != era {
                    return;
                }
                let at = st.cur.end();
                let ahead = at.saturating_sub(st.pos);
                let at_end = st.total.is_some_and(|t| at >= t);
                let tail_from = st
                    .total
                    .map_or(u64::MAX, |t| t.saturating_sub(cfg.tail as u64));
                // One request may hang while the server answers the others: after a moment the end is
                // asked for once more here, instead of holding the song for the whole stall time.
                let tail_comes =
                    at >= tail_from && st.tail_pending.is_some_and(|t| t.elapsed() < TAIL_PATIENCE);
                let busy = tail_comes || st.inflight.iter().any(|&(a, b)| at >= a && at < b);
                // A cursor that stands elsewhere (a look at the length moves it to the end of the
                // file) wants nothing from this window; its next seek wakes this.
                let elsewhere = !st.cur.reaches(st.pos);
                // The reader still has bytes: a song that stands in a pause does not ask a dead
                // server for ever, one that plays asks again every now and then. Its reads wake this.
                let near = cfg.read_ahead as u64;
                let rest = if ahead > near {
                    REST * (1 << rounds.saturating_sub(1).min(4))
                } else {
                    REST
                };
                let resting = ahead > 0
                    && failed.is_some_and(|(since, pos)| st.pos == pos || since.elapsed() < rest);
                let want = st.ahead as u64;
                if ahead >= want {
                    full = true;
                } else if want <= near || ahead < want / 4 * 3 {
                    full = false;
                }
                if st.error.is_none() && !at_end && !full && !busy && !resting && !elsewhere {
                    let len = if requests == 0 {
                        cfg.first_chunk
                    } else {
                        cfg.chunk
                    };
                    let len = len.max(1024) as u64;
                    st.inflight.push((at, at + len));
                    break (at, len);
                }
                st = if tail_comes {
                    let (st, _) = sh
                        .cv
                        .wait_timeout(st, Duration::from_millis(100))
                        .unwrap_or_else(PoisonError::into_inner);
                    st
                } else {
                    sh.cv.wait(st).unwrap_or_else(PoisonError::into_inner)
                };
            }
        };
        requests += 1;
        let cancelled = || {
            let st = lock(&sh.buf);
            st.closed || st.era != era
        };
        let result = with_retry(&cfg, false, &cancelled, || {
            sh.fetcher.fetch(&sh.url, at, len)
        });
        let mut st = lock(&sh.buf);
        st.inflight.retain(|r| *r != (at, at + len));
        if st.closed {
            return;
        }
        match result {
            Ok(body) => {
                failed = None;
                rounds = 0;
                if body.total.is_some() {
                    st.total = body.total;
                }
                if body.data.is_empty() && st.total.is_none() {
                    st.total = Some(at); // the file ends here
                }
                st.deliver(at, body.data);
            }
            // Only a reader that waits for these very bytes has lost the song.
            Err(e) if e.retry && st.pos < at => {
                failed = Some((Instant::now(), st.pos));
                rounds += 1;
            }
            Err(e) => {
                if st.era == era && st.cur.end() == at {
                    st.error = Some(e);
                }
            }
        }
        let current = st.era == era;
        drop(st);
        sh.cv.notify_all();
        if !current {
            return;
        }
    }
}

impl Read for RangeSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = lock(&self.shared.buf);
        let waiting_since = Instant::now();
        let commands = self.commands();
        let interruptible = self.abort.is_some() && DECODE_THREAD.with(Cell::get);
        loop {
            let pos = st.pos;
            if st.total.is_some_and(|t| pos >= t) {
                return Ok(0);
            }
            if !st.cur.reaches(pos) && st.locate(pos) {
                let era = st.era;
                if let Err(e) = spawn_worker(&self.shared, era, 0) {
                    st.error = Some(e);
                }
            }
            if pos >= st.cur.start && pos < st.cur.end() {
                let skip = (pos - st.cur.start) as usize;
                let n = out.len().min(st.cur.data.len() - skip);
                st.cur.data.copy_to(skip, &mut out[..n]);
                st.pos += n as u64;
                let behind = st.pos.saturating_sub(st.cur.start) as usize;
                if st.cur.reaches(st.pos) && behind > st.back {
                    let drop = behind - st.back;
                    st.cur.drop_front(drop);
                }
                drop(st);
                self.shared.cv.notify_all();
                return Ok(n);
            }
            if let Some(e) = st.error {
                return Err(io::Error::other(format!(
                    "range source failed: {:?}",
                    e.kind
                )));
            }
            if st.closed {
                return Err(io::Error::other("range source closed"));
            }
            if interruptible && self.commands() != commands {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "range source: another song or place was asked for",
                ));
            }
            if waiting_since.elapsed() > self.shared.config.stall {
                // Nothing came for the whole stall time: the server is gone. The next seek starts a
                // new request.
                st.error = Some(FetchError::slow());
                continue;
            }
            let (guard, _) = self
                .shared
                .cv
                .wait_timeout(st, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner);
            st = guard;
        }
    }
}

impl Seek for RangeSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let mut st = lock(&self.shared.buf);
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(d) => st.pos.checked_add_signed(d),
            SeekFrom::End(d) => st.total.and_then(|t| t.checked_add_signed(d)),
        };
        let Some(target) = target else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before the start or from the end of an unknown length",
            ));
        };
        st.pos = target;
        // Past the end (`End(0)` asks for the length): only the cursor moves, no window is touched.
        if st.total.is_some_and(|t| target >= t) {
            return Ok(target);
        }
        if st.locate(target) {
            let era = st.era;
            if let Err(e) = spawn_worker(&self.shared, era, 0) {
                st.error = Some(e);
            }
        }
        drop(st);
        self.shared.cv.notify_all();
        Ok(target)
    }
}

impl MediaSource for RangeSource {
    fn is_seekable(&self) -> bool {
        lock(&self.shared.buf).total.is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        lock(&self.shared.buf).total
    }
}

/// A request without an answer: nobody there, a line that broke, or only slow. A timeout may be a weak
/// mobile network, so it gets all its tries.
#[cfg(feature = "net")]
fn no_answer(error: &swiftly_net::ErrorKind) -> FetchError {
    use swiftly_net::{ErrorKind, url_error};
    match error {
        ErrorKind::Network { code } => match *code {
            url_error::NOT_CONNECTED_TO_INTERNET
            | url_error::CANNOT_CONNECT_TO_HOST
            | url_error::CANNOT_FIND_HOST
            | url_error::DNS_LOOKUP_FAILED => FetchError::unreachable(),
            // -1: closed without a word (reqwest has no name for it).
            url_error::NETWORK_CONNECTION_LOST | -1 => FetchError::dropped(),
            url_error::TIMED_OUT => FetchError::slow(),
            // Somebody answered, and will answer the same again.
            url_error::CANNOT_PARSE_RESPONSE | url_error::TOO_MANY_REDIRECTS => {
                FetchError::network()
            }
            // The other codes of the system (no mobile data, no roaming).
            _ => FetchError::dropped(),
        },
        // A handshake that broke on the way, or the sign-in page of a train's Wi-Fi: never the song.
        ErrorKind::Certificate(_) | ErrorKind::Transport(_) => FetchError::dropped(),
        _ => FetchError::network(),
    }
}

/// Range fetching through the core's HTTP transport. `handle` is the runtime the transport lives on;
/// the calling thread must not be one of its worker threads.
#[cfg(feature = "net")]
pub struct TransportFetcher<T> {
    transport: Arc<T>,
    handle: tokio::runtime::Handle,
    headers: Vec<(String, String)>,
}

#[cfg(feature = "net")]
impl<T: swiftly_net::HttpTransport + 'static> TransportFetcher<T> {
    pub fn new(
        transport: Arc<T>,
        handle: tokio::runtime::Handle,
        headers: Vec<(String, String)>,
    ) -> Self {
        Self {
            transport,
            handle,
            headers,
        }
    }
}

#[cfg(feature = "net")]
impl<T: swiftly_net::HttpTransport + 'static> RangeFetcher for TransportFetcher<T> {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        use swiftly_net::{HttpRequest, Method, Url};
        let parsed = Url::parse(url).map_err(|_| FetchError::permanent(FailKind::Other))?;
        let mut req = HttpRequest::new(Method::Get, parsed);
        for (n, v) in &self.headers {
            req.set_header(n, v);
        }
        req.set_header(
            "Range",
            &format!(
                "bytes={start}-{}",
                start.saturating_add(len).saturating_sub(1)
            ),
        );
        let resp = self
            .handle
            .block_on(self.transport.send(req))
            .map_err(|e| no_answer(&e))?;
        match resp.status {
            206 => {
                let total = resp
                    .header("Content-Range")
                    .and_then(|v| v.rsplit('/').next())
                    .and_then(|t| t.trim().parse::<u64>().ok());
                Ok(RangeBody {
                    data: resp.body,
                    total,
                })
            }
            200 => {
                // The server ignored the range: the whole file came back.
                let total = resp.body.len() as u64;
                let from = usize::try_from(start)
                    .unwrap_or(usize::MAX)
                    .min(resp.body.len());
                let to = from.saturating_add(len as usize).min(resp.body.len());
                Ok(RangeBody {
                    data: resp.body[from..to].to_vec(),
                    total: Some(total),
                })
            }
            416 => {
                let total = resp
                    .header("Content-Range")
                    .and_then(|v| v.rsplit('/').next())
                    .and_then(|t| t.trim().parse::<u64>().ok());
                Ok(RangeBody {
                    data: Vec::new(),
                    total,
                })
            }
            s => Err(FetchError::refused(s)),
        }
    }

    fn open_stream(&self, url: &str) -> Result<Box<dyn ByteStream>, FetchError> {
        use swiftly_net::{HttpRequest, Method, Url};
        let parsed = Url::parse(url).map_err(|_| FetchError::permanent(FailKind::Other))?;
        let mut req = HttpRequest::new(Method::Get, parsed);
        for (n, v) in &self.headers {
            req.set_header(n, v);
        }
        let stream = self
            .handle
            .block_on(self.transport.send_stream(req))
            .map_err(|e| no_answer(&e))?;
        match stream.status {
            200..=299 => Ok(Box::new(TransportStream {
                handle: self.handle.clone(),
                stream,
            })),
            s => Err(FetchError::refused(s)),
        }
    }

    fn fetch_suffix(&self, url: &str, len: u64) -> Result<RangeBody, FetchError> {
        use swiftly_net::{HttpRequest, Method, Url};
        let parsed = Url::parse(url).map_err(|_| FetchError::permanent(FailKind::Other))?;
        let mut req = HttpRequest::new(Method::Get, parsed);
        for (n, v) in &self.headers {
            req.set_header(n, v);
        }
        req.set_header("Range", &format!("bytes=-{len}"));
        let resp = self
            .handle
            .block_on(self.transport.send(req))
            .map_err(|e| no_answer(&e))?;
        match resp.status {
            206 => {
                // `bytes first-last/total`: a server that does not know suffix ranges answers
                // something else (the start of the file); only the real end is used.
                let range = resp.header("Content-Range").unwrap_or("");
                let total = range
                    .rsplit('/')
                    .next()
                    .and_then(|t| t.trim().parse::<u64>().ok());
                let last = range
                    .split('/')
                    .next()
                    .and_then(|r| r.rsplit('-').next())
                    .and_then(|l| l.trim().parse::<u64>().ok());
                match (total, last) {
                    (Some(t), Some(l)) if l + 1 == t => Ok(RangeBody {
                        data: resp.body,
                        total,
                    }),
                    _ => Err(FetchError::permanent(FailKind::Other)),
                }
            }
            // A server that ignores ranges: the end of the file is not worth the whole body.
            _ => Err(FetchError::permanent(FailKind::Other)),
        }
    }
}

/// The body of a streamed answer, read blocking on the calling thread (never a runtime thread).
#[cfg(feature = "net")]
struct TransportStream {
    handle: tokio::runtime::Handle,
    stream: swiftly_net::HttpStream,
}

#[cfg(feature = "net")]
impl ByteStream for TransportStream {
    fn next_chunk(&mut self, wait: Duration) -> Result<Chunk, FetchError> {
        // The timer is made inside the runtime's context (`block_on` enters it for the future only).
        let stream = &mut self.stream;
        let next = self
            .handle
            .block_on(async move { tokio::time::timeout(wait, stream.next_chunk()).await });
        next.map_or(Ok(Chunk::Pending), chunk)
    }
}

/// What the body delivered next.
#[cfg(feature = "net")]
fn chunk(next: Option<Result<Vec<u8>, swiftly_net::ErrorKind>>) -> Result<Chunk, FetchError> {
    match next {
        Some(Ok(data)) => Ok(Chunk::Data(data)),
        Some(Err(e)) => Err(no_answer(&e)),
        None => Ok(Chunk::End),
    }
}

/// Reads the bytes of a local file (`file://` addresses: a downloaded song). No network, no
/// round trip: the first chunk is a read from the disk.
pub struct FileFetcher;

impl FileFetcher {
    /// The path of a `file://` address (percent-escapes decoded).
    pub fn path_of(url: &str) -> Option<std::path::PathBuf> {
        let rest = url.strip_prefix("file://")?;
        let rest = rest.split(['?', '#']).next()?;
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        let bytes = rest.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%'
                && i + 2 < bytes.len()
                && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(b) = u8::from_str_radix(hex, 16)
            {
                out.push(b);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).ok().map(std::path::PathBuf::from)
    }

    fn read(url: &str, from: impl FnOnce(u64) -> u64, len: u64) -> Result<RangeBody, FetchError> {
        let path = Self::path_of(url).ok_or(FetchError::permanent(FailKind::Other))?;
        let not_found = |e: io::Error| {
            FetchError::permanent(if e.kind() == io::ErrorKind::NotFound {
                FailKind::NotFound
            } else {
                FailKind::Other
            })
        };
        let mut file = std::fs::File::open(path).map_err(not_found)?;
        let total = file.metadata().map_err(not_found)?.len();
        let start = from(total);
        file.seek(SeekFrom::Start(start)).map_err(not_found)?;
        let mut data = Vec::new();
        file.take(len).read_to_end(&mut data).map_err(not_found)?;
        Ok(RangeBody {
            data,
            total: Some(total),
        })
    }
}

impl RangeFetcher for FileFetcher {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        Self::read(url, |_| start, len)
    }
    fn fetch_suffix(&self, url: &str, len: u64) -> Result<RangeBody, FetchError> {
        Self::read(url, |total| total.saturating_sub(len), len)
    }
}

/// Sends `file://` addresses to the disk and everything else to the network fetcher.
pub struct SchemeFetcher {
    network: Arc<dyn RangeFetcher>,
}

impl SchemeFetcher {
    pub fn new(network: Arc<dyn RangeFetcher>) -> Self {
        Self { network }
    }
    fn local(url: &str) -> bool {
        url.starts_with("file://")
    }
}

impl RangeFetcher for SchemeFetcher {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        if Self::local(url) {
            FileFetcher.fetch(url, start, len)
        } else {
            self.network.fetch(url, start, len)
        }
    }
    fn fetch_suffix(&self, url: &str, len: u64) -> Result<RangeBody, FetchError> {
        if Self::local(url) {
            FileFetcher.fetch_suffix(url, len)
        } else {
            self.network.fetch_suffix(url, len)
        }
    }
    fn open_stream(&self, url: &str) -> Result<Box<dyn ByteStream>, FetchError> {
        if Self::local(url) {
            Err(FetchError::permanent(FailKind::Other))
        } else {
            self.network.open_stream(url)
        }
    }
}

#[cfg(all(test, feature = "net"))]
mod tests {
    use super::*;
    use swiftly_net::{ErrorKind, url_error};

    #[test]
    fn only_a_server_that_is_not_there_counts_as_unreachable() {
        let of = |code| no_answer(&ErrorKind::Network { code });
        for code in [
            url_error::NOT_CONNECTED_TO_INTERNET,
            url_error::CANNOT_CONNECT_TO_HOST,
            url_error::CANNOT_FIND_HOST,
            url_error::DNS_LOOKUP_FAILED,
        ] {
            assert_eq!(of(code), FetchError::unreachable(), "{code}");
        }
        for code in [url_error::NETWORK_CONNECTION_LOST, -1] {
            assert_eq!(of(code), FetchError::dropped(), "{code}");
        }
        assert_eq!(of(url_error::TIMED_OUT), FetchError::slow());
        assert_eq!(of(url_error::CANNOT_PARSE_RESPONSE), FetchError::network());
    }

    #[test]
    fn a_status_tells_a_server_that_is_away_from_one_that_cannot_give_this_song() {
        for away in [408, 429, 502, 503, 504] {
            assert_eq!(
                FetchError::refused(away).kind,
                FailKind::Unreachable,
                "{away}"
            );
        }
        for song in [500, 501, 505, 520] {
            assert_eq!(FetchError::refused(song).kind, FailKind::Network, "{song}");
        }
        assert_eq!(FetchError::refused(404).kind, FailKind::NotFound);
        assert_eq!(FetchError::refused(403).kind, FailKind::Other);
        // Mobile data switched off for the app (-1020), a handshake that broke.
        let broken = ErrorKind::Certificate(swiftly_net::CertificateReason::Otherwise);
        for error in [ErrorKind::Network { code: -1020 }, broken] {
            assert_eq!(no_answer(&error).kind, FailKind::Unreachable, "{error:?}");
        }
    }

    #[test]
    fn a_failure_of_the_server_itself_is_asked_for_twice_more_a_line_as_often_as_set() {
        let config = SourceConfig {
            backoff: Duration::from_millis(1),
            ..SourceConfig::default()
        };
        for (status, tries) in [(500, 3), (503, 5)] {
            let asked = Cell::new(0);
            let answer = with_retry(&config, true, &|| false, || {
                asked.set(asked.get() + 1);
                Err::<(), _>(FetchError::refused(status))
            });
            assert!(answer.is_err());
            assert_eq!(asked.get(), tries, "{status}");
        }
    }

    #[test]
    fn a_transcode_whose_line_breaks_says_that_the_server_is_gone() {
        assert!(matches!(chunk(Some(Ok(vec![1]))), Ok(Chunk::Data(_))));
        assert!(matches!(chunk(None), Ok(Chunk::End)));
        let lost = ErrorKind::Network {
            code: url_error::NETWORK_CONNECTION_LOST,
        };
        assert_eq!(
            chunk(Some(Err(lost))).expect_err("lost"),
            FetchError::dropped()
        );
    }
}
