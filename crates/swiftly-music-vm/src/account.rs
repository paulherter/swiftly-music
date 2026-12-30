//! **A stored music account**, whatever the server (`GespeicherterZugang` of the old app, in the
//! shape the plan fixes): Jellyfin keeps its token, Subsonic its password (the token sign-in needs
//! it for every salt) or API key. Lives in the secret store through
//! [`AccountList`](swiftly_music::AccountList) under `musik.konten`.
//!
//! Every value but the identity has a default when reading, so a later version with one more
//! field does not throw a stored sign-in away.

use serde::{Deserialize, Serialize};
use swiftly_accounts::{SecretRead, SecretStore};
use swiftly_music::accounts::{ACCOUNTS_KEY, LEGACY_ACCOUNT_KEY};
use swiftly_music::{AccountEntry, AccountKey, SourceKind};
use swiftly_subsonic::AuthMode;

use crate::sign_in::MusicService;

/// How a Subsonic server was signed in, as found at the last sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredMode {
    /// `u`, `t`, `s`.
    #[default]
    Token,
    /// `u` and `p=enc:`.
    Password,
    /// OpenSubsonic API key.
    ApiKey,
}

impl From<AuthMode> for StoredMode {
    fn from(mode: AuthMode) -> Self {
        match mode {
            AuthMode::Token => Self::Token,
            AuthMode::Password => Self::Password,
            AuthMode::ApiKey => Self::ApiKey,
        }
    }
}

impl From<StoredMode> for AuthMode {
    fn from(mode: StoredMode) -> Self {
        match mode {
            StoredMode::Token => Self::Token,
            StoredMode::Password => Self::Password,
            StoredMode::ApiKey => Self::ApiKey,
        }
    }
}

/// One signed-in account.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MusicAccount {
    /// A Jellyfin account.
    Jellyfin {
        /// The server address as the session holds it.
        server: String,
        /// The user's id.
        user_id: String,
        /// The user's name.
        user_name: String,
        /// The access token (never the password).
        token: String,
        /// What the server calls itself (or its host).
        #[serde(default)]
        server_name: String,
        /// "Jellyfin 10.10.3".
        #[serde(default)]
        server_description: String,
    },
    /// A Subsonic / OpenSubsonic (Navidrome) account.
    Subsonic {
        /// The server address as the client parsed it.
        server: String,
        /// The user name.
        user: String,
        /// The password.
        password: String,
        /// An OpenSubsonic API key, if one was given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        api_key: Option<String>,
        /// The way that worked at the last sign-in.
        #[serde(default)]
        mode: StoredMode,
        /// What the server is called here (its host).
        #[serde(default)]
        server_name: String,
        /// "Navidrome 0.64.0".
        #[serde(default)]
        server_description: String,
    },
}

impl MusicAccount {
    /// The user's picture at `border` px (Jellyfin only; Subsonic has none to address).
    pub fn image_url(&self, border: i64) -> Option<String> {
        let Self::Jellyfin {
            server,
            user_id,
            token,
            ..
        } = self
        else {
            return None;
        };
        let base = swiftly_images::Url::parse(server).ok()?;
        swiftly_images::ImageAddress::new(
            base,
            Some(token.clone()),
            swiftly_jellyfin::ServerKind::Jellyfin,
        )
        .user(user_id, None, border)
        .map(|u| u.to_string())
    }

    /// Which kind of server.
    pub fn kind(&self) -> SourceKind {
        match self {
            Self::Jellyfin { .. } => SourceKind::Jellyfin,
            Self::Subsonic { .. } => SourceKind::Subsonic,
        }
    }

    /// Which service. An Engine says so in the description the sign-in stored; an older entry reads "Jellyfin".
    pub fn service(&self) -> MusicService {
        match self {
            Self::Subsonic { .. } => MusicService::Navidrome,
            Self::Jellyfin {
                server_description, ..
            } if server_description.starts_with(MusicService::Engine.name()) => {
                MusicService::Engine
            }
            Self::Jellyfin { .. } => MusicService::Jellyfin,
        }
    }

    /// The server address.
    pub fn server(&self) -> &str {
        match self {
            Self::Jellyfin { server, .. } | Self::Subsonic { server, .. } => server,
        }
    }

    /// The user's name.
    pub fn user_name(&self) -> &str {
        match self {
            Self::Jellyfin { user_name, .. } => user_name,
            Self::Subsonic { user, .. } => user,
        }
    }

    /// What the server is called.
    pub fn server_name(&self) -> &str {
        match self {
            Self::Jellyfin { server_name, .. } | Self::Subsonic { server_name, .. } => server_name,
        }
    }

    /// What the server runs ("Navidrome 0.64.0").
    pub fn server_description(&self) -> &str {
        match self {
            Self::Jellyfin {
                server_description, ..
            }
            | Self::Subsonic {
                server_description, ..
            } => server_description,
        }
    }
}

impl AccountEntry for MusicAccount {
    fn account_key(&self) -> AccountKey {
        match self {
            Self::Jellyfin {
                server, user_id, ..
            } => AccountKey::new(server.clone(), user_id.clone()),
            Self::Subsonic { server, user, .. } => AccountKey::new(server.clone(), user.clone()),
        }
    }
}

/// `Debug` shows neither token, password nor API key.
impl std::fmt::Debug for MusicAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MusicAccount")
            .field("kind", &self.kind())
            .field("server", &self.server())
            .field("user", &self.user_name())
            .finish_non_exhaustive()
    }
}

// ---- the old app's accounts

/// Whether the store cannot say if it has accounts (a launch before the first unlock).
pub(crate) fn locked(secrets: &dyn SecretStore) -> bool {
    [ACCOUNTS_KEY, LEGACY_ACCOUNT_KEY]
        .iter()
        .any(|key| secrets.read(key) == SecretRead::Unreadable)
}

/// **Carries the accounts of the old Swiftly Music app over**, once. The old app kept
/// `GespeicherterZugang` entries (`serverart`, `jellyfin` / `subsonic`, `servername`,
/// `serverbeschreibung`) in the list under `musik.konten` (or one single entry under
/// `musik.zugang`); this core reads `kind`-tagged entries. Every old entry is rewritten in the new
/// shape and the list is stored again, so a second call finds nothing to do. An entry that cannot
/// be converted stays as it is (it costs only itself when the list is read). Returns whether
/// anything was written.
pub fn migrate_old_accounts(secrets: &dyn SecretStore) -> bool {
    let mut wrote = false;
    // The old list: convert entry by entry, keep the pointer to the active account.
    if let Some(text) = secrets.get(ACCOUNTS_KEY)
        && let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(entries) = root.get_mut("konten").and_then(|k| k.as_array_mut())
    {
        let mut changed = false;
        for entry in entries.iter_mut() {
            if let Some(converted) = convert_old_entry(entry) {
                *entry = converted;
                changed = true;
            }
        }
        if changed {
            secrets.set(ACCOUNTS_KEY, &root.to_string());
            wrote = true;
        }
    }
    // The single sign-in of the oldest versions, only when no list exists yet.
    if secrets.get(ACCOUNTS_KEY).is_none()
        && let Some(text) = secrets.get(LEGACY_ACCOUNT_KEY)
        && let Ok(single) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(converted) = convert_old_entry(&single)
    {
        let list = serde_json::json!({ "konten": [converted] });
        secrets.set(ACCOUNTS_KEY, &list.to_string());
        secrets.remove(LEGACY_ACCOUNT_KEY);
        wrote = true;
    }
    wrote
}

/// One old entry in the new JSON shape; `None` for an entry that is already new or unreadable.
fn convert_old_entry(entry: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::{Value, json};
    if entry.get("kind").is_some() {
        return None;
    }
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let name = text(entry, "servername").unwrap_or_default();
    let description = text(entry, "serverbeschreibung").unwrap_or_default();
    match entry.get("serverart")?.as_str()? {
        "jellyfin" => {
            let j = entry.get("jellyfin")?;
            Some(json!({
                "kind": "jellyfin",
                "server": text(j, "server")?,
                "user_id": text(j, "benutzerID")?,
                "user_name": text(j, "benutzername").unwrap_or_default(),
                "token": text(j, "token")?,
                "server_name": name,
                "server_description": description,
            }))
        }
        "subsonic" => {
            let s = entry.get("subsonic")?;
            let mode = match text(s, "weise").as_deref() {
                Some("passwort") => "password",
                _ => "token",
            };
            Some(json!({
                "kind": "subsonic",
                "server": text(s, "server")?,
                "user": text(s, "benutzer")?,
                "password": text(s, "passwort")?,
                "mode": mode,
                "server_name": name,
                "server_description": description,
            }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_music::AccountList;

    fn navidrome() -> MusicAccount {
        MusicAccount::Subsonic {
            server: "https://demo.navidrome.org/".into(),
            user: "demo".into(),
            password: "pw-secret".into(),
            api_key: None,
            mode: StoredMode::Password,
            server_name: "demo.navidrome.org".into(),
            server_description: "Navidrome 0.64.0".into(),
        }
    }

    fn jellyfin() -> MusicAccount {
        MusicAccount::Jellyfin {
            server: "https://tv.example.de".into(),
            user_id: "u1".into(),
            user_name: "anna".into(),
            token: "tok-secret".into(),
            server_name: "Home".into(),
            server_description: "Jellyfin 10.10.3".into(),
        }
    }

    #[test]
    fn the_picture_address_is_the_users_primary_image_with_the_token_on_jellyfin_only() {
        let url = jellyfin()
            .image_url(120)
            .expect("a Jellyfin account has an address");
        assert!(
            url.starts_with("https://tv.example.de/Users/u1/Images/Primary?"),
            "{url}"
        );
        assert!(
            url.contains("fillWidth=120") && url.contains("fillHeight=120"),
            "{url}"
        );
        assert!(url.contains("tok-secret"), "{url}");
        assert_eq!(navidrome().image_url(120), None);
    }

    #[test]
    fn an_engine_is_told_from_a_jellyfin() {
        assert_eq!(navidrome().service(), MusicService::Navidrome);
        assert_eq!(jellyfin().service(), MusicService::Jellyfin);
        let mut engine = jellyfin();
        if let MusicAccount::Jellyfin {
            server_description, ..
        } = &mut engine
        {
            *server_description = "Swiftly Engine 1.2".into();
        }
        assert_eq!(engine.service(), MusicService::Engine);
    }

    #[test]
    fn a_list_of_both_kinds_survives_json() {
        let mut list = AccountList::new(navidrome());
        list.add(jellyfin());
        let json = list.to_json().expect("json");
        let back: AccountList<MusicAccount> = serde_json::from_str(&json).expect("read back");
        assert_eq!(back, list);
        assert_eq!(back.active().kind(), SourceKind::Jellyfin);
    }

    #[test]
    fn a_stored_entry_with_fewer_fields_still_reads() {
        let json = r#"{"kind":"subsonic","server":"https://x.test/","user":"u","password":"p"}"#;
        let account: MusicAccount = serde_json::from_str(json).expect("read");
        assert_eq!(account.user_name(), "u");
        assert!(matches!(
            account,
            MusicAccount::Subsonic {
                mode: StoredMode::Token,
                ..
            }
        ));
    }

    #[test]
    fn debug_never_shows_a_secret() {
        for account in [navidrome(), jellyfin()] {
            let text = format!("{account:?}");
            assert!(!text.contains("secret"), "{text}");
        }
    }

    #[test]
    fn the_same_user_on_the_same_server_is_one_account() {
        let again = match navidrome() {
            MusicAccount::Subsonic {
                password,
                api_key,
                mode,
                server_name,
                server_description,
                user,
                ..
            } => MusicAccount::Subsonic {
                server: "HTTPS://demo.navidrome.org".into(),
                user,
                password,
                api_key,
                mode,
                server_name,
                server_description,
            },
            other => other,
        };
        assert_eq!(navidrome().account_key().key(), again.account_key().key());
    }

    const OLD_LIST: &str = r#"{"konten":[
        {"serverart":"jellyfin","servername":"Home","serverbeschreibung":"Jellyfin 10.10.3",
         "jellyfin":{"server":"https://tv.example.de","token":"tok-old","benutzerID":"u1","benutzername":"anna"}},
        {"serverart":"subsonic","servername":"navi.example","serverbeschreibung":"Navidrome 0.64.0",
         "subsonic":{"server":"https://navi.example/","benutzer":"ben","passwort":"pw-old","weise":"passwort"}},
        {"serverart":"plex"}],
        "aktiv":"https://navi.example|ben"}"#;

    #[test]
    fn the_old_apps_accounts_carry_over_once() {
        let secrets = swiftly_accounts::MemorySecretStore::default();
        secrets.set(ACCOUNTS_KEY, OLD_LIST);
        assert!(migrate_old_accounts(&secrets));
        let list = AccountList::<MusicAccount>::load(&secrets).expect("list");
        assert_eq!(
            list.accounts().len(),
            2,
            "the unreadable entry costs only itself"
        );
        assert_eq!(
            list.active().user_name(),
            "ben",
            "the active pointer survives"
        );
        assert!(matches!(
            &list.accounts()[0],
            MusicAccount::Jellyfin { user_id, token, server_name, server_description, .. }
                if user_id == "u1" && token == "tok-old" && server_name == "Home"
                    && server_description == "Jellyfin 10.10.3"
        ));
        assert!(matches!(
            list.active(),
            MusicAccount::Subsonic { password, mode: StoredMode::Password, server, .. }
                if password == "pw-old" && server == "https://navi.example/"
        ));
        assert!(
            !migrate_old_accounts(&secrets),
            "a second launch has nothing to do"
        );
        assert_eq!(AccountList::<MusicAccount>::load(&secrets), Some(list));
    }

    #[test]
    fn the_single_sign_in_of_the_oldest_version_carries_over_too() {
        let secrets = swiftly_accounts::MemorySecretStore::default();
        secrets.set(
            LEGACY_ACCOUNT_KEY,
            r#"{"serverart":"subsonic","subsonic":{"server":"https://x.test","benutzer":"u","passwort":"p"}}"#,
        );
        assert!(migrate_old_accounts(&secrets));
        let list = AccountList::<MusicAccount>::load(&secrets).expect("list");
        assert!(matches!(
            list.active(),
            MusicAccount::Subsonic { mode: StoredMode::Token, user, .. } if user == "u"
        ));
        assert!(secrets.get(LEGACY_ACCOUNT_KEY).is_none());
    }

    #[test]
    fn a_new_list_and_an_empty_store_are_left_alone() {
        let secrets = swiftly_accounts::MemorySecretStore::default();
        assert!(!migrate_old_accounts(&secrets));
        AccountList::save(&secrets, Some(&AccountList::new(jellyfin())));
        let before = secrets.get(ACCOUNTS_KEY);
        assert!(!migrate_old_accounts(&secrets));
        assert_eq!(secrets.get(ACCOUNTS_KEY), before);
    }
}
