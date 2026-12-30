//! Signing in: user, token or password, or an API key (`SubsonicZugang` and `ausweis` in
//! `SubsonicClient.swift`, plus OpenSubsonic's `apiKeyAuthentication`).

use swiftly_net::Url;
use swiftly_net::redact::{self, Secret};

use crate::address::{Param, param};
use crate::error::SubsonicError;
use crate::md5;

/// The version of the interface we speak. 1.16.1 is the last by Subsonic itself; OpenSubsonic
/// builds on it.
pub const API_VERSION: &str = "1.16.1";
/// The name under which the server lists us, e.g. in Navidrome's player list, and which shows up
/// as `changedBy` of a stored play queue.
pub const CLIENT_NAME: &str = "Swiftly Music";

/// How the client proves who it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AuthMode {
    /// `u`, `t = md5(password + salt)` and `s = salt`: the password never stands in an address.
    #[default]
    Token,
    /// `u` and `p=enc:<hex>`: for servers that refuse the token (code 41, LDAP accounts).
    Password,
    /// OpenSubsonic `apiKey` (no `u`); only with a server that lists `apiKeyAuthentication`.
    ApiKey,
}

/// The access to one server as it is stored. The password belongs to it because the token
/// sign-in needs it for every new salt and the fallback to `p=enc:` (code 41) needs it anyway;
/// the app keeps it in the keychain, never in the preferences.
///
/// `Debug` shows neither password nor API key.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The server's base address, with a path if it lives under one.
    pub server: Url,
    /// The user name.
    pub user: String,
    /// The password.
    pub password: Secret,
    /// An OpenSubsonic API key, used instead of the password when the server supports it.
    pub api_key: Option<Secret>,
    /// The way that works for this server, as found at the last sign-in.
    pub mode: AuthMode,
}

impl Credentials {
    /// Credentials with token sign-in.
    ///
    /// # Errors
    /// [`SubsonicError::Address`] if `server` is not an http(s) address.
    pub fn new(server: &str, user: &str, password: &str) -> Result<Self, SubsonicError> {
        let url = Url::parse(server).map_err(|_| SubsonicError::Address)?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(SubsonicError::Address);
        }
        Ok(Self {
            server: url,
            user: user.to_owned(),
            password: Secret::new(password),
            api_key: None,
            mode: AuthMode::Token,
        })
    }

    /// Adds an API key.
    #[must_use]
    pub fn with_api_key(mut self, key: &str) -> Self {
        self.api_key = Some(Secret::new(key));
        self
    }

    /// Sets the stored sign-in way.
    #[must_use]
    pub fn with_mode(mut self, mode: AuthMode) -> Self {
        self.mode = mode;
        self
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("server", &redact::url(&self.server))
            .field("user", &self.user)
            .field("password", &self.password)
            .field("api_key", &self.api_key)
            .field("mode", &self.mode)
            .finish()
    }
}

/// A random salt: twelve hex characters from the system's randomness (the doc of the Swift
/// `Salz.neu()` says twelve, its code wrote sixteen; the server only checks that
/// `md5(password + s)` matches `t`, so the length does not matter).
///
/// One client uses ONE salt for its whole session: the cover and stream addresses must be the same
/// every time they are built, or no image cache would ever hit. The spec recommends a new salt per
/// request, but the server only recomputes the token, and that holds for a repeated salt too.
pub fn new_salt() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let number = getrandom::u64().unwrap_or_else(|_| {
        // No system randomness: a salt only has to differ between requests, it is no secret.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        nanos ^ COUNTER.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed)
    });
    format!("{:012x}", number & 0xffff_ffff_ffff)
}

/// The sign-in as query items, with the given way.
pub(crate) fn auth_params(credentials: &Credentials, mode: AuthMode, salt: &str) -> Vec<Param> {
    let mut params = Vec::with_capacity(5);
    match mode {
        AuthMode::ApiKey if credentials.api_key.is_some() => {
            if let Some(key) = &credentials.api_key {
                params.push(param("apiKey", key.expose()));
            }
        }
        AuthMode::Password => {
            params.push(param("u", &credentials.user));
            let hex: String = credentials
                .password
                .expose()
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect();
            params.push(param("p", format!("enc:{hex}")));
        }
        AuthMode::Token | AuthMode::ApiKey => {
            params.push(param("u", &credentials.user));
            params.push(param(
                "t",
                md5::hex(&format!("{}{salt}", credentials.password.expose())),
            ));
            params.push(param("s", salt));
        }
    }
    params.push(param("v", API_VERSION));
    params.push(param("c", CLIENT_NAME));
    params
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creds() -> Credentials {
        Credentials::new("https://m.test", "demo", "sesame").expect("credentials")
    }

    fn names(params: &[Param]) -> Vec<&str> {
        params.iter().map(|(n, _)| n.as_str()).collect()
    }

    #[test]
    fn token_password_and_api_key_params() {
        let token = auth_params(&creds(), AuthMode::Token, "c19b2d");
        assert_eq!(names(&token), ["u", "t", "s", "v", "c"]);
        assert_eq!(token[1].1, "26719a1196d2a940705a59634eb18eab");

        let password = auth_params(&creds(), AuthMode::Password, "ignored");
        assert_eq!(names(&password), ["u", "p", "v", "c"]);
        assert_eq!(password[1].1, "enc:736573616d65");

        let keyed = auth_params(&creds().with_api_key("K-1"), AuthMode::ApiKey, "x");
        assert_eq!(
            names(&keyed),
            ["apiKey", "v", "c"],
            "no u beside an API key"
        );
        // Without a key the mode falls back to the token.
        assert_eq!(
            names(&auth_params(&creds(), AuthMode::ApiKey, "x")),
            ["u", "t", "s", "v", "c"]
        );
    }

    #[test]
    fn debug_hides_the_secrets() {
        let text = format!("{:?}", creds().with_api_key("KEY-123"));
        assert!(
            !text.contains("sesame") && !text.contains("KEY-123"),
            "{text}"
        );
        assert!(text.contains("demo"));
    }

    #[test]
    fn salts_differ_and_are_twelve_hex() {
        let (a, b) = (new_salt(), new_salt());
        assert_ne!(a, b);
        assert!(a.len() == 12 && a.bytes().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn only_http_addresses() {
        for bad in ["ftp://x.test", "not a url", "file:///etc"] {
            assert_eq!(
                Credentials::new(bad, "u", "p").unwrap_err(),
                SubsonicError::Address
            );
        }
    }
}
