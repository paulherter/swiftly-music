//! The colours the covers give to the pages: Start's glow, the ground of an album, the glass of the player.

use std::collections::HashSet;

use swiftly_desktop::look_glow::Glow;
use swiftly_images::{CoverTint, ImageLoader, Priority, Slot, Url};
use swiftly_music_vm as vm;

use crate::net::MusicTransport;

/// The opacity of Start's glow at its centre, in thousandths.
const GLOW: u16 = 260;
/// No glow is stronger coloured than this.
const MOST_SATURATION: f32 = 0.55;

/// Asks for the picture a colour is made from, and hands it to the core once it is there.
pub(crate) struct Tints {
    core: vm::MusicCore<MusicTransport>,
    loader: ImageLoader<MusicTransport>,
    failed: HashSet<String>,
    waiting: bool,
}

impl Tints {
    pub(crate) fn new(
        core: vm::MusicCore<MusicTransport>,
        loader: ImageLoader<MusicTransport>,
    ) -> Self {
        Self {
            core,
            loader,
            failed: HashSet::new(),
            waiting: false,
        }
    }

    /// The picture loader, for the hub.
    pub(crate) fn loader(&self) -> ImageLoader<MusicTransport> {
        self.loader.clone()
    }

    /// Before the colours of a frame are asked for.
    pub(crate) fn begin(&mut self) {
        self.waiting = false;
    }

    /// Whether a colour of the last frame is still to come.
    pub(crate) fn waiting(&self) -> bool {
        self.waiting
    }

    /// Whether the pages take the colours of the covers at all.
    pub(crate) fn wears(&self) -> bool {
        self.core.settings().part().cover_tint
    }

    /// The colour of the cover `key`; `None` while its picture is on its way.
    pub(crate) fn of(&mut self, key: &str) -> Option<CoverTint> {
        // "Farbe aus dem Cover" is off.
        if !self.wears() {
            return None;
        }
        if let Some(tint) = self.core.tint(key) {
            return Some(tint);
        }
        if self.failed.contains(key) {
            return None;
        }
        let Ok(url) = Url::parse(key) else {
            self.failed.insert(key.to_owned());
            return None;
        };
        match self.loader.request(&url, vm::TINT_EDGE, Priority::Visible) {
            Slot::Ready(p) => {
                let tint = self
                    .core
                    .cover_seen(key, &p.rgba, p.width as usize, p.height as usize);
                if tint.is_none() {
                    self.failed.insert(key.to_owned());
                }
                tint
            }
            Slot::Loading => {
                self.waiting = true;
                None
            }
            Slot::Failed(_) => {
                self.failed.insert(key.to_owned());
                None
            }
        }
    }

    /// The glow made from these covers: the most colourful one gives the tone. `None` while none of them is known.
    pub(crate) fn glow(&mut self, keys: &[String]) -> Option<Glow> {
        let tint = keys
            .iter()
            .filter_map(|k| self.of(k))
            .max_by(|a, b| a.chroma.total_cmp(&b.chroma))?;
        Some(glow_in(glow_tone(tint.header_top)))
    }
}

/// A page's glow in one tone.
pub(crate) fn glow_in(tone: u32) -> Glow {
    Glow {
        tone,
        tint: None,
        strength: GLOW,
        dynamic: true,
    }
}

/// The covers Start's glow is made from: its first two quick tiles with a cover, else its first tile.
pub(crate) fn glow_keys(rails: &vm::RailsPart) -> Vec<String> {
    let grid: Vec<String> = rails
        .grid
        .iter()
        .filter(|i| i.kind != vm::GridKind::Favourites && i.image.is_some())
        .filter_map(|i| i.tint_key.clone())
        .take(2)
        .collect();
    if !grid.is_empty() {
        return grid;
    }
    rails
        .rails
        .iter()
        .flat_map(|r| &r.tiles)
        .find_map(|t| t.tint_key.clone())
        .into_iter()
        .collect()
}

/// The hue of a cover's colour at full brightness and a bounded saturation, as `0xRRGGBB`.
pub(crate) fn glow_tone(rgb: [u8; 3]) -> u32 {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if most <= 0.0 {
        return 0x00FF_FFFF;
    }
    let saturation = (most - least) / most;
    let kept = saturation.min(MOST_SATURATION);
    let channel = |c: f32| {
        // How far the channel is from the brightest one, 0 to 1, keeps the hue.
        let down = if most > least {
            (most - c) / (most - least)
        } else {
            0.0
        };
        ((1.0 - kept * down) * 255.0).round() as u32
    };
    channel(r) << 16 | channel(g) << 8 | channel(b)
}
