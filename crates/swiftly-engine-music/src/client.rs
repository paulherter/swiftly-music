//! The calls.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, Method, Url};

use crate::error::EngineMusicError;
use crate::models::{
    AlbumPage, ArtistDiscography, CatalogSearch, EngineSystem, LibraryArtist, MusicRequest,
    NewReleases, RequestKind, RequestList, RequestState, Rights,
};

/// The prefix of every path, also of the `coverUrl`s the Engine sends.
const PREFIX: &str = "swiftly/v1/";

/// How long the question "is this an Engine" may take.
const PROBE_DEADLINE: Duration = Duration::from_secs(3);

/// The sizes the cover route knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSize {
    /// 250 pixels.
    Small,
    /// 500 pixels.
    Large,
}

impl CoverSize {
    /// The value of the `size` parameter.
    #[must_use]
    pub fn pixels(self) -> &'static str {
        match self {
            Self::Small => "250",
            Self::Large => "500",
        }
    }
}

/// A request to make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewRequest {
    /// What it asks for.
    pub kind: RequestKind,
    /// MusicBrainz id: artist, release group or recording.
    pub mbid: String,
    /// The title (of an artist: the name).
    pub title: String,
    /// The artist, for an album or a song.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
}

/// Which requests to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestFilter {
    /// Only the account's own.
    pub mine: bool,
    /// Only those in this state.
    pub state: Option<RequestState>,
    /// At most this many; `None` leaves it to the server.
    pub limit: Option<u32>,
}

/// The Engine of one signed-in account.
pub struct EngineMusic<T> {
    transport: T,
    base: Url,
    token: String,
}

/// `Debug` never shows the token.
impl<T> std::fmt::Debug for EngineMusic<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMusic").finish_non_exhaustive()
    }
}

impl<T: HttpTransport> EngineMusic<T> {
    /// The calls to `server` with the account's `token`; `None` when `server` is no address.
    pub fn new(transport: T, server: &str, token: &str) -> Option<Self> {
        let mut base = Url::parse(server).ok()?;
        base.set_query(None);
        base.set_fragment(None);
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Some(Self {
            transport,
            base: base.join(PREFIX).ok()?,
            token: token.to_owned(),
        })
    }

    // ---- addresses

    /// The `Authorization` value every call and every picture needs.
    pub fn authorization(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// The address every call and every picture stands below (`https://host/swiftly/v1/`): the only
    /// place the account's token may be sent to.
    pub fn base(&self) -> &Url {
        &self.base
    }

    /// An address below `/swiftly/v1`, each segment escaped.
    fn address(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }

    /// The address of a path the Engine sent (`coverUrl`). Only paths of the Engine's own interface
    /// are taken, so the token never travels to another host.
    pub fn picture(&self, path: &str) -> Option<Url> {
        let rest = path.trim_start_matches('/').strip_prefix(PREFIX)?;
        let url = self.base.join(&format!("./{rest}")).ok()?;
        (url.origin() == self.base.origin() && url.path().starts_with(self.base.path()))
            .then_some(url)
    }

    /// The cover of a release group.
    pub fn cover(&self, release_group: &str, size: CoverSize) -> Url {
        let mut url = self.address(&["music", "cover", "release-group", release_group]);
        url.query_pairs_mut().append_pair("size", size.pixels());
        url
    }

    /// The picture of an artist outside the library (the server answers 204 when there is none).
    pub fn artist_picture(&self, artist: &str) -> Url {
        self.address(&["music", "artist-picture", artist])
    }

    /// The picture of an item of the library, without a size.
    pub fn item_picture(&self, item_id: &str, tag: &str) -> Url {
        let mut url = self.address(&["images", item_id, "primary"]);
        if !tag.is_empty() {
            url.query_pairs_mut().append_pair("tag", tag);
        }
        url
    }

    // ---- sending

    async fn send(
        &self,
        method: Method,
        url: Url,
        body: Option<Vec<u8>>,
    ) -> Result<HttpResponse, EngineMusicError> {
        let mut request = HttpRequest::new(method, url);
        request.set_header("Accept", "application/json");
        request.set_header("Authorization", &self.authorization());
        if body.is_some() {
            request.set_header("Content-Type", "application/json");
        }
        request.body = body;
        // A redirect that turned a request into a GET would look like a success.
        request.keep_method = method != Method::Get;
        let response = self
            .transport
            .send(request)
            .await
            // A refusal at the end of a way over another server is not this server's.
            .and_then(|r| r.of_server(method, &[401, 403, 404]))
            .map_err(EngineMusicError::Unavailable)?;
        if !response.is_success() {
            return Err(EngineMusicError::of_answer(&response));
        }
        no_login_page(&response)?;
        Ok(response)
    }

    async fn get<D: DeserializeOwned>(&self, url: Url) -> Result<D, EngineMusicError> {
        decode(&self.send(Method::Get, url, None).await?)
    }

    // ---- what the server and the account can do

    /// `GET /system`, with a short deadline. A server that is no Engine answers with an error or with
    /// something [`EngineSystem::is_engine`] says no to.
    ///
    /// # Errors
    /// [`EngineMusicError::NotFound`] and friends from a server that knows no such route,
    /// [`EngineMusicError::Unavailable`] when nothing answered.
    pub async fn system(&self) -> Result<EngineSystem, EngineMusicError> {
        let mut request = HttpRequest::new(Method::Get, self.address(&["system"]));
        request.set_header("Accept", "application/json");
        request.timeout = Some(PROBE_DEADLINE);
        let response = self
            .transport
            .send(request)
            .await
            .map_err(EngineMusicError::Unavailable)?;
        if !response.is_success() {
            return Err(EngineMusicError::of_answer(&response));
        }
        decode(&response)
    }

    /// `GET /music/requests/rights`.
    ///
    /// # Errors
    /// [`EngineMusicError::NotFound`]: no music requests on this server.
    pub async fn rights(&self) -> Result<Rights, EngineMusicError> {
        self.get(self.address(&["music", "requests", "rights"]))
            .await
    }

    // ---- the catalogue

    /// `GET /music-requests/search` for artists, albums and songs. The Engine wants 2 to 100
    /// characters.
    ///
    /// # Errors
    /// [`EngineMusicError::RateLimited`] and [`EngineMusicError::CatalogDown`] besides the usual.
    pub async fn search(&self, term: &str) -> Result<CatalogSearch, EngineMusicError> {
        let mut url = self.address(&["music-requests", "search"]);
        url.query_pairs_mut()
            .append_pair("q", term)
            .append_pair("kinds", "artist,album,track");
        self.get(url).await
    }

    /// `GET /music-requests/artists/{mbid}`.
    ///
    /// # Errors
    /// As [`EngineMusic::search`].
    pub async fn artist(&self, mbid: &str) -> Result<ArtistDiscography, EngineMusicError> {
        self.get(self.address(&["music-requests", "artists", mbid]))
            .await
    }

    /// `GET /music-requests/albums/{mbid}`.
    ///
    /// # Errors
    /// As [`EngineMusic::search`].
    pub async fn album(&self, mbid: &str) -> Result<AlbumPage, EngineMusicError> {
        self.get(self.address(&["music-requests", "albums", mbid]))
            .await
    }

    /// `GET /music/discover/new-releases` (`days` 7 to 365, `limit` 1 to 50).
    ///
    /// # Errors
    /// The usual.
    pub async fn new_releases(
        &self,
        days: u32,
        limit: u32,
    ) -> Result<NewReleases, EngineMusicError> {
        let mut url = self.address(&["music", "discover", "new-releases"]);
        url.query_pairs_mut()
            .append_pair("days", &days.to_string())
            .append_pair("limit", &limit.to_string());
        self.get(url).await
    }

    /// `GET /music/artists/{id}` of an artist the library holds.
    ///
    /// # Errors
    /// The usual.
    pub async fn library_artist(&self, id: &str) -> Result<LibraryArtist, EngineMusicError> {
        self.get(self.address(&["music", "artists", id])).await
    }

    // ---- requests

    /// `POST /music/requests`. `Ok(None)` when the server took it but sent no request back.
    ///
    /// # Errors
    /// [`EngineMusicError::NotFound`]: somebody else asked for it already.
    /// [`EngineMusicError::RateLimited`]: the quota is used up.
    pub async fn request(
        &self,
        new: &NewRequest,
    ) -> Result<Option<MusicRequest>, EngineMusicError> {
        let body =
            serde_json::to_vec(new).map_err(|e| EngineMusicError::Decoding(e.to_string()))?;
        let response = self
            .send(
                Method::Post,
                self.address(&["music", "requests"]),
                Some(body),
            )
            .await?;
        if response.body.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        // Something that is no JSON at all did not come from the Engine: nothing was asked for.
        serde_json::from_slice::<serde::de::IgnoredAny>(&response.body)
            .map_err(|e| EngineMusicError::Decoding(e.to_string()))?;
        Ok(serde_json::from_slice(&response.body).ok())
    }

    /// `GET /music/requests`, newest first.
    ///
    /// # Errors
    /// The usual.
    pub async fn requests(
        &self,
        filter: RequestFilter,
    ) -> Result<Vec<MusicRequest>, EngineMusicError> {
        let mut url = self.address(&["music", "requests"]);
        {
            let mut query = url.query_pairs_mut();
            if filter.mine {
                query.append_pair("mine", "true");
            }
            if let Some(state) = filter.state {
                query.append_pair("state", wire(state));
            }
            if let Some(limit) = filter.limit {
                query.append_pair("limit", &limit.to_string());
            }
        }
        if url.query() == Some("") {
            url.set_query(None);
        }
        Ok(self.get::<RequestList>(url).await?.requests)
    }

    /// `GET /music/requests/{id}`.
    ///
    /// # Errors
    /// The usual.
    pub async fn request_by_id(&self, id: &str) -> Result<MusicRequest, EngineMusicError> {
        self.get(self.address(&["music", "requests", id])).await
    }

    /// `DELETE /music/requests/{id}`: takes a request back.
    ///
    /// # Errors
    /// [`EngineMusicError::Forbidden`] once it is no longer pending.
    pub async fn withdraw(&self, id: &str) -> Result<(), EngineMusicError> {
        self.send(
            Method::Delete,
            self.address(&["music", "requests", id]),
            None,
        )
        .await
        .map(|_| ())
    }

    /// `POST /music/requests/{id}/approve`, for managers.
    ///
    /// # Errors
    /// [`EngineMusicError::Invalid`] when it is no longer pending.
    pub async fn approve(&self, id: &str) -> Result<(), EngineMusicError> {
        self.send(
            Method::Post,
            self.address(&["music", "requests", id, "approve"]),
            Some(b"{}".to_vec()),
        )
        .await
        .map(|_| ())
    }

    /// `POST /music/requests/{id}/decline`, for managers.
    ///
    /// # Errors
    /// [`EngineMusicError::Invalid`] when it is no longer pending.
    pub async fn decline(&self, id: &str, reason: Option<&str>) -> Result<(), EngineMusicError> {
        let body = match reason.map(str::trim).filter(|r| !r.is_empty()) {
            Some(reason) => serde_json::json!({ "reason": reason }),
            None => serde_json::json!({}),
        };
        self.send(
            Method::Post,
            self.address(&["music", "requests", id, "decline"]),
            Some(body.to_string().into_bytes()),
        )
        .await
        .map(|_| ())
    }
}

/// The wire text of a state.
fn wire(state: RequestState) -> &'static str {
    match state {
        RequestState::Pending => "pending",
        RequestState::Approved => "approved",
        RequestState::Processing => "processing",
        RequestState::PartiallyAvailable => "partially_available",
        RequestState::Available => "available",
        RequestState::Declined => "declined",
        RequestState::Failed => "failed",
    }
}

/// A gateway in front of the server that answers with its own page: no answer of the Engine, whatever
/// the status says.
fn no_login_page(response: &HttpResponse) -> Result<(), EngineMusicError> {
    if response.is_login_page() {
        return Err(EngineMusicError::Unavailable(ErrorKind::Http {
            status: response.status,
            body: None,
        }));
    }
    Ok(())
}

fn decode<D: DeserializeOwned>(response: &HttpResponse) -> Result<D, EngineMusicError> {
    no_login_page(response)?;
    serde_json::from_slice(&response.body).map_err(|e| EngineMusicError::Decoding(e.to_string()))
}
