//! **LrcLib** (<https://lrclib.net>): a free, open database of synced and plain lyrics.
//!
//! The last source of the lyrics chain, asked only when the server has none and the setting
//! "Songtexte aus dem Netz (LrcLib)" is on. The call carries the artist, the title, the album and
//! the duration; when that exact match finds nothing, a search by title and artist is the
//! fallback, and the best hit wins (duration within a few seconds, the artist matching, synced
//! before plain).
//!
//! LrcLib asks every client to name itself in the `User-Agent` (`App vX.Y (url)`).

use serde::Deserialize;
use swiftly_net::{ErrorKind, HttpRequest, HttpTransport, Method, Url};

use crate::lyrics::Lyrics;
use crate::model::Track;

/// The service.
pub const BASE: &str = "https://lrclib.net/api";

/// How far a hit's length may be from the song's (seconds): LrcLib's own `get` allows 2.
pub const DURATION_SLACK_SECS: f64 = 3.0;

/// The longest one call to LrcLib may take. Measured 40 to 190 ms; a service that needs longer
/// than this is down for the moment, and the song's text is not worth a wait.
pub const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);

/// One answer of LrcLib, `get` or an element of `search`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// The title as LrcLib has it.
    #[serde(default)]
    pub track_name: Option<String>,
    /// The artist.
    #[serde(default)]
    pub artist_name: Option<String>,
    /// Seconds.
    #[serde(default)]
    pub duration: Option<f64>,
    /// A song without words.
    #[serde(default)]
    pub instrumental: bool,
    /// Text without times.
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    /// An `.lrc` text.
    #[serde(default)]
    pub synced_lyrics: Option<String>,
}

impl Hit {
    fn synced(&self) -> Option<&str> {
        self.synced_lyrics
            .as_deref()
            .filter(|t| !t.trim().is_empty())
    }

    fn plain(&self) -> Option<&str> {
        self.plain_lyrics
            .as_deref()
            .filter(|t| !t.trim().is_empty())
    }

    /// The lyrics of this hit: the synced text when there is one, else the plain one.
    pub fn lyrics(&self) -> Option<Lyrics> {
        let text = self.synced().or_else(|| self.plain())?;
        let lyrics = Lyrics::parse_lrc(text);
        // A "synced" text that carries no time mark is plain; an empty one is nothing.
        (!lyrics.is_empty()).then_some(lyrics)
    }
}

/// What a lookup found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// A text.
    Lyrics(Lyrics),
    /// LrcLib knows the song and says it has no words.
    Instrumental,
    /// Nothing.
    Nothing,
}

/// The client. The transport is the app's own; nothing here keeps a connection.
pub struct LrcLibClient<T: HttpTransport> {
    transport: T,
    base: String,
    user_agent: String,
}

impl<T: HttpTransport> LrcLibClient<T> {
    /// A client; `app_version` goes into the `User-Agent` (`Swiftly Music v1.0 (https://swiftlyplayer.com)`).
    pub fn new(transport: T, app_version: &str) -> Self {
        Self::with_base(transport, BASE, app_version)
    }

    /// As [`new`](Self::new) for another address (tests).
    pub fn with_base(transport: T, base: &str, app_version: &str) -> Self {
        let version = if app_version.is_empty() {
            "0"
        } else {
            app_version
        };
        Self {
            transport,
            base: base.trim_end_matches('/').to_owned(),
            user_agent: format!("Swiftly Music v{version} (https://swiftlyplayer.com)"),
        }
    }

    /// The `User-Agent` this client sends.
    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    /// **Looks the song up**: the exact match first (when the song has an album and a length), the
    /// search second. An error means LrcLib could not be asked, not that there is no text.
    ///
    /// # Errors
    /// The transport failed or LrcLib answered with a server error or something unreadable.
    pub async fn find(&self, track: &Track) -> Result<Found, ErrorKind> {
        let title = track.title.trim();
        let artist = primary_artist(track);
        if title.is_empty() || artist.is_empty() {
            return Ok(Found::Nothing);
        }
        let album = track.album.as_deref().map(str::trim).unwrap_or_default();
        if !album.is_empty()
            && let Some(duration) = track.duration_secs.filter(|d| *d >= 1.0)
        {
            let duration = format!("{}", duration.round() as u64);
            let query = [
                ("artist_name", artist),
                ("track_name", title),
                ("album_name", album),
                ("duration", duration.as_str()),
            ];
            if let Some(body) = self.get("get", &query).await? {
                let hit: Hit = serde_json::from_slice(&body).map_err(|_| decode_error())?;
                if hit.instrumental {
                    return Ok(Found::Instrumental);
                }
                if let Some(lyrics) = hit.lyrics() {
                    return Ok(Found::Lyrics(lyrics));
                }
            }
        }
        let query = [("artist_name", artist), ("track_name", title)];
        let Some(body) = self.get("search", &query).await? else {
            return Ok(Found::Nothing);
        };
        let hits: Vec<Hit> = serde_json::from_slice(&body).map_err(|_| decode_error())?;
        Ok(pick(&hits, track))
    }

    /// A GET; `None` for a 404.
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Vec<u8>>, ErrorKind> {
        let mut url = Url::parse(&format!("{}/{path}", self.base)).map_err(|_| decode_error())?;
        url.query_pairs_mut().extend_pairs(query);
        let mut request = HttpRequest::new(Method::Get, url);
        request.set_header("User-Agent", &self.user_agent);
        request.set_header("Accept", "application/json");
        request.timeout = Some(REQUEST_TIMEOUT);
        let answer = self.transport.send(request).await?;
        match answer.status {
            200..=299 => Ok(Some(answer.body)),
            404 => Ok(None),
            status => Err(ErrorKind::Http { status, body: None }),
        }
    }
}

fn decode_error() -> ErrorKind {
    ErrorKind::Decoding("LrcLib answer".to_owned())
}

/// Whether LrcLib can be asked about `track` at all: it needs a title and an artist. A track
/// that is only an id (not yet known to the player) cannot, and "nothing found" for it would say
/// nothing about the song.
pub fn can_ask(track: &Track) -> bool {
    !track.title.trim().is_empty() && !primary_artist(track).is_empty()
}

/// The artist LrcLib knows the song by: the first of the artists, else the artist line.
fn primary_artist(track: &Track) -> &str {
    track
        .artists
        .iter()
        .map(|a| a.trim())
        .find(|a| !a.is_empty())
        .or(track.artist.as_deref().map(str::trim))
        .unwrap_or_default()
}

/// Letters and digits only, lower case: "Beyoncé & Jay-Z" and "beyoncé jay z" compare equal.
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// **The best of the search hits**, or nothing. A hit counts when its length is within
/// [`DURATION_SLACK_SECS`] of the song's (a song of unknown length accepts any), when it has a
/// text or says it is instrumental. The better one has the matching artist, then a synced text,
/// then the nearer length.
pub fn pick(hits: &[Hit], track: &Track) -> Found {
    let want_artist = fold(primary_artist(track));
    let want_title = fold(&track.title);
    let best = hits
        .iter()
        .filter(|h| {
            let near = match (h.duration, track.duration_secs) {
                (Some(a), Some(b)) => (a - b).abs() <= DURATION_SLACK_SECS,
                _ => true,
            };
            near && (h.instrumental || h.synced().is_some() || h.plain().is_some())
        })
        .max_by_key(|h| rank(h, track, &want_artist, &want_title));
    let Some(best) = best else {
        return Found::Nothing;
    };
    if best.instrumental && best.lyrics().is_none() {
        return Found::Instrumental;
    }
    best.lyrics().map_or(Found::Nothing, Found::Lyrics)
}

/// What makes a hit better, most important first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    title: bool,
    artist: bool,
    synced: bool,
    /// Negated distance in milliseconds, so that nearer is larger.
    nearness: i64,
}

fn rank(hit: &Hit, track: &Track, want_artist: &str, want_title: &str) -> Rank {
    let same = |have: &Option<String>, want: &str| {
        !want.is_empty() && have.as_deref().is_some_and(|h| fold(h) == want)
    };
    let distance = match (hit.duration, track.duration_secs) {
        (Some(a), Some(b)) => ((a - b).abs() * 1000.0).round() as i64,
        _ => 0,
    };
    Rank {
        title: same(&hit.track_name, want_title),
        artist: same(&hit.artist_name, want_artist),
        synced: hit.synced().is_some(),
        nearness: -distance,
    }
}
