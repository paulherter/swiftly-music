//! Shared pieces of the start and album view models: image addresses per tier, the clock, and the
//! words every screen uses.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use swiftly_music::MusicSource;
use swiftly_music::model::{ImageRef, UnixMillis};

/// The edge (in pixels) of the image the cover tint is read from. A tile and the album page it
/// opens carry the same address, so a tint computed on the start page is there when the album
/// opens.
pub const TINT_EDGE: u32 = 300;

/// The clock of a view model: the current time in milliseconds since 1970.
pub type Now = Arc<dyn Fn() -> UnixMillis + Send + Sync>;

/// The system clock.
pub fn system_now() -> Now {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    })
}

/// The addresses of one picture at every size the apps ask for. `None` where the source cannot
/// build one. The host picks the tier that fits the point size and scale.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageUrls {
    /// Smallest: list rows.
    pub px120: Option<String>,
    /// Tiles; also the tint tier ([`TINT_EDGE`]).
    pub px300: Option<String>,
    /// Large tiles.
    pub px600: Option<String>,
    /// Full width on a phone.
    pub px1000: Option<String>,
    /// Full width on a tablet and the now-playing sheet.
    pub px1200: Option<String>,
}

impl ImageUrls {
    /// The five tiers of `image` from `source`.
    pub fn of(source: &dyn MusicSource, image: &ImageRef) -> Self {
        let at = |edge: u32| source.image_url(image, edge);
        Self {
            px120: at(120),
            px300: at(300),
            px600: at(600),
            px1000: at(1000),
            px1200: at(1200),
        }
    }
}

/// The key under which the cover tint of `image` is remembered (the address of its
/// [`TINT_EDGE`] tier): what a tile carries as `tint_key`, and what the host passes to
/// [`MusicCore::cover_seen`](crate::MusicCore::cover_seen).
pub fn tint_key(source: &dyn MusicSource, image: &ImageRef) -> Option<String> {
    source.image_url(image, TINT_EDGE)
}

/// The tint key of Lieblingssongs: they have no cover, so the core remembers the app's accent as
/// the tint under this key from the start ([`MusicCore::tint`](crate::MusicCore::tint) returns it
/// without any picture being decoded).
pub const FAVOURITES_TINT_KEY: &str = "music:favourites";
