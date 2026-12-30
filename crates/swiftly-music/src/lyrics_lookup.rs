//! **Where the lyrics of a song come from**, in this order:
//!
//! 1. The server of the account ([`MusicSource::lyrics`]): OpenSubsonic `getLyricsBySongId` when the
//!    server lists `songLyrics`, else `getLyrics`; Jellyfin `/Audio/{id}/Lyrics`.
//! 2. LrcLib ([`crate::lrclib`]), only when the server has none and `use_lrclib` is on. A server
//!    that has not answered after [`HEAD_START`] no longer holds LrcLib back: both run, the
//!    server's text wins when it comes within [`GRACE`] of LrcLib's.
//!
//! The answer is kept per track in the entity cache (`swiftly-cache`, kind [`KIND`]), so a song
//! that played once never asks again, also not after a restart. "No lyrics" is kept too, but only
//! for some minutes (a text that was just added must show up), and a "none" that was found without LrcLib is asked again once LrcLib is switched on. A
//! failure is never kept, and a text that is too old but the only one at hand (no network) still
//! shows.

use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::future::{Either, select};
use serde::{Deserialize, Serialize};
use swiftly_cache::{EntityCache, Scope, Ticket};
use swiftly_net::{ErrorKind, HttpTransport, Timer, url_error};

use crate::listcache::scope_of;
use crate::lrclib::{self, Found, LrcLibClient};
use crate::lyrics::Lyrics;
use crate::model::Track;
use crate::source::{MusicError, MusicSource};

/// The cache kind of the stored answers.
pub const KIND: &str = "music.lyrics";

/// Lyrics that were found stay this long (seconds): 30 days.
pub const FOUND_TTL_SECS: f64 = 30.0 * 86_400.0;

/// "No lyrics" stays this long (seconds): ten minutes, so a song that is repeated or skipped back to
/// does not ask every time, and a text that was added meanwhile shows on the next look.
pub const NONE_TTL_SECS: f64 = 600.0;

/// How long the server is asked alone before LrcLib starts beside it. A server on the same
/// network answers in a few milliseconds, so it never loses the song to LrcLib; a slow one does
/// not hold LrcLib back.
pub const HEAD_START: Duration = Duration::from_millis(600);

/// How long a text from LrcLib waits for the server, which is still busy, to deliver its own.
pub const GRACE: Duration = Duration::from_millis(400);

/// The longest the server's side (its extension list, `getLyricsBySongId`, `getLyrics`) may take.
pub const SERVER_LIMIT: Duration = Duration::from_secs(8);

/// The longest LrcLib's side (`get`, then `search`) may take.
pub const LRCLIB_LIMIT: Duration = Duration::from_secs(6);

/// Who delivered the lyrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LyricsOrigin {
    /// The account's server (Jellyfin, Navidrome, any OpenSubsonic server).
    Server,
    /// LrcLib.
    LrcLib,
}

/// Lyrics and where they came from.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundLyrics {
    /// The text.
    pub lyrics: Lyrics,
    /// The source.
    pub origin: LyricsOrigin,
}

/// The answer of [`LyricsLookup::find`].
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The lyrics, or `None` when there are none.
    pub found: Option<FoundLyrics>,
    /// `false` when LrcLib was wanted but could not be asked (no internet): the "none" is then
    /// only for now and must not be remembered.
    pub settled: bool,
}

/// What the cache keeps for one track.
#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    origin: LyricsOrigin,
    /// LrcLib was asked (and had nothing, when `lyrics` is `None`).
    lrclib_asked: bool,
    lyrics: Option<Lyrics>,
}

/// The lookup of an account's lyrics.
pub struct LyricsLookup<T: HttpTransport> {
    cache: EntityCache,
    lrclib: LrcLibClient<T>,
    /// The clock of the cache entries' age, seconds since 1970 (replaceable for tests).
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// The timer of the head start, the grace and the time limits (a fake one in tests).
    timer: Arc<dyn Timer>,
}

impl<T: HttpTransport> LyricsLookup<T> {
    /// A lookup over the entity cache and LrcLib's client; `timer` times the limits below.
    pub fn new(cache: EntityCache, lrclib: LrcLibClient<T>, timer: Arc<dyn Timer>) -> Self {
        Self {
            cache,
            lrclib,
            now: Arc::new(wall_clock),
            timer,
        }
    }

    /// As [`new`](Self::new) with another clock, the one of the cache's `CacheConfig` (tests).
    pub fn with_clock(mut self, now: Arc<dyn Fn() -> f64 + Send + Sync>) -> Self {
        self.now = now;
        self
    }

    /// **Finds the lyrics of `track`.**
    ///
    /// The server is asked first. LrcLib starts when the server says "none" or fails, and also
    /// when the server has not answered within [`HEAD_START`], so a slow server does not hold
    /// LrcLib back (a quick one is never bypassed: LrcLib is only told about songs the server
    /// has no text for). When LrcLib answers first with a text, the server gets [`GRACE`] more
    /// to deliver its own, which wins. Each side has its own time limit ([`SERVER_LIMIT`],
    /// [`LRCLIB_LIMIT`]).
    ///
    /// # Errors
    /// The server could not be asked (offline, server error, too slow) and LrcLib had nothing
    /// either.
    pub async fn find(
        &self,
        source: &dyn MusicSource,
        track: &Track,
        use_lrclib: bool,
    ) -> Result<Outcome, MusicError> {
        let scope = scope_of(&source.account());
        if let Some(cached) = self.cached(&scope, &track.id, use_lrclib, FOUND_TTL_SECS) {
            return Ok(cached);
        }
        match self.ask(source, track, use_lrclib, &scope).await {
            Err(error) => self
                .cached(&scope, &track.id, use_lrclib, f64::INFINITY)
                .filter(|old| old.found.is_some())
                .ok_or(error),
            answer => answer,
        }
    }

    /// [`find`](Self::find) without what the cache holds.
    async fn ask(
        &self,
        source: &dyn MusicSource,
        track: &Track,
        use_lrclib: bool,
        scope: &Scope,
    ) -> Result<Outcome, MusicError> {
        let ticket = self.cache.ticket(scope);
        let mut server = pin!(self.server_step(source, track));

        // Without LrcLib (setting off, or a track LrcLib cannot be asked about: no title yet),
        // the server alone decides.
        if !(use_lrclib && lrclib::can_ask(track)) {
            let from_server = server.await;
            return match from_server {
                Ok(Some(lyrics)) => Ok(self.keep_server(&ticket, &track.id, lyrics)),
                Ok(None) => {
                    self.store(&ticket, &track.id, None, false);
                    Ok(settled(None))
                }
                Err(e) => Err(e),
            };
        }

        // The quick path: the server answers within the head start.
        let from_server = {
            let head = pin!(self.timer.sleep(HEAD_START));
            match select(server.as_mut(), head).await {
                Either::Left((from_server, _)) => Some(from_server),
                Either::Right(((), _)) => None,
            }
        };
        if let Some(from_server) = from_server {
            if let Ok(Some(lyrics)) = from_server {
                return Ok(self.keep_server(&ticket, &track.id, lyrics));
            }
            let from_lrclib = self.lrclib_step(track).await;
            return self.settle(&ticket, &track.id, from_server, from_lrclib);
        }

        // The slow path: the server is still busy, LrcLib starts beside it.
        let mut lrclib = pin!(self.lrclib_step(track));
        match select(server.as_mut(), lrclib.as_mut()).await {
            Either::Left((from_server, _)) => {
                if let Ok(Some(lyrics)) = from_server {
                    return Ok(self.keep_server(&ticket, &track.id, lyrics));
                }
                let from_lrclib = lrclib.await;
                self.settle(&ticket, &track.id, from_server, from_lrclib)
            }
            Either::Right((from_lrclib, _)) => {
                if !matches!(from_lrclib, Ok(Found::Lyrics(_))) {
                    let from_server = server.await;
                    if let Ok(Some(lyrics)) = from_server {
                        return Ok(self.keep_server(&ticket, &track.id, lyrics));
                    }
                    return self.settle(&ticket, &track.id, from_server, from_lrclib);
                }
                // LrcLib has a text: the server may still bring its own, within the grace.
                let grace = pin!(self.timer.sleep(GRACE));
                let from_server = match select(server.as_mut(), grace).await {
                    Either::Left((from_server, _)) => from_server,
                    // Unknown: the stand-in is shown but not kept (see `settle`).
                    Either::Right(((), _)) => Err(timed_out()),
                };
                if let Ok(Some(lyrics)) = from_server {
                    return Ok(self.keep_server(&ticket, &track.id, lyrics));
                }
                self.settle(&ticket, &track.id, from_server, from_lrclib)
            }
        }
    }

    /// The server's side, with its time limit.
    async fn server_step(
        &self,
        source: &dyn MusicSource,
        track: &Track,
    ) -> Result<Option<Lyrics>, MusicError> {
        let ask = pin!(source.lyrics(track));
        let limit = pin!(self.timer.sleep(SERVER_LIMIT));
        match select(ask, limit).await {
            Either::Left((answer, _)) => answer,
            Either::Right(((), _)) => Err(timed_out()),
        }
    }

    /// LrcLib's side, with its time limit.
    async fn lrclib_step(&self, track: &Track) -> Result<Found, ErrorKind> {
        let ask = pin!(self.lrclib.find(track));
        let limit = pin!(self.timer.sleep(LRCLIB_LIMIT));
        match select(ask, limit).await {
            Either::Left((answer, _)) => answer,
            Either::Right(((), _)) => Err(url_error_timed_out()),
        }
    }

    /// The server had a text: keep it and answer.
    fn keep_server(&self, ticket: &Ticket, id: &str, lyrics: Lyrics) -> Outcome {
        let found = FoundLyrics {
            lyrics,
            origin: LyricsOrigin::Server,
        };
        self.store(ticket, id, Some(&found), false);
        settled(Some(found))
    }

    /// **Both sides have answered and the server has no text** (or failed): LrcLib decides.
    fn settle(
        &self,
        ticket: &Ticket,
        id: &str,
        from_server: Result<Option<Lyrics>, MusicError>,
        from_lrclib: Result<Found, ErrorKind>,
    ) -> Result<Outcome, MusicError> {
        match from_lrclib {
            Ok(Found::Lyrics(lyrics)) => {
                let found = FoundLyrics {
                    lyrics,
                    origin: LyricsOrigin::LrcLib,
                };
                // A server that failed may still have lyrics of its own: do not keep the stand-in.
                if from_server.is_ok() {
                    self.store(ticket, id, Some(&found), true);
                }
                Ok(settled(Some(found)))
            }
            Ok(Found::Instrumental | Found::Nothing) => match from_server {
                Ok(_) => {
                    self.store(ticket, id, None, true);
                    Ok(settled(None))
                }
                Err(e) => Err(e),
            },
            // LrcLib is only a bonus: the server answered, so the song is "without lyrics" for
            // now, and nobody has to press "retry" because the internet is down.
            Err(_) => match from_server {
                Ok(_) => Ok(Outcome {
                    found: None,
                    settled: false,
                }),
                Err(e) => Err(e),
            },
        }
    }

    /// `found_ttl`: how old a text may be, in seconds.
    fn cached(&self, scope: &Scope, id: &str, use_lrclib: bool, found_ttl: f64) -> Option<Outcome> {
        let hit = self.cache.get_entity(scope, KIND, id)?;
        let stored: Stored = serde_json::from_slice(&hit.data).ok()?;
        let age = (self.now)() - hit.fetched;
        // Text from LrcLib is not shown while the setting is off.
        if stored.origin == LyricsOrigin::LrcLib && !use_lrclib {
            return None;
        }
        match stored.lyrics {
            Some(lyrics) if age <= found_ttl => Some(Outcome {
                found: Some(FoundLyrics {
                    lyrics,
                    origin: stored.origin,
                }),
                settled: true,
            }),
            None if age <= NONE_TTL_SECS && (stored.lrclib_asked || !use_lrclib) => Some(Outcome {
                found: None,
                settled: true,
            }),
            _ => None,
        }
    }

    fn store(&self, ticket: &Ticket, id: &str, found: Option<&FoundLyrics>, lrclib_asked: bool) {
        let stored = Stored {
            origin: found.map_or(LyricsOrigin::Server, |f| f.origin),
            lrclib_asked,
            lyrics: found.map(|f| f.lyrics.clone()),
        };
        if let Ok(data) = serde_json::to_vec(&stored) {
            // A full disk or a dropped account only means: asked again next time.
            let _ = self
                .cache
                .put_entities(ticket, KIND, &[(id.to_owned(), data)]);
        }
    }
}

fn settled(found: Option<FoundLyrics>) -> Outcome {
    Outcome {
        found,
        settled: true,
    }
}

fn url_error_timed_out() -> ErrorKind {
    ErrorKind::Network {
        code: url_error::TIMED_OUT,
    }
}

fn timed_out() -> MusicError {
    MusicError::Net(url_error_timed_out())
}

fn wall_clock() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}
