//! The building blocks of others that are in Music, out of the Player's inventory (`LicenseState.music` of the Apple app).

use std::sync::OnceLock;

use swiftly_desktop::settings_pages;

/// What of the inventory is in Music, in the order of the page. Onest: `swiftly-text` carries both typefaces here.
const PARTS: [&str; 9] = [
    "inter",
    "onest",
    "rust-core",
    "symphonia",
    "libopus",
    "lucide",
    "jellyfin-logo",
    "navidrome-logo",
    "noto-emoji",
];

/// One building block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its stable id.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// "MIT · 1.2".
    pub under: String,
    /// The version.
    pub version: String,
    /// The licence's name.
    pub licence: String,
    /// Who holds the rights.
    pub author: String,
    /// Where it comes from.
    pub source: String,
    /// A remark.
    pub note: Option<String>,
    /// The files with the licence texts.
    texts: Vec<String>,
}

impl Part {
    /// The licence texts in paragraphs, read from the disk; `None` for one that is missing.
    pub fn texts(&self) -> Vec<Option<Vec<String>>> {
        self.texts
            .iter()
            .map(|file| settings_pages::licence_text(file).map(|t| settings_pages::paragraphs(&t)))
            .collect()
    }
}

/// Every building block in Music; empty when the inventory cannot be read.
pub fn parts() -> &'static [Part] {
    static READ: OnceLock<Vec<Part>> = OnceLock::new();
    READ.get_or_init(|| {
        let data = settings_pages::licence_data();
        let all = data.map(|d| d.components).unwrap_or_default();
        PARTS
            .iter()
            .filter_map(|id| all.iter().find(|c| c.id == *id))
            .map(|c| Part {
                id: c.id.clone(),
                name: c.name.clone(),
                under: settings_pages::subline(c),
                version: c.version.clone(),
                licence: c.shown_license().to_owned(),
                author: c.author.clone(),
                source: c.source.clone(),
                note: c.note.clone(),
                texts: c.texts.clone(),
            })
            .collect()
    })
}
