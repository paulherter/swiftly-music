//! The marks of the services as their brands ship them, never redrawn (`ServiceMark.swift`), and the app's own icon.

use std::sync::OnceLock;

use swiftly_desktop::app_icon::Picture;
use swiftly_music_vm::MusicService;
use swiftly_support::{Look, LookColor};
#[cfg(feature = "share")]
use swiftly_ui::ImageId;
use swiftly_ui::Node;
use swiftly_ui::icons::Icons;

/// The corner of the icon against its height.
const ICON_CORNER: f32 = 230.0 / 1024.0;

/// The heights that give the marks the same weight.
const fn height(service: MusicService) -> f32 {
    match service {
        MusicService::Engine => 42.0,
        MusicService::Jellyfin => 36.4,
        MusicService::Navidrome => 36.0,
    }
}

/// Whether the name of the service is part of its mark.
pub(crate) const fn says_its_name(service: MusicService) -> bool {
    !matches!(service, MusicService::Navidrome)
}

/// The name of its tile.
pub(crate) const fn key(service: MusicService) -> &'static str {
    match service {
        MusicService::Engine => "service-engine",
        MusicService::Jellyfin => "service-jellyfin",
        MusicService::Navidrome => "service-navidrome",
    }
}

/// The mark of a service.
pub(crate) fn service(icons: &Icons, service: MusicService) -> Node {
    static NAVIDROME: OnceLock<Option<Picture>> = OnceLock::new();
    static JELLYFIN: OnceLock<Option<Picture>> = OnceLock::new();
    let h = height(service);
    let picture = match service {
        MusicService::Engine => return swiftly_desktop::login_flow::engine_tile(icons),
        MusicService::Jellyfin => JELLYFIN.get_or_init(|| {
            swiftly_desktop::app_icon::brand_rgba(swiftly_jellyfin::ServerKind::Jellyfin)
        }),
        MusicService::Navidrome => {
            NAVIDROME.get_or_init(|| decode(include_bytes!("../../assets/navidrome.png")))
        }
    };
    match picture {
        Some((rgba, w, ph)) => icons.picture_box(
            key(service),
            rgba,
            *w,
            *ph,
            h * *w as f32 / (*ph).max(1) as f32,
            h,
        ),
        None => Node::fixed(1.0, h),
    }
}

/// The app's icon, `side` across.
pub(crate) fn app_icon(icons: &Icons, side: f32) -> Node {
    static ICON: OnceLock<Option<Picture>> = OnceLock::new();
    match ICON.get_or_init(|| decode(include_bytes!("../../assets/app-icon.png"))) {
        Some((rgba, w, h)) => icons.picture("app-icon", rgba, *w, *h, side, side * ICON_CORNER),
        None => Node::fixed(side, side),
    }
}

/// The five icons of the fan in every "Swiftly unterstützen", the app's own in the middle (`SupportLooks.fan`).
#[cfg(feature = "share")]
const FAN: [Look; 5] = [
    Look::EMBER,
    Look::SUNSET,
    Look::ORIGINAL,
    Look::NEON_NIGHT,
    Look::AURORA,
];

/// A colour of a look.
pub(crate) fn paint(c: LookColor) -> swiftly_render::Color {
    let [_, r, g, b] = c.hex.to_be_bytes();
    super::kit::rgb([r, g, b], 1.0)
}

/// Music's icon in a look, the picture of the Apple app (`LookIcon-*` of `Looks.xcassets`). `None`: a look without one, which is
/// shown nowhere. Halloween waits for its new icon.
fn look_picture(look: &Look) -> Option<&'static Picture> {
    const FILES: [(Look, &[u8]); 10] = [
        (
            Look::ORIGINAL,
            include_bytes!("../../assets/looks/tile-original.png"),
        ),
        (
            Look::WINTER,
            include_bytes!("../../assets/looks/tile-winter.png"),
        ),
        (
            Look::NEON_NIGHT,
            include_bytes!("../../assets/looks/tile-neonNight.png"),
        ),
        (
            Look::SUNSET,
            include_bytes!("../../assets/looks/tile-sunset.png"),
        ),
        (
            Look::AURORA,
            include_bytes!("../../assets/looks/tile-aurora.png"),
        ),
        (Look::ICE, include_bytes!("../../assets/looks/tile-ice.png")),
        (
            Look::EMBER,
            include_bytes!("../../assets/looks/tile-ember.png"),
        ),
        (
            Look::GOLD,
            include_bytes!("../../assets/looks/tile-gold.png"),
        ),
        (
            Look::EMERALD,
            include_bytes!("../../assets/looks/tile-emerald.png"),
        ),
        (
            Look::SILVER,
            include_bytes!("../../assets/looks/tile-silver.png"),
        ),
    ];
    static TILES: OnceLock<Vec<Option<Picture>>> = OnceLock::new();
    let tiles = TILES.get_or_init(|| FILES.iter().map(|(_, png)| decode(png)).collect());
    let at = FILES.iter().position(|(l, _)| l.id == look.id)?;
    tiles.get(at)?.as_ref()
}

/// Whether a look has its icon.
pub(crate) fn has_look(look: &Look) -> bool {
    look_picture(look).is_some()
}

/// The icon of a look as a tile, `side` across.
pub(crate) fn look(icons: &Icons, look: &Look, side: f32, radius: f32) -> Node {
    match look_picture(look) {
        Some((rgba, w, h)) => {
            icons.picture(&format!("look:{}", look.id), rgba, *w, *h, side, radius)
        }
        None => Node::fixed(side, side),
    }
}

/// The same picture for the support parts, which place it themselves.
#[cfg(feature = "share")]
pub(crate) fn look_image(icons: &Icons, look: &Look, side: f32) -> Option<ImageId> {
    let (rgba, w, h) = look_picture(look)?;
    icons.picture_id(&format!("look:{}", look.id), rgba, *w, *h, side)
}

/// The icons of the fan, `side` across.
#[cfg(feature = "share")]
pub(crate) fn fan(icons: &Icons, side: f32) -> Vec<ImageId> {
    FAN.iter()
        .filter_map(|l| look_image(icons, l, side))
        .collect()
}

fn decode(png: &[u8]) -> Option<Picture> {
    let picture = swiftly_images::decode::decode(png, 4096).ok()?;
    Some((picture.rgba, picture.width, picture.height))
}
