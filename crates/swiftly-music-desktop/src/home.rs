//! The app's own folder: settings, secrets, database and pictures. Nothing is shared with the Player's folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use swiftly_accounts::SecretStore;
use swiftly_desktop::store::{self, FileSecrets};
use swiftly_settings::{JsonFileStore, KeyValueStore, Value};

/// Where the random id of this installation is kept (the Jellyfin device id is made from it).
const INSTALL_ID_KEY: &str = "device.id";

/// The folder of the installed app for the person at this computer.
fn profile() -> PathBuf {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let home = env("HOME")
        .or_else(|| env("USERPROFILE"))
        .unwrap_or_default();
    if cfg!(windows) {
        env("APPDATA").unwrap_or(home).join("Swiftly Music")
    } else {
        env("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home.join(".config"))
            .join("swiftly-music")
    }
}

/// Makes the shared helpers (secrets, crash log, picture cache) use this app's folder. A run that must not touch a
/// person's profile (tests, proofs, a freshly built binary) keeps the folder `SWIFTLY_CONFIG_DIR` names, or is stopped by
/// `own_dir` when it names none.
pub fn choose() {
    if std::env::var_os("SWIFTLY_CONFIG_DIR").is_none() && !swiftly_desktop::own_dir::is_required()
    {
        store::set_config_dir_override(&profile());
    }
}

/// What the core keeps on this computer.
pub struct Stores {
    /// The folder of the database and the songs on the device.
    pub data_dir: PathBuf,
    /// The settings file.
    pub settings: Arc<dyn KeyValueStore>,
    /// Accounts and the own request headers.
    pub secrets: Arc<dyn SecretStore>,
    /// The random id of this installation.
    pub install_id: String,
}

/// Opens (or makes) the stores in `dir`. A broken settings file is set aside, never overwritten.
pub fn open(dir: &Path) -> Result<Stores, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (settings, recovered) = JsonFileStore::open_or_recover(dir.join("settings.json"))
        .map_err(|e| format!("settings: {e:?}"))?;
    if recovered.is_some() {
        swiftly_desktop::crash::note_error("settings", "the file was broken and set aside");
    }
    let settings: Arc<dyn KeyValueStore> = Arc::new(settings);
    let install_id = install_id(settings.as_ref());
    Ok(Stores {
        data_dir: dir.join("data"),
        settings,
        secrets: Arc::new(FileSecrets::open(dir.join("secrets.json"))),
        install_id,
    })
}

fn install_id(settings: &dyn KeyValueStore) -> String {
    if let Some(id) = settings
        .get_string(INSTALL_ID_KEY)
        .filter(|s| !s.is_empty())
    {
        return id;
    }
    let id = random_id();
    store::set_logged(settings, INSTALL_ID_KEY, Value::Str(id.clone()));
    id
}

/// 128 random bits as hex: the seeds std draws from the system for every new hash map.
fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = |n: u8| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u8(n);
        h.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}
