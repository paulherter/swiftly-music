//! The floating player: the song on the left, transport and time in the middle, panes and volume on the right. In a narrow
//! window a capsule with the song and two buttons.

use swiftly_design::TextStyle;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::{Arg, t_args};
use swiftly_layout::{Align, Alignment};
use swiftly_music_vm as vm;
use swiftly_ui::components::{ON_GLASS, color};
use swiftly_ui::{Node, Paint, PressStyle};

use super::kit::{self, Kit};
use super::side::Pane;
use super::{Clock, Do, MainShown, tile};
use crate::connect::Elsewhere;
use crate::metric::{self, BarRules, Layout};

/// `WideBarMetric` of the Mac.
const COVER: f32 = 56.0;
/// The cover's corner follows the bar's.
const COVER_LEAD: f32 = touch::SPACE_SM;
const COVER_GLYPH: f32 = 20.0;
const MIDDLE_MOST: f32 = 480.0;
const MIDDLE_SHARE: f32 = 0.4;
const MIDDLE_SHARE_NARROW: f32 = 0.34;
const BUTTONS_MIDDLE: f32 = 25.0;
const TIME_MIDDLE: f32 = 51.0;
const TIME_SLOT: f32 = 36.0;
const TOUCH: f32 = touch::SIZE_CONTROL_HEIGHT;
const BOX: f32 = 40.0;
const SMALL: f32 = 18.0;
const SKIP: f32 = 22.0;
const PLAY: f32 = 27.0;
const RIGHT: f32 = 20.0;
const STEP: f32 = 48.0;
const OUTER_GAP: f32 = 8.0;
const RIGHT_GAP: f32 = touch::SPACE_XS;
const BUTTONS_TRAIL: f32 = 16.0;
const SLIDER: f32 = 84.0;
/// The knob of the volume, always there to be taken.
pub(crate) const KNOB: f32 = 12.0;
/// The number over the knob while the volume changes: from middle to middle, and its room.
const PERCENT_RISE: f32 = 20.0;
const PERCENT: (f32, f32) = (56.0, 16.0);
/// The slider over the loudspeaker.
const SLIDER_OVER: f32 = 120.0;
/// This computer's glyph, its name and their margins; the longest name of another device.
const DEVICE_HERE: f32 = 84.0;
const DEVICE_MOST: f32 = 140.0;
/// The right side with the slider: lyrics, queue, this computer, loudspeaker.
const RIGHT_LEAST: f32 = 3.0 * BOX + DEVICE_HERE + 3.0 * RIGHT_GAP + SLIDER + BUTTONS_TRAIL;
const TRACK: f32 = 4.0;
/// The thin line under the knob of the volume.
const LEVEL: f32 = 3.0;

/// The line of the time and the line of the volume, for the desk that follows the pointer on them.
pub(crate) const SEEK: &str = "player-seek";
/// See [`SEEK`].
pub(crate) const VOLUME: &str = "player-volume";

/// The loudspeaker, and the slider that comes up over it.
pub(crate) const MUTE: &str = "player-mute";
/// See [`MUTE`].
pub(crate) const RAISED: &str = "player-raised";
/// The name of this computer in the bar, as "Mac" on the Mac.
const HERE: &str = "PC";
/// "Abspielen auf".
pub(crate) const DEVICES: &str = "player-devices";
/// The song of the bar: a right click on it opens everything else about it.
pub(crate) const SONG: &str = "player-words";

/// `1:05`, `1:02:05`.
pub(crate) fn clock_text(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub(crate) fn bar(kit: &Kit, m: &MainShown, lay: &Layout) -> Node {
    if lay.bar.capsule {
        return capsule(kit, m, lay.bar_width);
    }
    let w = lay.bar_width;
    let rules = lay.bar;
    let middle = MIDDLE_MOST.min(if rules.slider && m.elsewhere.is_none() {
        // Beside the slider it takes what the right side leaves.
        w - 2.0 * RIGHT_LEAST
    } else if rules.extras {
        w * MIDDLE_SHARE
    } else {
        w * MIDDLE_SHARE_NARROW
    });
    let side = (w - middle) / 2.0;
    let parts = Node::hstack(
        Align::Center,
        Some(0.0),
        vec![
            song(kit, m).frame(Some(side), Some(metric::BAR), Alignment::LEADING),
            centre(kit, m, rules.extras, middle),
            trailing(kit, m, rules).frame(Some(side), Some(metric::BAR), Alignment::TRAILING),
        ],
    );
    glass(parts, w, metric::BAR, metric::CORNER_AREA)
}

fn glass(parts: Node, w: f32, h: f32, radius: f32) -> Node {
    parts
        .frame(Some(w), Some(h), Alignment::CENTER)
        .background(kit::player_glass(w, h, radius), Alignment::CENTER)
        // A click beside the buttons stays in the bar.
        .on_tap_silent(swiftly_ui::Action::from("player-ground"))
}

/// The cover and two names, each a way of its own, and the plus right behind them; a long title ends before it.
fn song(kit: &Kit, m: &MainShown) -> Node {
    let mut picture = cover(kit, m, COVER, metric::CORNER);
    if m.now.album_id.is_some() {
        picture = picture
            .on_tap(kit.on("player-cover", Do::PlayingAlbum))
            .press_style(PressStyle::Text)
            .cursor(swiftly_ui::Cursor::Pointer)
            // The title has the same way.
            .a11y_hidden()
            .key("player-cover");
    }
    let parts = vec![
        picture,
        names(kit, m, "player", kit::TITLE, 0.0).layout_priority(1.0),
        plus(kit, m, "player-heart"),
        Node::rest(),
    ];
    Node::hstack(Align::Center, Some(touch::SPACE_MD), parts)
        .padding(kit::insets(0.0, COVER_LEAD, 0.0, touch::SPACE_MD))
        .frame(None, Some(metric::BAR), Alignment::LEADING)
        .on_secondary(kit.on("player-words:menu", Do::PlayerMenu))
        .key(SONG)
}

fn cover(kit: &Kit, m: &MainShown, side: f32, radius: f32) -> Node {
    if m.now.cover.is_some() {
        return kit.cover(m.now.cover.as_ref(), side, radius, kit::NO_COVER);
    }
    let glyph = if side < COVER { 16.0 } else { COVER_GLYPH };
    kit::boxed(kit.icon(kit::NO_COVER, glyph, ON_GLASS), side, side)
        .background(Node::rect(kit::white(0.1), radius), Alignment::CENTER)
}

/// Title and artists of the running song, each a way of its own; without one it is a word.
pub(crate) fn names(kit: &Kit, m: &MainShown, key: &str, title: TextStyle, gap: f32) -> Node {
    let now = &m.now;
    let mut lines = vec![if now.album_id.is_some() {
        let key = format!("{key}-song");
        kit.way(&key, &now.title, title, color(ON_GLASS), Do::PlayingAlbum)
            .focusable(key.as_str(), None)
    } else {
        kit.text(&now.title, title, ON_GLASS, 1)
    }];
    if let Some(under) = now.artist.as_ref().filter(|a| !a.is_empty()) {
        let ink = color(tone::TEXT_SECONDARY);
        lines.push(kit.artists(key, under, &now.artists, kit::QUIET, ink));
    }
    Node::vstack(Align::Start, Some(gap), lines)
}

/// The plus beside a song, and the tick in its disc once it is one of Lieblingssongs.
pub(crate) fn plus(kit: &Kit, m: &MainShown, key: &str) -> Node {
    const DISC: f32 = RIGHT + 2.0;
    let on = m.now.favourite;
    let mark = if on {
        kit::boxed(
            kit.icon("check", RIGHT * 0.6, tone::TEXT_ON_ACCENT),
            DISC,
            DISC,
        )
        .background(
            Node::rect(color(kit::accent()), DISC / 2.0),
            Alignment::CENTER,
        )
    } else {
        kit.icon("plus", RIGHT, ON_GLASS)
    };
    let heart = Do::Player(vm::PlayerIntent::ToggleFavourite);
    let add = swiftly_l10n::tr("Zu Playlist hinzufügen");
    let (label, what) = match m.now.track_id.clone().filter(|_| on) {
        Some(id) => (
            super::tile::spoken(add, Some(swiftly_l10n::tr("In Lieblingssongs"))),
            Do::Marked {
                id,
                out: Box::new(heart),
            },
        ),
        None => (
            swiftly_l10n::tr("Zu Lieblingssongs hinzufügen").to_owned(),
            heart,
        ),
    };
    kit.bar_mark(key, mark, (BOX, BOX), &label, on, what)
}

fn centre(kit: &Kit, m: &MainShown, extras: bool, width: f32) -> Node {
    let gap = Node::fixed(OUTER_GAP, 1.0);
    let mut buttons = Vec::new();
    if extras {
        buttons.push(kit.bar_glyph(
            "player-shuffle",
            ("shuffle", SMALL),
            (BOX, BOX),
            swiftly_l10n::tr("Zufall"),
            m.now.shuffle,
            Do::Player(vm::PlayerIntent::SetShuffle(!m.now.shuffle)),
        ));
        buttons.push(gap.clone());
    }
    buttons.push(transport(kit, m));
    if extras {
        buttons.push(gap);
        buttons.push(kit.bar_glyph(
            "player-repeat",
            (repeat_glyph(m.now.repeat), SMALL),
            (BOX, BOX),
            swiftly_l10n::tr("Wiederholen"),
            m.now.repeat != vm::Repeat::Off,
            Do::Player(vm::PlayerIntent::CycleRepeat),
        ));
    }
    let buttons = Node::hstack(Align::Center, Some(0.0), buttons).frame(
        Some(width),
        Some(BOX),
        Alignment::CENTER,
    );
    Node::zstack(
        Alignment::TOP_LEADING,
        vec![
            kit::at(time(kit, &m.clock, width), 0.0, TIME_MIDDLE - TOUCH / 2.0),
            kit::at(buttons, 0.0, BUTTONS_MIDDLE - BOX / 2.0),
        ],
    )
    .frame(Some(width), Some(metric::BAR), Alignment::TOP_LEADING)
}

fn transport(kit: &Kit, m: &MainShown) -> Node {
    Node::hstack(
        Align::Center,
        Some(STEP - BOX),
        vec![
            kit.bar_glyph(
                "player-previous",
                ("skip-back.fill", SKIP),
                (BOX, BOX),
                swiftly_l10n::tr("Vorheriger Titel"),
                false,
                Do::Player(vm::PlayerIntent::Previous),
            ),
            play(kit, m, PLAY),
            next(kit),
        ],
    )
}

fn next(kit: &Kit) -> Node {
    kit.bar_glyph(
        "player-next",
        ("skip-forward.fill", SKIP),
        (BOX, BOX),
        swiftly_l10n::tr("Nächster Titel"),
        false,
        Do::Player(vm::PlayerIntent::Next),
    )
}

/// The glyph of "Wiederholen", on the bar and in its menu.
pub(crate) fn repeat_glyph(repeat: vm::Repeat) -> &'static str {
    match repeat {
        vm::Repeat::One => "repeat-1",
        _ => "repeat",
    }
}

fn play(kit: &Kit, m: &MainShown, size: f32) -> Node {
    const KEY: &str = "player-play";
    let what = Do::Player(vm::PlayerIntent::Toggle);
    if m.now.loading_visible {
        let ring = kit.spokes(kit::SPINNER, ON_GLASS);
        let label = swiftly_l10n::tr("Lädt");
        return kit.bar_mark(KEY, ring, (BOX, BOX), label, false, what);
    }
    let (glyph, label) = if m.now.playing {
        ("pause.fill", swiftly_l10n::tr("Pause"))
    } else {
        ("play.fill", swiftly_l10n::tr("Abspielen"))
    };
    kit.bar_glyph(KEY, (glyph, size), (BOX, BOX), label, false, what)
}

/// A line of `width` that is filled up to `share`.
fn line(width: f32, share: f32, ink: swiftly_design::Colour, height: f32) -> Node {
    let radius = height / 2.0;
    Node::zstack(
        Alignment::LEADING,
        vec![
            Node::fixed(width, height).paint(Paint::Fill {
                color: color(tone::RING_TRACK),
                radius,
            }),
            Node::fixed((width * share.clamp(0.0, 1.0)).max(height), height).paint(Paint::Fill {
                color: color(ink),
                radius,
            }),
        ],
    )
}

fn time(kit: &Kit, clock: &Clock, width: f32) -> Node {
    let style = kit::sized(kit::QUIET, kit::QUIET.size, 600);
    let long = clock.total.is_some_and(|t| t >= 3600);
    let slot = if long { TIME_SLOT + 16.0 } else { TIME_SLOT };
    let room = (width - 2.0 * (slot + touch::SPACE_XS)).max(0.0);
    let said = |text: &str, align| {
        kit.figures(text, style, ON_GLASS)
            .fixed_size(true, true)
            .frame(Some(slot), None, align)
            .a11y_hidden()
    };
    let left = clock.total.map(|t| t.saturating_sub(clock.elapsed));
    // A minus sign, not a hyphen.
    let left = left.map_or(String::new(), |s| format!("\u{2212}{}", clock_text(s)));
    let share = f32::from(clock.share) / 1000.0;
    let drawn = if clock.total.is_some() { share } else { 0.0 };
    let seek = kit::tall(line(room, drawn, ON_GLASS, TRACK), TOUCH, Alignment::CENTER)
        .on_tap_silent(kit.on(SEEK, Do::Slide))
        .cursor(swiftly_ui::Cursor::Pointer)
        .a11y(
            swiftly_ui::a11y::A11yNode::new(
                SEEK,
                swiftly_ui::a11y::Role::Slider,
                swiftly_l10n::tr("Abspielstelle"),
            )
            .with_value(clock_text(clock.elapsed))
            .with_range(
                f64::from(clock.elapsed),
                0.0,
                f64::from(clock.total.unwrap_or(0)),
            ),
        )
        .key(SEEK);
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_XS),
        vec![
            said(&clock_text(clock.elapsed), Alignment::LEADING),
            seek,
            said(&left, Alignment::TRAILING),
        ],
    )
    .frame(Some(width), Some(TOUCH), Alignment::CENTER)
}

/// As under the phone's transport: lyrics, queue, device. A second click leads back to the song.
fn trailing(kit: &Kit, m: &MainShown, rules: BarRules) -> Node {
    let open = m.side.as_ref().map(|s| s.pane);
    let pane = |key: &str, glyph: &str, label: &str, pane: Pane| {
        let on = open == Some(pane);
        kit.bar_glyph(key, (glyph, RIGHT), (BOX, TOUCH), label, on, Do::Pane(pane))
    };
    let mut parts = vec![
        pane(
            "player-lyrics",
            "mic-vocal",
            swiftly_l10n::tr("Songtext"),
            Pane::Lyrics,
        ),
        pane(
            "player-queue",
            "list-music",
            swiftly_l10n::tr("Warteschlange"),
            Pane::Queue,
        ),
        devices(kit, m.elsewhere.as_ref(), rules.named),
    ];
    // How loud another device is, is set there.
    let level = m.elsewhere.is_none();
    if level && rules.slider {
        parts.push(Node::hstack(
            Align::Center,
            Some(0.0),
            vec![
                mute(kit, m.volume, false),
                track(kit, m.volume, m.louder, SLIDER),
            ],
        ));
    } else if level {
        parts.push(mute(kit, m.volume, true));
    }
    Node::hstack(Align::Center, Some(RIGHT_GAP), parts).padding(kit::insets(
        0.0,
        0.0,
        0.0,
        BUTTONS_TRAIL,
    ))
}

/// The button of the devices: the glyph, and with room the name; in the accent while the music plays elsewhere.
fn devices(kit: &Kit, elsewhere: Option<&Elsewhere>, named: bool) -> Node {
    let word = swiftly_l10n::tr("Abspielen auf");
    let (glyph, name, ink) = match elsewhere {
        Some(device) => (device.glyph, device.name.as_str(), kit::accent()),
        None => ("monitor", HERE, tone::TEXT_SECONDARY),
    };
    let label = match elsewhere {
        Some(_) => t_args("%@, Abspielen auf", &[Arg::Str(name.to_owned())]),
        None => word.to_owned(),
    };
    let mut parts = vec![kit.icon(glyph, RIGHT, ink)];
    if named {
        let style = kit::sized(kit::QUIET, kit::QUIET.size, 600);
        let wide = kit.wide(name, style).ceil().min(DEVICE_MOST);
        parts.push(
            kit.text(name, style, ink, 1)
                .frame(Some(wide), None, Alignment::LEADING),
        );
    }
    let body = kit::tall(
        Node::hstack(Align::Center, Some(touch::SPACE_SM), parts).padding(kit::insets(
            0.0,
            touch::SPACE_SM,
            0.0,
            touch::SPACE_SM,
        )),
        BOX,
        Alignment::CENTER,
    );
    kit.pressable(body, DEVICES, &label, BOX / 2.0, Do::Devices)
        .press_style(PressStyle::Text)
        .help(word)
}

/// The loudspeaker. `raises`: it stands alone, and the pointer on it brings up the slider.
fn mute(kit: &Kit, v: vm::VolumePart, raises: bool) -> Node {
    let label = if v.muted {
        swiftly_l10n::tr("Ton an")
    } else {
        swiftly_l10n::tr("Ton aus")
    };
    let speaker = if raises {
        // Its hint would lie over the slider.
        let glyph = kit::boxed(kit.icon("speaker-high", RIGHT, ON_GLASS), BOX, TOUCH);
        kit.pressable(glyph, MUTE, label, TOUCH / 2.0, Do::Mute)
            .press_style(PressStyle::Text)
            .on_hover(kit.hovers.on(MUTE))
    } else {
        kit.bar_glyph(
            MUTE,
            ("speaker-high", RIGHT),
            (BOX, TOUCH),
            label,
            false,
            Do::Mute,
        )
    };
    if v.muted {
        speaker.opacity(touch::STATE_DISABLED_OPACITY, kit::STILL)
    } else {
        speaker
    }
}

/// The line of the volume with its knob. `says`: the number stands over the knob, while the volume changes.
fn track(kit: &Kit, v: vm::VolumePart, says: bool, width: f32) -> Node {
    let ink = if v.muted {
        tone::TEXT_TERTIARY
    } else {
        ON_GLASS
    };
    let at = (width - KNOB) * (v.volume as f32).clamp(0.0, 1.0);
    let knob = Node::rect(color(ink), KNOB / 2.0).frame(Some(KNOB), Some(KNOB), Alignment::CENTER);
    let share = (v.volume.clamp(0.0, 1.0) * 100.0).round();
    let style = kit::sized(kit::QUIET, kit::QUIET.size, 600);
    let number = kit
        .figures(&format!("{share:.0} %"), style, ink)
        .fixed_size(true, true)
        .frame(Some(PERCENT.0), Some(PERCENT.1), Alignment::CENTER)
        .opacity(if says { 1.0 } else { 0.0 }, swiftly_ui::feel::select())
        .a11y_hidden()
        .key("player-percent");
    let middle = TOUCH / 2.0;
    Node::zstack(
        Alignment::TOP_LEADING,
        vec![
            kit::at(
                line(width, (at + KNOB / 2.0) / width, ink, LEVEL),
                0.0,
                middle - LEVEL / 2.0,
            ),
            kit::at(knob, at, middle - KNOB / 2.0),
            kit::at(
                number,
                at + (KNOB - PERCENT.0) / 2.0,
                middle - PERCENT_RISE - PERCENT.1 / 2.0,
            ),
        ],
    )
    .frame(Some(width), Some(TOUCH), Alignment::TOP_LEADING)
    .on_tap_silent(kit.on(VOLUME, Do::Slide))
    .cursor(swiftly_ui::Cursor::Pointer)
    .a11y(
        swiftly_ui::a11y::A11yNode::new(
            VOLUME,
            swiftly_ui::a11y::Role::Slider,
            swiftly_l10n::tr("Lautstärke"),
        )
        .with_value(format!("{share:.0} %"))
        .with_range(v.volume, 0.0, 1.0),
    )
    .key(VOLUME)
}

/// The slider over the loudspeaker, where the bar has no room for it: the node, and its place from the bar's upper left
/// corner.
pub(crate) fn raised(kit: &Kit, m: &MainShown, lay: &Layout) -> Option<(Node, f32, f32)> {
    if lay.bar.slider || !m.loud || m.elsewhere.is_some() {
        return None;
    }
    let width = SLIDER_OVER + 2.0 * touch::SPACE_LG;
    let trail = if lay.bar.capsule { 0.0 } else { BUTTONS_TRAIL };
    let node = track(kit, m.volume, m.louder, SLIDER_OVER)
        .frame(Some(width), Some(TOUCH), Alignment::CENTER)
        .background(
            kit::player_glass(width, TOUCH, TOUCH / 2.0),
            Alignment::CENTER,
        )
        .on_tap_silent(swiftly_ui::Action::from("player-raised-ground"))
        .on_hover(kit.hovers.on(RAISED))
        .reveal_as(RAISED);
    Some((
        node,
        lay.bar_width - trail - width,
        -TOUCH - touch::SPACE_SM,
    ))
}

/// Cover, title and artist of the capsule: one button, which opens the column over the page.
fn whole(kit: &Kit, m: &MainShown, side: f32) -> Node {
    let now = &m.now;
    let mut lines = vec![kit.text(&now.title, kit::TITLE, ON_GLASS, 1)];
    let device = m.elsewhere.as_ref().map(|e| &e.name);
    if let Some(under) = device.or(now.artist.as_ref()).filter(|a| !a.is_empty()) {
        lines.push(kit.text(under, kit::QUIET, tone::TEXT_SECONDARY, 1));
    }
    let body = Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            cover(kit, m, side, touch::RADIUS_SMALL),
            Node::vstack(Align::Start, Some(0.0), lines).layout_priority(1.0),
        ],
    );
    let label = tile::spoken(&now.title, now.artist.as_deref());
    kit.pressable(
        body,
        "player-song",
        &label,
        touch::RADIUS_SMALL,
        Do::LastPane,
    )
    .press_style(PressStyle::Text)
}

fn capsule(kit: &Kit, m: &MainShown, w: f32) -> Node {
    const SIDE: f32 = 32.0;
    let level = m.elsewhere.is_none();
    // The loudspeaker beside it has the same height.
    let own = if level {
        (w - metric::CAPSULE - touch::SPACE_SM).max(0.0)
    } else {
        w
    };
    let parts = Node::hstack(
        Align::Center,
        Some(0.0),
        vec![
            whole(kit, m, SIDE).layout_priority(1.0),
            Node::rest(),
            play(kit, m, SKIP),
            next(kit),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_LG));
    let song = glass(parts, own, metric::CAPSULE, metric::CAPSULE / 2.0)
        .on_secondary(kit.on("player-words:menu", Do::PlayerMenu))
        .key(SONG);
    if !level {
        return song;
    }
    let side = metric::CAPSULE;
    let speaker = kit::boxed(mute(kit, m.volume, true), side, side)
        .background(kit::player_glass(side, side, side / 2.0), Alignment::CENTER);
    Node::hstack(Align::Center, Some(touch::SPACE_SM), vec![song, speaker])
}

#[cfg(test)]
mod tests {
    use super::{repeat_glyph, vm};

    #[test]
    fn repeating_one_song_carries_the_one() {
        assert_eq!(repeat_glyph(vm::Repeat::One), "repeat-1");
        assert_eq!(repeat_glyph(vm::Repeat::All), "repeat");
        assert_eq!(repeat_glyph(vm::Repeat::Off), "repeat");
    }
}
