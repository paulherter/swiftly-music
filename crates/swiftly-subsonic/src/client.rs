//! The client for one Subsonic server (`SubsonicClient.swift`).

use std::sync::{Mutex, MutexGuard, PoisonError};

use swiftly_net::{HttpRequest, HttpTransport, Method, ServerMove, Url};

use crate::address::{self, Param, param};
use crate::auth::{AuthMode, Credentials, auth_params, new_salt};
use crate::envelope::{self, Shape};
use crate::error::SubsonicError;
use crate::models::{Extension, ServerInfo, has_extension};

/// The endpoints that know `musicFolderId`: lists and search, not the pages of single albums or
/// artists.
const FOLDER_ENDPOINTS: &[&str] = &[
    "getAlbumList2",
    "getRandomSongs",
    "getArtists",
    "getIndexes",
    "search3",
    "getStarred2",
    "getSongsByGenre",
];

struct State {
    mode: AuthMode,
    music_folder: Option<String>,
}

/// Talks to one Subsonic server. Cheap to share by reference; the one mutable state sits behind
/// a lock that is never held across an await.
///
/// **One salt per session, not per request.** The specification recommends a new salt for every
/// request, but then every cover address would differ at every drawing and no image cache would
/// ever hit. The server only checks that `md5(password + s)` matches `t`; that holds for a
/// repeated salt just as well.
pub struct SubsonicClient<T: HttpTransport> {
    pub(crate) transport: T,
    pub(crate) credentials: Credentials,
    pub(crate) salt: String,
    state: Mutex<State>,
}

impl<T: HttpTransport> std::fmt::Debug for SubsonicClient<T> {
    /// No password, token, salt or API key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubsonicClient")
            .field("credentials", &self.credentials)
            .field("mode", &self.mode())
            .finish_non_exhaustive()
    }
}

impl<T: HttpTransport> SubsonicClient<T> {
    /// A client that signs in the way stored in `credentials.mode`. For a first sign-in that
    /// finds the way, use [`connect`](Self::connect).
    pub fn new(transport: T, credentials: Credentials) -> Self {
        let mode = credentials.mode;
        Self {
            transport,
            credentials,
            salt: new_salt(),
            state: Mutex::new(State {
                mode,
                music_folder: None,
            }),
        }
    }

    /// Replaces the session salt (tests need a known one).
    #[must_use]
    pub fn with_salt(mut self, salt: &str) -> Self {
        self.salt = salt.to_owned();
        self
    }

    /// The transport (tests read what a mock recorded).
    pub fn transport(&self) -> &T {
        &self.transport
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The way of signing in that applies now: after a fallback to the password (code 41) another
    /// one than at creation.
    pub fn mode(&self) -> AuthMode {
        self.state().mode
    }

    fn set_mode(&self, mode: AuthMode) {
        self.state().mode = mode;
    }

    /// The credentials with the way that applies now, to store.
    pub fn current_credentials(&self) -> Credentials {
        let mut credentials = self.credentials.clone();
        credentials.mode = self.mode();
        credentials
    }

    /// **Only one library** (Feishin's choice per server): when set, all lists and the search
    /// carry `musicFolderId`; `None` means all.
    pub fn music_folder(&self) -> Option<String> {
        self.state().music_folder.clone()
    }

    /// Sets or clears the library, see [`music_folder`](Self::music_folder).
    pub fn set_music_folder(&self, folder: Option<String>) {
        self.state().music_folder = folder;
    }

    // ---- signing in and detecting ----------------------------------------------------------

    /// **Signs in and finds the way.**
    ///
    /// With an API key and a server that lists `apiKeyAuthentication`, the key is used. Otherwise
    /// first with the token; if the server refuses that (41 or 42), with the password. Code 40
    /// means user or password are wrong: no second try, it would only send the password once more.
    ///
    /// # Errors
    /// What the sign-in `ping` raises.
    pub async fn connect(
        transport: T,
        credentials: Credentials,
    ) -> Result<(Self, ServerInfo), SubsonicError> {
        let client = Self::new(transport, credentials.with_mode(AuthMode::Token));
        let info = client.sign_in().await?;
        Ok((client, info))
    }

    /// The sign-in of [`connect`](Self::connect) on an existing client.
    ///
    /// # Errors
    /// What the sign-in `ping` raises; [`SubsonicError::ApiKeyUnsupported`] if only an API key was
    /// given and the server does not support it.
    pub async fn sign_in(&self) -> Result<ServerInfo, SubsonicError> {
        if self.credentials.api_key.is_some() {
            let listed = match self
                .request("getOpenSubsonicExtensions", &[], None, &EXTENSIONS)
                .await
            {
                Ok((_, list)) => has_extension(&list, Extension::API_KEY_AUTHENTICATION),
                Err(e @ SubsonicError::Transport(_)) => return Err(e),
                Err(_) => false,
            };
            if listed {
                self.set_mode(AuthMode::ApiKey);
                return self.ping_once(AuthMode::ApiKey).await;
            }
            if self.credentials.password.expose().is_empty() {
                return Err(SubsonicError::ApiKeyUnsupported);
            }
        }
        self.set_mode(AuthMode::Token);
        match self.ping_once(AuthMode::Token).await {
            Err(e) if e.requires_password() => {
                self.set_mode(AuthMode::Password);
                self.ping_once(AuthMode::Password).await
            }
            other => other,
        }
    }

    async fn ping_once(&self, mode: AuthMode) -> Result<ServerInfo, SubsonicError> {
        let shape: Shape<()> = Shape {
            key: None,
            read: |_| Some(()),
        };
        self.request("ping", &[], Some(mode), &shape)
            .await
            .map(|(info, ())| info)
    }

    /// **Does a Subsonic server run at this address?**
    ///
    /// Asks `ping` without signing in. A Subsonic server answers that with an error (10 or 40),
    /// but inside the envelope `subsonic-response`, and that gives it away. A web page, a Jellyfin
    /// or a proxy does not do that.
    ///
    /// # Errors
    /// [`SubsonicError::NotSubsonic`] and the other reading errors; [`SubsonicError::Address`]
    /// for an unusable address.
    pub async fn detect(transport: &T, server: &str) -> Result<ServerInfo, SubsonicError> {
        Self::detect_moved(transport, server)
            .await
            .map(|(info, _)| info)
    }

    /// Like [`Self::detect`], with the address the server has moved to (`None`: it answers where it was asked).
    ///
    /// # Errors
    /// As [`Self::detect`].
    pub async fn detect_moved(
        transport: &T,
        server: &str,
    ) -> Result<(ServerInfo, Option<ServerMove>), SubsonicError> {
        let server = Url::parse(server).map_err(|_| SubsonicError::Address)?;
        if !matches!(server.scheme(), "http" | "https") || server.host_str().is_none() {
            return Err(SubsonicError::Address);
        }
        let url =
            address::build(&server, "ping", &public_params()).ok_or(SubsonicError::Address)?;
        let response = transport.send(accept_json(url.clone())).await?;
        // An error inside the envelope is the answer we expect: it still names the server.
        let info = envelope::open(&response.body, response.status)?.info;
        let moved = response
            .url
            .as_ref()
            .and_then(|at| ServerMove::of_answer(&server, &url, at));
        Ok((info, moved))
    }

    // ---- addresses --------------------------------------------------------------------------

    /// The address for an endpoint with the sign-in of `mode` (`None`: none), the way the Swift
    /// `adresse(_:_:weise:json:)` builds it: sign-in, `f=json`, the call's values, then the library.
    pub(crate) fn url_for(
        &self,
        endpoint: &str,
        params: &[Param],
        mode: Option<AuthMode>,
        json: bool,
    ) -> Result<Url, SubsonicError> {
        let mut all = match mode {
            Some(mode) => auth_params(&self.credentials, mode, &self.salt),
            None => public_params_without_format(),
        };
        if json {
            all.push(param("f", "json"));
        }
        all.extend(params.iter().cloned());
        if let Some(folder) = self.music_folder()
            && FOLDER_ENDPOINTS.contains(&endpoint)
            && !params.iter().any(|(n, _)| n == "musicFolderId")
        {
            all.push(param("musicFolderId", folder));
        }
        address::build(&self.credentials.server, endpoint, &all).ok_or(SubsonicError::Address)
    }

    // ---- requests ---------------------------------------------------------------------------

    /// One call with the fallback: if the server answers 41 or 42 while the token is in use, the
    /// password applies from now on and the call is repeated once.
    pub(crate) async fn call<R: Default>(
        &self,
        endpoint: &str,
        params: &[Param],
        shape: &Shape<R>,
    ) -> Result<R, SubsonicError> {
        self.call_with_info(endpoint, params, shape)
            .await
            .map(|(_, value)| value)
    }

    /// Like [`call`](Self::call), with what the answer's head says about the server.
    pub(crate) async fn call_with_info<R: Default>(
        &self,
        endpoint: &str,
        params: &[Param],
        shape: &Shape<R>,
    ) -> Result<(ServerInfo, R), SubsonicError> {
        let mode = self.mode();
        match self.request(endpoint, params, Some(mode), shape).await {
            Err(e) if e.requires_password() && mode == AuthMode::Token => {
                self.set_mode(AuthMode::Password);
                self.request(endpoint, params, Some(AuthMode::Password), shape)
                    .await
            }
            other => other,
        }
    }

    /// **A call whose values may be too long for an address** (the whole order of a large playlist: a proxy in front of
    /// the server refuses an address of more than a few thousand characters). A server that takes forms gets them in the
    /// body; the sign-in stays in the address as always, so a redirect cannot carry it on in the body.
    pub(crate) async fn call_long<R: Default>(
        &self,
        endpoint: &str,
        params: &[Param],
        shape: &Shape<R>,
    ) -> Result<R, SubsonicError> {
        let length: usize = params.iter().map(|(n, v)| n.len() + v.len() + 2).sum();
        if length <= LONGEST_VALUES
            || !has_extension(&self.extensions().await?, Extension::FORM_POST)
        {
            return self.call(endpoint, params, shape).await;
        }
        let mode = self.mode();
        match self.post_form(endpoint, params, mode, shape).await {
            Err(e) if e.requires_password() && mode == AuthMode::Token => {
                self.set_mode(AuthMode::Password);
                self.post_form(endpoint, params, AuthMode::Password, shape)
                    .await
            }
            other => other,
        }
    }

    async fn post_form<R: Default>(
        &self,
        endpoint: &str,
        params: &[Param],
        mode: AuthMode,
        shape: &Shape<R>,
    ) -> Result<R, SubsonicError> {
        let mut request = accept_json(self.url_for(endpoint, &[], Some(mode), true)?);
        request.method = Method::Post;
        request.set_header("Content-Type", "application/x-www-form-urlencoded");
        request.body = Some(address::query(params).into_bytes());
        request.keep_method = true;
        let response = self
            .transport
            .send(request)
            .await?
            .of_server(Method::Post, &[])?;
        envelope::read_response(&response.body, response.status, shape).map(|(_, value)| value)
    }

    /// One request without fallback. A network failure comes back as the core's `ErrorKind`,
    /// which never holds the address (it carries the sign-in).
    pub(crate) async fn request<R: Default>(
        &self,
        endpoint: &str,
        params: &[Param],
        mode: Option<AuthMode>,
        shape: &Shape<R>,
    ) -> Result<(ServerInfo, R), SubsonicError> {
        let url = self.url_for(endpoint, params, mode, true)?;
        let mut response = self.transport.send(accept_json(url)).await?;
        if mode.is_some() {
            // The sign-in stays with its server. Whatever another one says at the end of the way is no answer to this call:
            // it refuses nothing, confirms nothing (Subsonic changes things with a GET) and never asks for the password.
            response = response.of_server(Method::Post, &[])?;
        }
        envelope::read_response(&response.body, response.status, shape)
    }
}

/// Longer values go into the body where the server allows it (many proxies stop at 8 KB for the whole head).
const LONGEST_VALUES: usize = 4000;

/// `v`, `c` and `f` for calls without a sign-in.
fn public_params() -> Vec<Param> {
    let mut params = public_params_without_format();
    params.push(param("f", "json"));
    params
}

fn public_params_without_format() -> Vec<Param> {
    vec![
        param("v", crate::auth::API_VERSION),
        param("c", crate::auth::CLIENT_NAME),
    ]
}

fn accept_json(url: Url) -> HttpRequest {
    let mut request = HttpRequest::new(Method::Get, url);
    request.set_header("Accept", "application/json");
    request
}

/// `getOpenSubsonicExtensions`.
pub(crate) const EXTENSIONS: Shape<Vec<Extension>> = Shape {
    key: Some("openSubsonicExtensions"),
    read: |value| {
        value.as_array().map(|items| {
            items
                .iter()
                .filter_map(<Extension as crate::lenient::FromJson>::from_json)
                .collect()
        })
    },
};
