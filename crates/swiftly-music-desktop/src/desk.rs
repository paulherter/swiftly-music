//! The window without the window: takes what the view models say, draws it, and turns input into intents. The winit loop
//! ([`crate::window`]) and the headless pictures ([`crate::proof`]) both drive this one.

mod artist_play;
mod asks;
mod devices;
mod people;
mod server;
mod settings;
mod side;
mod sign_in_headers;
mod support;
mod who;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use swiftly_desktop::field_book::FieldBook;
use swiftly_desktop::hub::{HubSlot, HubSlotExt, ImageHub};
use swiftly_desktop::ime::ImeState;
use swiftly_desktop::look_glow;
use swiftly_desktop::snow::Snow;
use swiftly_desktop::who_cover::WhoCover;
use swiftly_images::{Device, ImageLoader};
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Point, Size};
use swiftly_motion::{NotchGlide, Os, ScrollTuning};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_render::{DrawList, Sources};
use swiftly_text::{TextEditor, TextInputEvent};
use swiftly_ui::a11y::A11yNode;
use swiftly_ui::icons::Icons;
use swiftly_ui::popover::{Anchor, DISMISS, MenuController, MenuEntry, MenuKey, MenuOutcome};
use swiftly_ui::{Action, Cursor, Cx, Env, Idiom, Motion, NavKey, Ui, UiEvent, feel, field};

use crate::connect::{self, Way};
use crate::grounds::{Covers, Grounds};
use crate::looks::Looks;
use crate::metric;
use crate::nav::{Place, Route, Trail};
use crate::net::MusicTransport;
use crate::pages::{Page, Stand};
use crate::sign_in_way;
use crate::steps::Raised;
use crate::stored_covers::ServerPictures;
use crate::tints::{Tints, glow_in, glow_keys};
use crate::view::dialog::DialogShown;
use crate::view::kit::{Dragged, Drags, Hovers, Kit, Spin, Taps};
use crate::view::page::{HeadCovers, PageShown, genre_head};
use crate::view::settings::SettingsDo;
use crate::view::{
    self, AgainShown, Clock, Do, Field, FieldShown, Ground, Held, MainShown, Note, PageIntent,
    SCROLL, Scene, Shown, SignInDo, SignInShown, genre_look, player_bar, sidebar, top_row, tracks,
};
use crate::wire::{Session, SignIn, Wiring};

#[doc(hidden)]
pub use settings::put_header;
pub use who::asks;

/// The longest wait between two looks at the player's time while it runs.
const CLOCK_MOST_MS: f64 = 1000.0;

/// How finely the time line moves: so many pixels at once, and never sooner than after this wait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockPace {
    px: f64,
    least_ms: f64,
}

impl ClockPace {
    /// The Mac looks ten times a second.
    pub const SMOOTH: Self = Self {
        px: 0.5,
        least_ms: 100.0,
    };
    /// Without a graphics card every picture costs the processor.
    pub const SPARING: Self = Self {
        px: 2.0,
        least_ms: 250.0,
    };
}
/// The quiet shapes of a loading page: they come after this wait, then stand at least this long (`WideHold`).
const SHAPES_AFTER_MS: f64 = 300.0;
const SHAPES_LEAST_MS: f64 = 500.0;
/// The glow follows the scroll in steps of this many points.
const GLOW_STEP: u16 = 12;
/// A page at rest (`WideTopFade`).
const AT_REST: f64 = 4.0;
/// How long fractional wheel lines keep meaning a touchpad.
const PRECISE_MS: f64 = 250.0;
/// The number of the volume stays this long after its last step.
const LEVEL_MS: f64 = 1000.0;
/// The wheel over the volume, as in the player: a notch, how many count at once, and the points of a touchpad for one.
const LOUDER: f64 = 0.05;
const LOUDER_AT_ONCE: f32 = 3.0;
const LOUDER_POINTS: f32 = 24.0;
/// Old hits dim only when the new ones take longer than a blink.
const DIM_AFTER_MS: f64 = 200.0;
/// The next part of a list is asked for this many windows before its end.
const AHEAD: f64 = 2.0;
/// A held song near the upper or lower edge moves the list, this fast.
const EDGE: f32 = 40.0;
const EDGE_SPEED: f64 = 600.0;

/// The interface at `os_scale` pixels per window point: pixels per layout point.
pub fn ui_scale(os_scale: f32) -> f32 {
    os_scale * swiftly_desktop::desk::render_factor()
}

/// The quiet shapes of a page that loads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shapes {
    waits_since: Option<f64>,
    shown_since: Option<f64>,
}

impl Shapes {
    /// Whether the shapes stand at `now`, for a page that `waits` or has its content.
    pub fn at(&mut self, waits: bool, now: f64) -> bool {
        if waits {
            let since = *self.waits_since.get_or_insert(now);
            if self.shown_since.is_none() && now - since >= SHAPES_AFTER_MS {
                self.shown_since = Some(now);
            }
        } else {
            self.waits_since = None;
            if self.shown_since.is_some_and(|t| now - t >= SHAPES_LEAST_MS) {
                self.shown_since = None;
            }
        }
        self.shown_since.is_some()
    }

    /// When the answer of [`Shapes::at`] can change without news.
    pub fn next(&self) -> Option<f64> {
        match (self.waits_since, self.shown_since) {
            (Some(t), None) => Some(t + SHAPES_AFTER_MS),
            (None, Some(t)) => Some(t + SHAPES_LEAST_MS),
            _ => None,
        }
    }
}

/// The time line of a player at `position` of `total` seconds, rounded to what can be seen.
fn clock_of(position: f64, total: Option<f64>) -> Clock {
    let total = total.filter(|t| t.is_finite() && *t > 0.0);
    let position = position.clamp(0.0, total.unwrap_or(f64::MAX));
    Clock {
        elapsed: position.floor() as u32,
        total: total.map(|t| t.round() as u32),
        share: total.map_or(0, |t| (position / t * 1000.0).round() as u16),
    }
}

/// How long (ms) the clock at `position` of `total` seconds stays as it is, on a line of `width` pixels: until the next whole
/// second, sooner only where the line would move by more than `pace` allows.
fn clock_wait(position: f64, total: Option<f64>, rate: f64, width: f64, pace: ClockPace) -> f64 {
    if !(position.is_finite() && rate > 0.0) {
        return CLOCK_MOST_MS;
    }
    // A hair past the second, or the old digit is drawn once more.
    let digit = (position.floor() + 1.0 - position) / rate * 1000.0 + 5.0;
    let line = total
        .filter(|t| t.is_finite() && *t > 0.0 && width > 0.0)
        .map_or(CLOCK_MOST_MS, |t| pace.px * t / width / rate * 1000.0);
    let line = if line >= CLOCK_MOST_MS {
        CLOCK_MOST_MS + 5.0
    } else {
        line.max(pace.least_ms)
    };
    digit.min(line)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slider {
    Seek,
    Volume,
}

struct Main {
    /// Whose session this is ([`vm::AccountRow::key`]).
    account: Option<String>,
    session: Session,
    trail: Trail,
    /// The open pages: over the place, and over the search while it is open. The ones under the front stay as they are.
    path: Vec<Stand>,
    found: Vec<Stand>,
    /// The scroll offset of what the search was opened over.
    under_search: f64,
    /// The offset the page in front takes once it is drawn.
    restore: Option<f64>,
    /// The last thing the page in front said about an edit of its playlist.
    edit: vm::EditState,
    /// The running search began at this moment.
    searching_since: Option<f64>,
    asks: asks::Asks,
    server: server::Server,
    /// An artist that was asked to play and still loads.
    artist_play: Option<artist_play::ArtistPlay>,
}

impl Main {
    fn stands(&mut self) -> &mut Vec<Stand> {
        if self.trail.searching() {
            &mut self.found
        } else {
            &mut self.path
        }
    }

    fn front(&self) -> Option<&Stand> {
        if self.trail.searching() {
            self.found.last()
        } else {
            self.path.last()
        }
    }

    fn page(&self, wiring: &Wiring) -> PageShown {
        if let Some(stand) = self.front() {
            return stand.page.shown(&self.session);
        }
        if self.trail.searching() {
            return PageShown::Search(wiring.search(&self.session).view());
        }
        match self.trail.place() {
            Place::Start => PageShown::Start,
            Place::Library => PageShown::Library(wiring.library(&self.session).view()),
        }
    }

    /// An intent for the page in front; one of another kind is dropped.
    fn send(&self, wiring: &Wiring, intent: PageIntent) {
        if let Some(stand) = self.front() {
            stand.page.send(intent);
            return;
        }
        match intent {
            PageIntent::Search(i) if self.trail.searching() => wiring.search(&self.session).send(i),
            PageIntent::Library(i)
                if !self.trail.searching() && self.trail.place() == Place::Library =>
            {
                wiring.library(&self.session).send(i);
            }
            _ => {}
        }
    }

    /// Tells one page from another.
    fn page_key(&self) -> String {
        let front = self.trail.front();
        if self.trail.searching() {
            format!("search/{}/{front:?}", self.found.len())
        } else {
            format!("{:?}/{}/{front:?}", self.trail.place(), self.path.len())
        }
    }
}

/// What the small window asks for.
#[derive(Clone)]
enum Question {
    /// The name of a new playlist.
    New { title: String },
    /// Another name of a playlist: of the one in front, or of `of`.
    Rename {
        title: String,
        button: String,
        of: Option<String>,
    },
    /// Whether the playlist in front goes.
    Delete {
        title: String,
        message: String,
        button: String,
    },
    /// Whether what was loaded goes from this computer, and what takes it away.
    Unload(Box<Do>),
    /// Whether an account leaves this computer.
    SignOut { key: String, server: String },
    /// Whether everything loaded goes from this computer: how much that is.
    RemoveAll { gone: String },
    /// Name and value of one of the user's own headers; `None`: a new one.
    Header { known: Option<String> },
    /// Why a request is declined, if the person says it.
    Decline {
        id: String,
        title: String,
        button: String,
    },
}

/// A song on its way to another place of its playlist.
#[derive(Clone, Copy)]
struct Hold {
    from: usize,
    /// How far under the row's top it was taken.
    grip: f32,
    at: Held,
}

enum Phase {
    SignIn(SignIn),
    Main(Box<Main>),
}

struct Toast {
    note: Note,
    until: f64,
    /// What its button does.
    act: Option<Do>,
}

/// See the module.
pub struct Desk {
    ui: Ui<Shown>,
    kit: Kit,
    menu: Rc<RefCell<MenuController>>,
    menu_seen: u64,
    phase: Phase,
    tints: Tints,
    grounds: Grounds,
    /// What lies behind the page; it stays until the next page knows its own.
    ground: Ground,
    question: Option<Question>,
    /// The menu under the profile picture, while it is open.
    people: Option<people::People>,
    /// The marked song the list of playlists stands for, and what takes it out of Lieblingssongs.
    marked: Option<(String, Do)>,
    hold: Option<Hold>,
    /// The column on the right.
    side: side::Column,
    about_open: bool,
    /// The slider over the loudspeaker.
    loud: Raised,
    /// The volume as it was drawn last, and until when its number stands over the knob.
    level: (Option<f64>, f64),
    /// Where the wheel brought the volume, and until when the next turn goes on from there.
    turned_to: Option<(f64, f64)>,
    /// The list of the devices, while it is open.
    devices: Option<devices::Devices>,
    /// The settings, while they are open.
    settings: Option<Box<settings::Settings>>,
    fields: FieldBook<Field>,
    shapes: Shapes,
    pace: ClockPace,
    toast: Option<Toast>,
    /// The list the last songs were taken out of: the way back works on another page too.
    robbed: Option<vm::TrackListVm<MusicTransport>>,
    /// The notice that was shown last, so that one the core keeps is not shown again and again.
    told: Option<String>,
    /// The same for why the song does not play: the core keeps that until something plays, and other notices must get past it.
    told_error: Option<String>,
    drag: Option<(Slider, f32)>,
    pointer: (f32, f32),
    pressed: bool,
    /// Counts the presses that make a double and a triple click.
    clicks: field::Clicks,
    /// The mouse went down on a text field.
    text_press: Option<TextPress>,
    /// Shift is held.
    shift: bool,
    notch: (NotchGlide, NotchGlide),
    precise_until: f64,
    scrolled: u16,
    faded: bool,
    /// The last frame.
    drawn_at: f64,
    /// Something outside the view models changed: another frame is due.
    dirty: bool,
    size: Size,
    /// "Wer hört?", from the start until it has faded away.
    who: Option<WhoCover>,
    /// The way through the sign-in, and the step it saw last.
    way: sign_in_way::Way,
    way_step: Option<vm::SignInStep>,
    /// The card on Start about a sign-in that has run out.
    expired_card: sign_in_way::ExpiredCard,
    /// "Erneut versuchen" of the page in front.
    trial: server::Trial,
    /// The own headers entered under the address.
    way_headers: sign_in_headers::WayHeaders,
    /// The page of the sign-in that was drawn last.
    sign_in_page: Option<sign_in_way::Page>,
    /// The Quick Connect code on the window (a secret: it is never logged).
    code: String,
    looks: Looks,
    snow: Snow,
    /// The support window and the hint on Start.
    #[cfg(feature = "share")]
    support: support::Support,
    /// Last: the view models above run on its runtime.
    wiring: Wiring,
}

impl Desk {
    /// A desk of `size` layout points at `scale` pixels per layout point, over the stores the wiring opened.
    pub fn new(size: Size, scale: f32, cx: Cx, wiring: Wiring) -> Self {
        let looks = wiring.looks();
        looks.apply();
        let pane = wiring.pane();
        let icons = Icons::new(&cx, scale);
        let disk = ServerPictures::new(
            swiftly_desktop::live::image_disk_cache(Device::Mac),
            wiring.transport.covers().clone(),
        );
        let loader = ImageLoader::new(
            Arc::new(wiring.transport.clone()),
            Some(Arc::new(disk)),
            Device::Mac,
        );
        // The grounds take their rooms first: the hub plans with what is left of the picture page.
        let grounds = Grounds::new(&cx, wiring.handle.clone(), wiring.wake());
        let hub = HubSlot::default();
        hub.attach(ImageHub::new(
            Box::new(loader.clone()),
            &cx,
            scale,
            Device::Mac,
        ));
        let kit = Kit {
            cx: cx.clone(),
            icons,
            hub: Rc::clone(&hub),
            taps: Taps::default(),
            hovers: Hovers::default(),
            drags: Drags::default(),
            stored: Rc::new(Cell::new(false)),
            expired: Rc::new(Cell::new(false)),
            online: Rc::new(Cell::new(true)),
            trying: Rc::new(Cell::new(false)),
            spin: Spin::default(),
            waves: view::waves::Waves::default(),
            page_from: Rc::default(),
            page_to: Rc::default(),
            menu_at: Rc::default(),
            scale,
        };
        let menu = Rc::new(RefCell::new(MenuController::new()));
        let phase = first_phase(&wiring);
        let shown = Shown {
            scene: Scene::SignIn(Rc::new(SignInShown {
                view: wiring.sign_in().vm.view(),
                page: sign_in_way::Page::Services,
                service: None,
                known: false,
                again: None,
                busy: false,
                last_code: String::new(),
                address: FieldShown {
                    text: String::new(),
                    edit: None,
                    bare: false,
                },
                name: FieldShown {
                    text: String::new(),
                    edit: None,
                    bare: false,
                },
                password: FieldShown {
                    text: String::new(),
                    edit: None,
                    bare: false,
                },
                advanced: None,
            })),
            place: None,
            #[cfg(feature = "share")]
            support: None,
            pictures: 0,
            toast: None,
            menu: 0,
            spin: 0,
        };
        let env = Env::new(size, scale, Idiom::Desktop);
        let ui = stage(&kit, &menu, shown, env, cx);
        let fields = FieldBook::new()
            .add(Field::Search, TextEditor::single_line())
            .add(Field::Address, TextEditor::single_line())
            .add(Field::Name, TextEditor::single_line())
            .add(Field::Password, TextEditor::single_line().password())
            .add(Field::Question, TextEditor::single_line())
            .add(Field::Code, TextEditor::single_line())
            .add(Field::HeaderName, TextEditor::single_line())
            .add(Field::HeaderValue, TextEditor::single_line().password());
        let mut desk = Self {
            ui,
            kit,
            menu,
            menu_seen: 0,
            phase,
            tints: Tints::new(wiring.core.clone(), loader),
            grounds,
            ground: Ground::Plain,
            question: None,
            marked: None,
            people: None,
            hold: None,
            side: side::Column::showing(pane),
            about_open: false,
            loud: Raised::default(),
            level: (None, 0.0),
            turned_to: None,
            devices: None,
            settings: None,
            fields,
            shapes: Shapes::default(),
            pace: ClockPace::SMOOTH,
            toast: None,
            robbed: None,
            told: None,
            told_error: None,
            drag: None,
            pointer: (-1.0, -1.0),
            pressed: false,
            clicks: field::Clicks::default(),
            text_press: None,
            shift: false,
            notch: (NotchGlide::default(), NotchGlide::default()),
            precise_until: 0.0,
            scrolled: 0,
            faded: false,
            drawn_at: 0.0,
            dirty: true,
            size,
            who: None,
            way: sign_in_way::Way::default(),
            way_step: None,
            expired_card: sign_in_way::ExpiredCard::default(),
            trial: server::Trial::default(),
            way_headers: sign_in_headers::WayHeaders::default(),
            sign_in_page: None,
            code: String::new(),
            looks,
            snow: Snow::default(),
            #[cfg(feature = "share")]
            support: support::Support::default(),
            wiring,
        };
        desk.ui
            .set_scroll_tuning(ScrollTuning::for_os(Os::current()));
        desk.ask_who_listens();
        desk
    }

    /// The icons read the scale from the shared services, the pictures are cut again for it.
    fn rescale(&mut self, scale: f32) {
        if (scale - self.kit.scale).abs() <= f32::EPSILON {
            return;
        }
        self.kit.scale = scale;
        self.kit.cx.scale.set(scale);
        let old = self.kit.hub.borrow().clone();
        self.kit.hub.attach(ImageHub::next(
            old,
            Box::new(self.tints.loader()),
            &self.kit.cx,
            scale,
            Device::Mac,
        ));
    }

    /// The desk has another size or scale.
    pub fn resize(&mut self, size: Size, scale: f32) {
        self.rescale(scale);
        self.size = size;
        let mut env = Env::new(size, scale, Idiom::Desktop);
        env.reduce_motion = self.ui.env().reduce_motion;
        self.ui.set_env(env);
        self.resize_who();
        self.close_menu();
        self.close_choice();
    }

    /// How finely the time line moves on this screen.
    pub fn set_pace(&mut self, pace: ClockPace) {
        self.pace = pace;
    }

    /// The system's wish for less motion.
    pub fn set_reduce_motion(&mut self, on: bool) {
        let mut env = *self.ui.env();
        env.reduce_motion = on;
        self.ui.set_env(env);
        self.resize_who();
    }

    fn less_motion(&self) -> bool {
        self.ui.env().reduce_motion
    }

    /// Whether it snows on the page in front: on Start, the library and the search themselves, not on what opens from them.
    fn snows(&self) -> bool {
        look_glow::snow_enabled() && matches!(&self.phase, Phase::Main(m) if m.front().is_none())
    }

    /// The snow over the page and its ground, under the head, the column, the player and the menus.
    fn let_it_snow(&mut self, list: &mut DrawList, now: f64) {
        let (Some(from), Some(to)) = (self.kit.page_from.get(), self.kit.page_to.get()) else {
            return self.snow.pause();
        };
        // Without a graphics card a picture for every step of the flakes would take the processor whole.
        self.snow
            .set_still(self.less_motion() || self.pace == ClockPace::SPARING);
        let left = self.layout().left();
        let content = self.snow.paint_under(list, left, to, now);
        // The far flakes come in right over the ground of the window: the light of the page belongs under them too.
        let ground = from.saturating_sub(1);
        let end = content.start + ground;
        if end <= content.end {
            list.quads_mut()[1..end].rotate_right(ground);
        }
    }

    /// The window has the keyboard, or another one does: behind others the snow stands.
    pub fn set_active(&mut self, on: bool) {
        self.snow.focus(on);
    }

    /// The waves of the running song move: something is heard, less motion is not asked for, and a graphics card draws.
    /// Without one thirty pictures a second would take the processor whole.
    fn waves_run(&self) -> bool {
        self.pace != ClockPace::SPARING
            && !self.less_motion()
            && self.session().is_some_and(|s| s.heard().now.playing)
    }

    /// Whether an account is signed in.
    pub fn signed_in(&self) -> bool {
        matches!(self.phase, Phase::Main(_))
    }

    /// Where the sign-in stands; `None` in the signed-in app.
    pub fn sign_in_step(&self) -> Option<vm::SignInStep> {
        match &self.phase {
            Phase::SignIn(s) => Some(s.vm.view().step),
            Phase::Main(_) => None,
        }
    }

    /// Fonts and pictures, for the caption strip.
    pub(crate) fn cx(&self) -> &Cx {
        &self.kit.cx
    }

    /// Pixels per layout point.
    pub fn scale(&self) -> f32 {
        self.kit.scale
    }

    /// The host, for the proofs and tests.
    pub fn wiring(&self) -> &Wiring {
        &self.wiring
    }

    /// The view models of the signed-in app.
    pub fn session(&self) -> Option<&Session> {
        match &self.phase {
            Phase::Main(m) => Some(&m.session),
            Phase::SignIn(_) => None,
        }
    }

    // ---- frames ----------------------------------------------------------------------------------------------

    /// The picture at `now` milliseconds.
    pub fn frame(&mut self, now: f64) -> DrawList {
        self.dirty = false;
        self.kit.hub.frame(now);
        self.glide(now);
        self.follow_account(now);
        self.follow_settings(now);
        #[cfg(feature = "share")]
        self.follow_support(now);
        self.tell_playing();
        self.follow_edits(now);
        self.follow_requests(now);
        self.follow_server(now);
        self.trial.follow(now);
        self.follow_artist_play(now);
        self.follow_devices(now);
        self.drag_on(now);
        self.tend_column(now);
        self.drawn_at = now;
        self.kit.waves.follow(now, self.waves_run());
        let shown = self.shown(now);
        self.ui.set_parts(shown);
        let mut list = self.ui.frame(now);
        if let Phase::Main(m) = &mut self.phase
            && let Some(at) = m.restore.take()
            && at > 0.0
        {
            // The page that comes back stands where it was left, from its first picture on.
            let delta = at - self.page_offset();
            if self.ui.scroll_key_with(SCROLL, delta, Motion::Instant, now) {
                list = self.ui.frame(now);
            }
        }
        if self.follow_lyrics(now) | self.settle_column(now) {
            list = self.ui.frame(now);
        }
        self.kit.hub.finish(&mut list);
        self.drain(now);
        self.settle_text_press(now);
        self.follow_scroll();
        if self.snows() {
            self.let_it_snow(&mut list, now);
        } else {
            self.snow.pause();
        }
        self.draw_who(&mut list, now);
        list
    }

    /// Whether the next frame is wanted at once.
    pub fn needs_frame(&self) -> bool {
        self.dirty
            || self.ui.needs_frame()
            || self.kit.hub.busy()
            || self.notch.0.is_active()
            || self.notch.1.is_active()
            || (self.hold.is_some() && self.edge_pull() != 0.0)
            || self.queue_pull() != 0.0
            || self.support_moves()
    }

    /// See the function of this name; the player as it stands now.
    fn clock_wait(&self) -> f64 {
        let Some(s) = self.session() else {
            return CLOCK_MOST_MS;
        };
        let now = Arc::clone(&s.heard().now);
        let a = &now.anchor;
        let position = a.pos + a.rate * (s.player.mono_now() - a.mono_at);
        let width = self
            .ui
            .frame_of(crate::view::player_bar::SEEK)
            .map_or(0.0, |f| f64::from(f[2] * self.kit.scale));
        clock_wait(position, now.duration, a.rate, width, self.pace)
    }

    /// The next moment (ms) a frame is due although nothing asks for one.
    pub fn next_wake(&self, now: f64) -> Option<f64> {
        let mut at = self.shapes.next();
        let mut sooner = |t: f64| at = Some(at.map_or(t, |a: f64| a.min(t)));
        if let Some(t) = &self.toast {
            sooner(t.until);
        }
        if let Some(t) = self.side.next(now) {
            sooner(t);
        }
        if let Some(t) = self.kit.waves.next(now) {
            sooner(t);
        }
        if let Some(t) = self.snow.wake(now) {
            sooner(t);
        }
        if let Some(t) = self.trial.next(now) {
            sooner(t);
        }
        if self.level.1 > now {
            sooner(self.level.1);
        }
        if let Some(t) = self.loud.next(now) {
            sooner(t);
        }
        if let Some(t) = self.devices.as_ref().and_then(|d| d.next(now)) {
            sooner(t);
        }
        if !self.less_motion() {
            if self.kit.spin.runs() {
                sooner(self.kit.spin.next(now));
            }
            if self.devices.as_ref().is_some_and(devices::Devices::turns) {
                sooner(Spin::next_ring(now));
            }
        }
        if let Phase::Main(m) = &self.phase
            && let Some(t) = m.asks.next()
        {
            sooner(t);
        }
        if let Phase::Main(m) = &self.phase
            && let Some(t) = m.server.next()
        {
            sooner(t);
        }
        if let Some(t) = self.settings.as_ref().and_then(|s| s.next()) {
            sooner(t);
        }
        #[cfg(feature = "share")]
        for t in [self.support.next(now), self.support_waits(now)]
            .into_iter()
            .flatten()
        {
            sooner(t);
        }
        if let Some(f) = self.fields.focused().and_then(|k| self.fields.state(k)) {
            sooner(field::next_blink_at(now, f.last_input_ms));
        }
        if let Some(s) = self.session()
            && s.heard().now.playing
        {
            sooner(now + self.clock_wait());
        }
        if let Phase::Main(m) = &self.phase
            && let Some(t) = m.searching_since
            && now < t + DIM_AFTER_MS
        {
            sooner(t + DIM_AFTER_MS);
        }
        // A tooltip that is about to show.
        if self.ui.visible_tooltip(now).is_none()
            && self
                .ui
                .visible_tooltip(now + swiftly_ui::feel::TOOLTIP_DELAY_MS)
                .is_some()
        {
            sooner(now + swiftly_ui::feel::TOOLTIP_DELAY_MS);
        }
        at
    }

    /// Runs `f` with the pages of glyphs and pictures the list of the last frame points into.
    pub fn with_sources<R>(&self, f: impl FnOnce(&Sources) -> R) -> R {
        let text = self.kit.cx.text.borrow();
        let images = self.kit.cx.images.borrow();
        f(&Sources {
            glyphs: Some(&text.atlas),
            images: Some(&images.page),
        })
    }

    /// The program that runs is signed in or not, and as whom: the scene follows the core.
    fn follow_account(&mut self, now: f64) {
        let signed_in = self.wiring.core.accounts().signed_in();
        match (&self.phase, signed_in) {
            (Phase::SignIn(_), true) => {
                self.fields.set_text(Field::Password, "");
                self.fields.blur(now);
                self.phase = main_phase(&self.wiring);
                self.shapes = Shapes::default();
                self.start_way(sign_in_way::Way::default());
            }
            (Phase::Main(_), false) => {
                self.phase = Phase::SignIn(self.wiring.sign_in());
                self.forget_account();
                self.close_settings(now);
                self.start_way(sign_in_way::Way::default());
            }
            // Another account took over: nothing of the one before may stay on the screen.
            (Phase::Main(m), true) => {
                let active = active_account(&self.wiring);
                if active.is_some() && active != m.account {
                    self.phase = main_phase(&self.wiring);
                    self.fields.blur(now);
                    self.forget_account();
                }
            }
            _ => {}
        }
    }

    /// What the desk itself kept of the account that went.
    fn forget_account(&mut self) {
        self.shapes = Shapes::default();
        self.trial = server::Trial::default();
        self.expired_card = sign_in_way::ExpiredCard::default();
        self.fields.set_text(Field::Search, "");
        self.question = None;
        self.hold = None;
        // Its list was of the devices of the account that went.
        if self.devices.take().is_some() {
            self.close_menu();
        }
        self.side = side::Column::showing(self.wiring().pane());
        self.ground = Ground::Plain;
    }

    /// The page in front marks the song that plays.
    fn tell_playing(&mut self) {
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let track = m.session.player.now().track_id.clone();
        if let Some(stand) = m.stands().last_mut()
            && stand.told.as_ref() != Some(&track)
        {
            stand.told = Some(track.clone());
            stand.page.set_playing(track);
        }
    }

    /// What came of making, changing and deleting playlists: a note, and the sidebar's list anew.
    fn follow_edits(&mut self, now: f64) {
        use vm::{EditState, PlaylistEditScreen};
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let refresh = |m: &Main| m.session.shelf.send(vm::LibraryIntent::Refresh);
        let edit = match m.page(&self.wiring) {
            PageShown::Tracks(v) => v.edit,
            _ => EditState::Idle,
        };
        let before = std::mem::replace(&mut m.edit, edit);
        if before == EditState::Saving && edit != EditState::Saving {
            refresh(m);
        }
        let said = match &m.session.edit.view().screen {
            PlaylistEditScreen::Done { message } => {
                refresh(m);
                Some(message.clone())
            }
            PlaylistEditScreen::Offline { message } | PlaylistEditScreen::Failed { message } => {
                Some(message.clone())
            }
            _ => None,
        };
        if said.is_some() {
            m.session.edit.send(vm::PlaylistEditIntent::Close);
        }
        if let Some(text) = said {
            self.say(text, None, now);
        }
        if edit == EditState::Deleted && before != EditState::Deleted {
            self.back();
        }
    }

    /// A note at the top; with `act` it has a button with that word.
    fn say(&mut self, text: String, act: Option<(&'static str, Do)>, now: f64) {
        let (word, act) = act.unzip();
        self.toast = Some(Toast {
            until: now + swiftly_ui::components::toast_ms(&text),
            note: Note {
                text,
                action: word.map(str::to_owned),
            },
            act,
        });
        self.dirty = true;
    }

    fn shown(&mut self, now: f64) -> Shown {
        self.tints.begin();
        self.grounds.begin();
        let sign_in = match &self.phase {
            Phase::SignIn(s) => Some(s.vm.view()),
            Phase::Main(_) => None,
        };
        let scene = match sign_in {
            Some(view) => Scene::SignIn(Rc::new(self.sign_in_fields(view, now))),
            None => self.main_shown(now),
        };
        Shown {
            scene,
            place: self.settings_shown(now),
            #[cfg(feature = "share")]
            support: self.support_shown(),
            pictures: self.kit.hub.stamp(),
            toast: self.toast_text(now),
            menu: self.menu_seen,
            spin: self.kit.spin.turn(now, self.less_motion()),
        }
    }

    /// The sign-in with its fields, wherever it stands; the keyboard goes along with its steps.
    fn sign_in_fields(&mut self, view: Arc<vm::SignInView>, now: f64) -> SignInShown {
        let before = self.way_step;
        let fresh = self.way.follow(&view, self.fields.text(Field::Name).trim());
        if let Some(address) = &fresh.address {
            self.fields.set_text(Field::Address, address);
        }
        if let Some(name) = &fresh.name {
            self.fields.set_text(Field::Name, name);
        }
        if fresh.no_password {
            self.fields.set_text(Field::Password, "");
            self.mask_password(true);
        }
        self.way_step = Some(view.step);
        let page = self.way.page(&view, self.fields.text(Field::Name).trim());
        if self.sign_in_page.replace(page) != Some(page) {
            self.mask_password(true);
            use sign_in_way::Page;
            match page {
                Page::Address => self.fields.focus(Field::Address, now),
                Page::Name => self.fields.focus(Field::Name, now),
                Page::Password => self.fields.focus(Field::Password, now),
                Page::Waiting | Page::Services | Page::Moved | Page::People | Page::Code => {
                    self.fields.blur(now);
                }
            }
        } else if (before, view.step)
            == (Some(vm::SignInStep::SigningIn), vm::SignInStep::Credentials)
            || (self.way.is_again()
                && (before, view.step)
                    == (Some(vm::SignInStep::Detecting), vm::SignInStep::Address))
        {
            // A failure comes back to the fields as they were typed.
            self.fields.focus(Field::Password, now);
        }
        if fresh.send {
            self.sign_in(SignInDo::Go, now);
            // What came of it is drawn next.
            self.dirty = true;
        }
        match &view.quick_connect {
            Some(quick) => {
                if let Some(code) = &quick.code {
                    self.code.clone_from(code);
                }
            }
            None => self.code.clear(),
        }
        let accounts = self.wiring.core.accounts();
        let who = accounts.active().filter(|_| self.way.is_again());
        let again = who.map(|a| AgainShown {
            name: a.user_name.clone(),
            server: a.server_name.clone(),
            image: a.image_url.clone(),
        });
        SignInShown {
            page,
            again,
            busy: self.way.is_busy(&view),
            service: self.way.service(&view),
            known: self.way.is_known(),
            last_code: self.code.clone(),
            address: self.field_shown(Field::Address),
            name: self.field_shown(Field::Name),
            password: self.field_shown(Field::Password),
            advanced: self.way_headers_shown(),
            view,
        }
    }

    fn password_is_masked(&self) -> bool {
        self.fields
            .state(Field::Password)
            .is_none_or(|f| f.editor.is_password())
    }

    /// The eye of the password field. A new page starts with a masked one.
    fn mask_password(&mut self, on: bool) {
        if let Some(f) = self.fields.state_mut(Field::Password) {
            f.editor.set_password(on);
        }
    }

    fn field_shown(&self, key: Field) -> FieldShown {
        shown_field(&self.fields, key)
    }

    fn main_shown(&mut self, now: f64) -> Scene {
        let slid = self.slid();
        let layout = self.layout();
        #[cfg(feature = "share")]
        let hint = self.hint_shown(now);
        let Phase::Main(m) = &mut self.phase else {
            unreachable!("asked for in the signed-in app only")
        };
        let front = m.trail.front().cloned();
        let page = m.page(&self.wiring);
        let running = matches!(&page, PageShown::Search(v)
            if matches!(v.screen, vm::SearchScreen::Searching { .. }));
        if running {
            m.searching_since.get_or_insert(now);
        } else {
            m.searching_since = None;
        }
        let player = &m.session.player;
        let heard = m.session.heard();
        let part = Arc::clone(&heard.now);
        let rails = m.session.start.rails();
        let status = m.session.start.status();
        let waits = match &page {
            PageShown::Start => {
                matches!(*status, vm::StartStatus::Loading) && rails.rails.is_empty()
            }
            page => page.waits(),
        };
        let shapes = self.shapes.at(waits, now);
        let position = match self.drag {
            Some((Slider::Seek, share)) => f64::from(share) * part.duration.unwrap_or(0.0),
            _ => part.anchor.pos + part.anchor.rate * (player.mono_now() - part.anchor.mono_at),
        };
        let ground = match page.head_covers() {
            // What stood before stands until the page knows its own.
            HeadCovers::Unknown => None,
            HeadCovers::Heart => Some(Ground::Heart),
            HeadCovers::Covers(covers) => {
                let loader = self.tints.loader();
                match self.grounds.of(&covers, &self.kit.cx, &loader) {
                    Some(picture) => Some(Ground::Cover(picture, name_of(&covers))),
                    None if self.grounds.waiting() => None,
                    None => Some(Ground::Plain),
                }
            }
            HeadCovers::Plain => match &page {
                PageShown::Album(_)
                | PageShown::Tracks(_)
                | PageShown::Artist(_)
                | PageShown::Outside(..) => Some(Ground::Plain),
                _ if waits => None,
                page => {
                    let own = self.tints.glow(&page.glow_keys());
                    let own = own.or_else(|| match page {
                        PageShown::Genre(v) => {
                            genre_head(v).map(|h| glow_in(genre_look::tone(&h.name)))
                        }
                        _ => None,
                    });
                    // A page without covers of its own has the light of Start.
                    let light = own.or_else(|| self.tints.glow(&glow_keys(&rails)));
                    // "Startseiten-Schein": off, or in the colour of the look.
                    let worn = swiftly_desktop::look_glow::current();
                    if worn.dynamic {
                        light.map(Ground::Glow)
                    } else if worn.visible() {
                        Some(Ground::Glow(worn))
                    } else {
                        Some(Ground::Plain)
                    }
                }
            },
        };
        if let Some(ground) = ground {
            self.ground = ground;
        }
        let side = self.side.shown(player, &heard, slid, now, layout);
        let volume = m.session.volume();
        let held = matches!(self.drag, Some((Slider::Volume, _)));
        let stored = self.wiring.core.downloads().used_bytes > 0;
        self.kit.stored.set(stored);
        let accounts = self.wiring.core.accounts();
        let expired = accounts.active().is_some_and(|a| a.expired);
        let online = m.session.downloads.online();
        let trying = self.trial.runs();
        self.kit.expired.set(expired);
        self.kit.online.set(online);
        self.kit.trying.set(trying);
        let search = self.fields.state(Field::Search).map_or_else(
            || field::FieldState::new(TextEditor::single_line()).view(top_row::hint(), false, now),
            |f| f.view(top_row::hint(), false, now),
        );
        Scene::Main(Rc::new(MainShown {
            marked: m.trail.marked(),
            front,
            back: m.trail.can_go_back(),
            rails,
            status,
            page,
            page_key: m.page_key(),
            held: self.hold.map(|h| h.at),
            about_open: self.about_open,
            old_hits: m.searching_since.is_some_and(|t| now >= t + DIM_AFTER_MS),
            // While the settings are open, a small window stands over them.
            dialog: if self.settings.is_some() {
                None
            } else {
                dialog_of(
                    self.question.as_ref(),
                    &m.session.edit.view(),
                    self.marked.is_some(),
                    &self.fields,
                )
            },
            people: (self.people.as_ref())
                .and_then(|p| p.shown(&self.wiring, self.ui.frame_of("profile"))),
            #[cfg(feature = "share")]
            hint,
            shelf: m.session.shelf.view(),
            clock: clock_of(position, part.duration),
            volume,
            loud: self.loud.up(now),
            louder: Self::volume_moves(&mut self.level, held, volume.volume, now),
            now: part,
            elsewhere: heard.elsewhere,
            ground: self.ground,
            scrolled: self.scrolled,
            faded: self.faded,
            shapes,
            side,
            sidebar_over: self.side.sidebar,
            stored,
            expired,
            expired_card: self.expired_card.shows(expired),
            online,
            trying,
            asks: m.asks.shown(&m.session, &self.wiring),
            decides: m.asks.decides,
            arrival: m.asks.arrival(&m.session),
            search,
            profile: accounts.active().and_then(|a| a.image_url.clone()),
            person: accounts
                .active()
                .map(|a| a.user_name.clone())
                .unwrap_or_default(),
        }))
    }

    /// Whether the number of the volume stands over the knob: while it is changed, and a moment longer.
    fn volume_moves(level: &mut (Option<f64>, f64), held: bool, volume: f64, now: f64) -> bool {
        if level
            .0
            .replace(volume)
            .is_some_and(|before| (before - volume).abs() > 1e-6)
        {
            level.1 = now + LEVEL_MS;
        }
        held || now < level.1
    }

    /// What went wrong, for a while at the top of the window.
    fn toast_text(&mut self, now: f64) -> Option<Note> {
        let mut act = None;
        let mut error = None;
        let notice = match &self.phase {
            Phase::SignIn(_) => None,
            Phase::Main(m) => {
                let part = m.session.heard().now;
                error.clone_from(&part.error);
                let of_page = m.page(&self.wiring).notice().cloned();
                let away = m.session.connect.notice();
                if let Some(vm::ConnectNotice::NotResponding(_)) = away {
                    act = Some((tr("Hier weiterhören"), Do::PlayHere));
                }
                away.as_ref()
                    .map(connect::words)
                    .or_else(|| part.notice.clone())
                    .or(of_page)
                    .or_else(|| m.session.collection.view().notice.clone())
                    .or_else(|| m.session.shelf.view().notice.clone())
                    .or_else(|| m.session.downloads.vm().view().notice.clone())
                    .or_else(|| {
                        let part = m.asks.shown(&m.session, &self.wiring)?;
                        part.notice.clone()
                    })
            }
        };
        if notice != self.told {
            self.told.clone_from(&notice);
            if let Some(text) = notice {
                self.say(text, act, now);
            }
        }
        if error != self.told_error {
            self.told_error.clone_from(&error);
            if let Some(text) = error {
                self.say(text, None, now);
            }
        }
        if self.toast.as_ref().is_some_and(|t| now >= t.until)
            && self.toast.take().is_some()
            && let Phase::Main(m) = &self.phase
        {
            m.session.connect.send(vm::ConnectIntent::DismissNotice);
            m.session.player.send(vm::PlayerIntent::DismissNotice);
            m.session
                .collection
                .send(vm::CollectionIntent::DismissNotice);
            m.session.shelf.send(vm::LibraryIntent::DismissNotice);
            let downloads = m.session.downloads.vm();
            downloads.send(vm::SmartDownloadsIntent::DismissNotice);
            m.session.requests.send(vm::RequestsIntent::DismissNotice);
            if let Some(read) = m.page(&self.wiring).dismiss() {
                m.send(&self.wiring, read);
            }
        }
        if self.toast.is_none() {
            self.robbed = None;
        }
        self.toast.as_ref().map(|t| t.note.clone())
    }

    fn page_offset(&self) -> f64 {
        self.ui.scroll_of(SCROLL).map_or(0.0, |(at, _, _)| at)
    }

    /// The glow and the run-out under the search field follow the page.
    fn follow_scroll(&mut self) {
        let at = self.page_offset();
        let step = swiftly_desktop::look_glow::scrolled(at) / GLOW_STEP * GLOW_STEP;
        let faded = at > AT_REST;
        if (step, faded) != (self.scrolled, self.faded) {
            (self.scrolled, self.faded) = (step, faded);
            self.dirty = true;
        }
        self.load_more();
    }

    /// Asks for the next part of a list before its end comes into sight.
    fn load_more(&self) {
        let near = |key: &str| {
            self.ui
                .scroll_of(key)
                .is_some_and(|(at, most, view)| view > 0.0 && most - at < AHEAD * view)
        };
        let Phase::Main(m) = &self.phase else {
            return;
        };
        if near(SCROLL)
            && let Some(more) = m.page(&self.wiring).more()
        {
            m.send(&self.wiring, more);
        }
        if near(sidebar::LIST) && PageShown::Library(m.session.shelf.view()).more().is_some() {
            m.session.shelf.send(vm::LibraryIntent::LoadMore);
        }
    }

    // ---- moving a song ---------------------------------------------------------------------------------------

    fn pan(&mut self, action: Action, phase: swiftly_ui::Phase, down: f32) {
        use swiftly_ui::Phase as P;
        let dragged = self.kit.drags.get(action);
        if let Some(Dragged::Queued(entry)) = dragged {
            match phase {
                P::Began => self.lift(entry, self.pointer.1 - down),
                P::Changed => self.follow_lift(),
                P::Ended => self.land(),
                P::Cancelled => {
                    self.side.drop_lift();
                }
            }
            self.dirty = true;
            return;
        }
        match phase {
            P::Began => {
                let row = match dragged {
                    Some(Dragged::Song(row)) => Some(row),
                    _ => None,
                };
                let list = self.ui.frame_of(tracks::LIST);
                let (Some(from), Some([_, top, ..])) = (row, list) else {
                    return;
                };
                let pressed = self.pointer.1 - down;
                self.hold = Some(Hold {
                    from,
                    grip: pressed - top - from as f32 * metric::SONG_ROW,
                    at: Held {
                        from,
                        gap: from,
                        x: 0,
                        y: 0,
                    },
                });
                self.follow_hand();
            }
            P::Changed => self.follow_hand(),
            P::Ended => {
                self.follow_hand();
                if let Some(at) = self.hold.take().map(|h| h.at).filter(|at| at.moves()) {
                    // The core counts the place without the song itself.
                    let to = if at.gap > at.from { at.gap - 1 } else { at.gap };
                    self.send(PageIntent::Tracks(vm::TrackListIntent::MoveSong {
                        from: at.from as u32,
                        to: to as u32,
                    }));
                }
            }
            P::Cancelled => self.hold = None,
        }
        self.dirty = true;
    }

    /// The held song goes to the pointer, and the line to the gap it would fall into.
    fn follow_hand(&mut self) {
        let count = match self.front_page() {
            Some((PageShown::Tracks(v), _)) => match &v.screen {
                vm::TrackListScreen::Loaded { rows, .. } => rows.len(),
                _ => 0,
            },
            _ => 0,
        };
        let list = self.ui.frame_of(tracks::LIST);
        let Some(hold) = &mut self.hold else {
            return;
        };
        let (Some([left, top, ..]), true) = (list, hold.from < count) else {
            self.hold = None;
            return;
        };
        let y = self.pointer.1 - top - hold.grip;
        let gap = ((y + metric::SONG_ROW / 2.0) / metric::SONG_ROW)
            .round()
            .max(0.0) as usize;
        hold.at = Held {
            from: hold.from,
            gap: gap.min(count),
            x: (self.pointer.0 - left) as i16,
            y: y.round() as i32,
        };
    }

    /// Up or down: the held song is near an edge of the page.
    fn edge_pull(&self) -> f64 {
        let y = self.pointer.1;
        if y < metric::TOP_ROOM {
            -1.0
        } else if y > self.size.h - EDGE - metric::EDGE {
            1.0
        } else {
            0.0
        }
    }

    fn drag_on(&mut self, now: f64) {
        let pull = self.edge_pull();
        if self.hold.is_none() || pull == 0.0 {
            return;
        }
        let step = pull * EDGE_SPEED * ((now - self.drawn_at) / 1000.0).clamp(0.0, 0.05);
        self.ui.scroll_key_with(SCROLL, step, Motion::Instant, now);
        self.follow_hand();
    }

    // ---- pointer ---------------------------------------------------------------------------------------------

    /// The pointer is at `(x, y)` layout points.
    pub fn pointer_move(&mut self, x: f32, y: f32, now: f64) {
        self.pointer = (x, y);
        if let Some((who, x, y)) = self.who_under(x, y) {
            who.pointer_move(x, y, now);
            self.dirty = true;
            return;
        }
        if self.drag_text(x, y, now) {
            return;
        }
        if self.pull_slider() {
            return;
        }
        if let Some((slider, _)) = self.drag {
            self.slide(slider);
            return;
        }
        if self.pressed {
            self.ui.touch_move(x, y, now);
        }
        self.ui.pointer_move(x, y, now);
        self.drain(now);
    }

    /// The pointer left the window.
    pub fn pointer_leave(&mut self, now: f64) {
        if let Some(who) = &mut self.who {
            who.pointer_leave(now);
        }
        self.ui.pointer_leave(now);
        self.drain(now);
        self.dirty = true;
    }

    /// The primary button went down or up.
    pub fn press(&mut self, down: bool, now: f64) {
        let (x, y) = self.pointer;
        if let Some((who, x, y)) = self.who_under(x, y) {
            if down {
                who.touch_down(x, y, now);
            } else {
                who.touch_up(x, y, now);
            }
            self.drain_who();
            self.dirty = true;
            return;
        }
        if down {
            self.pressed = true;
            if !self.menu.borrow().is_open() && self.hold_slider(now) {
                return;
            }
            if !self.menu.borrow().is_open()
                && let Some(slider) = self.slider_at(x, y)
            {
                self.slide(slider);
                return;
            }
            if self.press_text(x, y, now) {
                return;
            }
            self.ui.touch_down(x, y, now);
            // A click anywhere else takes the keyboard from the search field.
            if self.signed_in() && self.field_at(x, y).is_none() {
                self.fields.blur(now);
            }
        } else {
            self.pressed = false;
            if self.release_text() {
                return;
            }
            if self.drop_slider(true) {
                return;
            }
            if let Some((slider, share)) = self.drag.take() {
                if slider == Slider::Seek {
                    self.seek_to(share);
                }
                self.dirty = true;
                return;
            }
            self.ui.touch_up(x, y, now);
        }
        self.drain(now);
        self.dirty = true;
    }

    /// The release of a press went somewhere else (the window was moved, or lost the focus).
    pub fn cancel_press(&mut self, now: f64) {
        self.pressed = false;
        self.text_press = None;
        self.drag = None;
        self.hold = None;
        self.side.drop_lift();
        self.drop_slider(false);
        self.ui.touch_cancel(now);
        self.dirty = true;
    }

    /// The secondary button: a menu where there is one.
    pub fn secondary(&mut self, now: f64) {
        if self.who_asks() || self.support_open() || self.close_people() {
            return;
        }
        let (x, y) = self.pointer;
        self.ui.secondary_click(x, y, now);
        self.drain(now);
        self.dirty = true;
    }

    /// The shape of the pointer over what it is on.
    pub fn cursor(&self) -> Cursor {
        if self.who_asks() {
            Cursor::Arrow
        } else {
            self.ui.cursor()
        }
    }

    /// `lines`: a wheel's notches or a touchpad that speaks in lines; else points. Positive `dy` moves the page up.
    pub fn wheel(&mut self, dx: f32, dy: f32, lines: bool, shift: bool, now: f64) {
        if self.pressed || self.menu.borrow().is_open() || self.who_asks() {
            return;
        }
        #[cfg(feature = "share")]
        if self.support_open() && !self.within(view::support::PAGE, self.pointer.0, self.pointer.1)
        {
            return;
        }
        if !self.support_open() && (self.beside_settings() || self.beside_people()) {
            return;
        }
        if self.over_volume() {
            self.turn_volume(dx, dy, lines, now);
            return;
        }
        let (dx, dy) = if shift && dx == 0.0 {
            (dy, 0.0)
        } else {
            (dx, dy)
        };
        if !lines {
            self.scroll_by(-dx, -dy, true, now);
            return;
        }
        let tuning = ScrollTuning::for_os(Os::current());
        let step = tuning.notch(f64::from(self.size.h));
        if self.touchpad_sent(dx, dy, now) {
            self.notch.0.cancel();
            self.notch.1.cancel();
            self.scroll_by(-dx * step as f32, -dy * step as f32, true, now);
            return;
        }
        let ms = tuning.notch_smoothing_ms;
        if dx != 0.0 {
            self.notch.0.push(f64::from(-dx) * step, now, ms);
        }
        if dy != 0.0 {
            self.notch.1.push(f64::from(-dy) * step, now, ms);
        }
        self.dirty = true;
    }

    /// Whether wheel lines come from a touchpad: it sends parts of them.
    fn touchpad_sent(&mut self, dx: f32, dy: f32, now: f64) -> bool {
        let part = |v: f32| v != 0.0 && ((v - v.round()).abs() > 0.01 || v.abs() < 0.5);
        if part(dx) || part(dy) {
            self.precise_until = now + PRECISE_MS;
        }
        now < self.precise_until
    }

    /// Whether the pointer is on the loudspeaker or on its slider, and nothing lies over them.
    fn over_volume(&self) -> bool {
        let (x, y) = self.pointer;
        !self.covered()
            && [player_bar::MUTE, player_bar::VOLUME, player_bar::RAISED]
                .iter()
                .any(|k| self.within(k, x, y))
    }

    /// The wheel over the volume: up is louder. A touchpad moves it without steps.
    fn turn_volume(&mut self, dx: f32, dy: f32, lines: bool, now: f64) {
        let notches = lines && !self.touchpad_sent(dx, dy, now);
        let Some(s) = self.session() else {
            return;
        };
        let at = s.volume();
        let from = match self.turned_to {
            Some((to, until)) if now < until && !at.muted => to,
            _ if at.muted => 0.0,
            _ => at.volume,
        };
        let to = if notches {
            let by = f64::from(dy.clamp(-LOUDER_AT_ONCE, LOUDER_AT_ONCE));
            ((from + by * LOUDER) * 100.0).round() / 100.0
        } else {
            let by = if lines { dy } else { dy / LOUDER_POINTS };
            from + f64::from(by) * LOUDER
        }
        .clamp(0.0, 1.0);
        // Silent stays silent on the way down.
        if dy == 0.0 || (at.muted && to <= 0.0) {
            return;
        }
        s.set_volume(to);
        self.turned_to = Some((to, now + LEVEL_MS));
        self.dirty = true;
    }

    fn glide(&mut self, now: f64) {
        let (dx, dy) = (self.notch.0.take(now) as f32, self.notch.1.take(now) as f32);
        if dx != 0.0 || dy != 0.0 {
            self.scroll_by(dx, dy, false, now);
        }
    }

    fn scroll_by(&mut self, dx: f32, dy: f32, precise: bool, now: f64) {
        let (x, y) = self.pointer;
        if self.settings.is_none() && !self.support_open() {
            if self.beside_lists(x, y) {
                return;
            }
            self.stray_at(x, y, now);
        }
        swiftly_ui::set_precise_wheel(precise);
        self.ui.wheel_scroll(x, y, dx, dy, now);
        swiftly_ui::set_precise_wheel(false);
        self.dirty = true;
    }

    fn within(&self, key: &str, x: f32, y: f32) -> bool {
        self.ui.frame_of(key).is_some_and(|[left, top, w, h]| {
            (left..left + w).contains(&x) && (top..top + h).contains(&y)
        })
    }

    fn slider_at(&self, x: f32, y: f32) -> Option<Slider> {
        // Under a small window or the column the player takes no drag.
        if self.covered() {
            return None;
        }
        let known = self
            .session()
            .is_some_and(|s| s.heard().now.duration.is_some_and(|d| d > 0.0));
        // The buttons of the bar reach into the touch area of the time line, and they win.
        let button = [
            "player-previous",
            "player-play",
            "player-next",
            "player-shuffle",
            "player-repeat",
        ]
        .iter()
        .any(|k| self.within(k, x, y));
        if self.within(player_bar::VOLUME, x, y) {
            Some(Slider::Volume)
        } else if known && !button && self.within(player_bar::SEEK, x, y) {
            Some(Slider::Seek)
        } else {
            None
        }
    }

    /// The knob goes to the pointer. The volume is heard at once, the place in the song at the release.
    fn slide(&mut self, slider: Slider) {
        let key = match slider {
            Slider::Seek => player_bar::SEEK,
            Slider::Volume => player_bar::VOLUME,
        };
        let Some([left, _, w, _]) = self.ui.frame_of(key) else {
            return;
        };
        // The knob of the volume stays on its line whole.
        let edge = match slider {
            Slider::Seek => 0.0,
            Slider::Volume => player_bar::KNOB / 2.0,
        };
        let way = (w - 2.0 * edge).max(1.0);
        let share = ((self.pointer.0 - left - edge) / way).clamp(0.0, 1.0);
        self.drag = Some((slider, share));
        self.turned_to = None;
        if slider == Slider::Volume
            && let Some(s) = self.session()
        {
            s.set_volume(f64::from(share));
        }
        self.dirty = true;
    }

    fn seek_to(&mut self, share: f32) {
        if let Some(total) = self.session().and_then(|s| s.heard().now.duration) {
            self.player(vm::PlayerIntent::Seek(f64::from(share) * total));
        }
    }

    // ---- keyboard --------------------------------------------------------------------------------------------

    /// Whether typed text goes into a field.
    pub fn wants_text(&self) -> bool {
        self.fields.focused().is_some()
    }

    /// Text, a caret key or a clipboard command for the field with the keyboard. Returns whether it was used.
    pub fn text(&mut self, ev: &TextInputEvent, now: f64) -> bool {
        // Who types has the caret already; a press that still waits for its field must not move it.
        self.text_press = self.text_press.take().filter(|p| p.placed);
        let used = self.fields.apply(ev, now).is_some();
        self.dirty |= used;
        if used && self.fields.focused() == Some(Field::Search) {
            self.search_for_field();
        }
        used
    }

    /// The marked part of the field with the keyboard (tests).
    #[doc(hidden)]
    pub fn marked_text(&self) -> Option<String> {
        let state = self.fields.state(self.fields.focused()?)?;
        Some(state.editor.selected_text().to_owned())
    }

    /// Return in a field.
    pub fn submit(&mut self, now: f64) {
        match self.fields.focused() {
            Some(Field::Name) => self.fields.focus(Field::Password, now),
            Some(Field::Address | Field::Password) => {
                self.perform(Do::SignIn(SignInDo::Go), None, now);
            }
            Some(Field::Search) => {
                self.fields.blur(now);
                self.send(PageIntent::Search(vm::SearchIntent::Submit));
            }
            Some(Field::HeaderValue) if self.asks_way_headers() => self.add_way_header(now),
            Some(Field::Question | Field::HeaderValue) => self.answer(now),
            Some(Field::HeaderName) => self.fields.focus(Field::HeaderValue, now),
            Some(Field::Code) => {
                self.perform(Do::Settings(SettingsDo::SendCode), None, now);
            }
            None => {}
        }
        self.dirty = true;
    }

    /// Esc: closes what is open, one thing at a time. Returns whether there was something.
    pub fn escape(&mut self, now: f64) -> bool {
        self.dirty = true;
        if self.who_asks() {
            self.leave_who();
            return true;
        }
        if self.menu.borrow().is_open() {
            self.close_menu();
            return true;
        }
        if self.close_support() || self.close_people() {
            return true;
        }
        if self.hold.take().is_some() || self.side.drop_lift() {
            self.ui.touch_cancel(now);
            return true;
        }
        if self.has_dialog() {
            self.close_dialog(now);
            return true;
        }
        if self.close_choice() {
            return true;
        }
        if self.settings.is_some() {
            return self.back();
        }
        if std::mem::take(&mut self.side.sidebar) {
            return true;
        }
        // Beside the page the column always stands.
        if self.column_over() {
            self.close_column();
            return true;
        }
        let in_search = matches!(&self.phase, Phase::Main(m)
            if m.trail.searching() && m.trail.front().is_none());
        // In the search itself: first the word goes, then the search.
        if in_search && !self.fields.text(Field::Search).is_empty() {
            self.fields.set_text(Field::Search, "");
            self.search_for_field();
            return true;
        }
        if !in_search && self.signed_in() && self.fields.focused().is_some() {
            self.fields.blur(now);
            return true;
        }
        self.back()
    }

    /// One page back, and from the search to where it was opened. Returns whether there was one.
    pub fn back(&mut self) -> bool {
        self.dirty = true;
        // Behind the question nothing moves.
        if self.who_asks() || self.close_support() || self.close_people() {
            return true;
        }
        if self.menu.borrow().is_open() {
            self.close_menu();
            return true;
        }
        if self.has_dialog() {
            self.close_dialog(self.drawn_at);
            return true;
        }
        if self.settings.is_some() {
            let now = self.drawn_at;
            if self.sign_in_back() {
                return true;
            }
            if !self.settings_back(now) {
                self.close_settings(now);
            }
            return true;
        }
        match &mut self.phase {
            Phase::Main(m) => {
                let leaves = m.trail.searching() && m.trail.front().is_none();
                let under = m.stands().last().map(|s| s.left_at);
                if !m.trail.back() {
                    return false;
                }
                if leaves {
                    m.restore = Some(m.under_search);
                    self.leave_search();
                } else {
                    // The trail has not left the search: the same stack.
                    m.stands().pop();
                    m.restore = under;
                }
                self.turned();
                true
            }
            Phase::SignIn(_) => self.sign_in_back(),
        }
    }

    /// One page back in the sign-in, wherever it stands. Returns whether there was one.
    fn sign_in_back(&mut self) -> bool {
        use sign_in_way::Back;
        let Some(s) = self.open_sign_in() else {
            return false;
        };
        let view = s.vm.view();
        let intent = match self.way.back(&view, self.fields.text(Field::Name).trim()) {
            Back::Leave => return false,
            Back::Here => {
                self.fields.set_text(Field::Name, "");
                self.fields.set_text(Field::Password, "");
                return true;
            }
            Back::ChangeAddress => vm::SignInIntent::ChangeAddress,
            Back::Stop => vm::SignInIntent::Reset,
            Back::CancelCode => vm::SignInIntent::CancelQuickConnect,
            Back::LetGo(id) => vm::SignInIntent::ChoosePerson { id },
        };
        if let Some(s) = self.open_sign_in() {
            s.vm.send(intent);
        }
        true
    }

    /// The sign-in that stands: over the whole window, or in the settings.
    fn open_sign_in(&self) -> Option<&SignIn> {
        match (&self.phase, &self.settings) {
            (Phase::SignIn(s), _) => Some(s),
            (Phase::Main(_), Some(settings)) => settings.sign_in(),
            (Phase::Main(_), None) => None,
        }
    }

    /// A new sign-in starts.
    fn start_way(&mut self, way: sign_in_way::Way) {
        self.way = way;
        self.way_step = None;
        self.sign_in_page = None;
        self.forget_way_headers();
    }

    /// The search field takes the keyboard.
    pub fn focus_search(&mut self, now: f64) {
        if self.signed_in() && !self.behind() {
            self.fields.focus(Field::Search, now);
            self.fields.apply(&TextInputEvent::SelectAll, now);
            self.open_search();
            self.dirty = true;
        }
    }

    /// A step between the fields of the sign-in. Returns whether there was a field to go to.
    pub fn next_field(&mut self, back: bool, now: f64) -> bool {
        let to = match (self.fields.focused(), back) {
            (Some(Field::Name), false) => Field::Password,
            (Some(Field::Password), true) => Field::Name,
            (Some(Field::Address), false) if self.asks_way_headers() => Field::HeaderName,
            (Some(Field::HeaderName), true) if self.asks_way_headers() => Field::Address,
            (Some(Field::HeaderName), false) => Field::HeaderValue,
            (Some(Field::HeaderValue), true) => Field::HeaderName,
            _ => return false,
        };
        self.fields.focus(to, now);
        self.dirty = true;
        true
    }

    /// Arrows, Tab and Return: first the open menu, then the focus of the pages.
    pub fn nav_key(&mut self, key: NavKey, down: bool, now: f64) {
        use swiftly_ui::Dir;
        self.dirty = true;
        if let Some(who) = self.who.as_mut().filter(|w| w.open()) {
            who.nav_key(key, down);
            self.drain_who();
            return;
        }
        if self.menu.borrow().is_open() {
            if !down {
                return;
            }
            let key = match key {
                NavKey::Arrow(Dir::Up) | NavKey::ShiftTab => MenuKey::Up,
                NavKey::Arrow(Dir::Down) | NavKey::Tab => MenuKey::Down,
                NavKey::Enter => MenuKey::Enter,
                NavKey::Escape => MenuKey::Escape,
                _ => return,
            };
            let outcome = self.menu.borrow_mut().key(key, now);
            match outcome {
                MenuOutcome::Activate(action) => {
                    self.close_menu();
                    self.tapped(action, None, now);
                    if self
                        .kit
                        .taps
                        .get(action)
                        .as_ref()
                        .is_some_and(devices::stays)
                    {
                        self.devices_menu(now);
                    }
                }
                MenuOutcome::Close => self.close_menu(),
                _ => self.menu_seen += 1,
            }
            return;
        }
        #[cfg(feature = "share")]
        if self.support_key(key, down, now) {
            return;
        }
        if self.people_key(key, down, now) {
            return;
        }
        if self.band_key(key, down) || self.row_key(key, down) {
            return;
        }
        self.ui.nav_key(key, down, now);
        self.drain(now);
    }

    /// Whether the app stands behind a window, a question or a menu: no key and no wheel reaches it there.
    fn behind(&self) -> bool {
        self.who_asks()
            || self.settings.is_some()
            || self.support_open()
            || self.people.is_some()
            || self.menu.borrow().is_open()
            || self.has_dialog()
    }

    /// Whether Space plays and pauses: nothing on the page has the keyboard.
    pub fn space_plays(&self) -> bool {
        self.signed_in() && !self.wants_text() && !self.ui.focus_visible() && !self.behind()
    }

    /// Whether Space does nothing: a window is open and shows no place of the keyboard that it could press.
    pub fn space_rests(&self) -> bool {
        (self.settings.is_some() || self.support_open() || self.has_dialog())
            && !self.ui.focus_visible()
            && !self.menu.borrow().is_open()
    }

    /// An intent for what one hears: the player here, or the device that is controlled.
    pub fn player(&mut self, intent: vm::PlayerIntent) {
        if let Some(s) = self.session() {
            let heard = s.heard();
            let way = if heard.mirrored() {
                connect::way(&intent, heard.now.repeat)
            } else {
                Way::Here
            };
            match way {
                Way::Here => s.player.send(intent),
                Way::There(intent) => s.connect.send(intent),
                Way::Nowhere => {}
            }
        }
        self.dirty = true;
    }

    /// What the input method needs, in layout points.
    pub fn ime(&self, now: f64) -> ImeState {
        let Some(key) = self.fields.focused() else {
            return ImeState::default();
        };
        let area = self.fields.state(key).and_then(|f| {
            let origin = self.ui.frame_of(field::CONTENT_KEY)?;
            let rect = field::candidate_rect(
                &self.kit.cx,
                &f.view("", false, now),
                &top_row::search_look(),
            );
            Some(swiftly_desktop::ime::anchor(origin, rect))
        });
        ImeState {
            allowed: true,
            password: matches!(key, Field::Password | Field::HeaderValue),
            area,
        }
    }

    // ---- accessibility ---------------------------------------------------------------------------------------

    /// What a screen reader gets.
    pub fn a11y_nodes(&self) -> Vec<A11yNode> {
        // The question is modal: it alone is reachable, in the window's points.
        if let Some(who) = self.who.as_ref().filter(|w| w.open()) {
            let mut nodes = who.a11y_nodes();
            who::to_window(&mut nodes);
            return nodes;
        }
        self.ui.a11y_nodes()
    }

    /// A screen reader activates what stands at a layout point.
    pub fn click_at(&mut self, x: f32, y: f32, now: f64) {
        self.pointer = (x, y);
        self.press(true, now);
        self.press(false, now);
    }

    // ---- what a click does -----------------------------------------------------------------------------------

    fn drain(&mut self, now: f64) {
        for event in self.ui.take_events() {
            match event {
                UiEvent::Tap(action) => {
                    self.dirty = true;
                    if action == DISMISS {
                        self.close_menu();
                        continue;
                    }
                    let stays = self
                        .kit
                        .taps
                        .get(action)
                        .as_ref()
                        .is_some_and(devices::stays);
                    if self.menu.borrow().is_open() && !stays {
                        self.close_menu();
                    }
                    self.tapped(action, None, now);
                }
                UiEvent::Secondary { action, x, y } => {
                    self.dirty = true;
                    self.tapped(action, Some(Point::new(x, y)), now);
                }
                #[cfg(feature = "share")]
                UiEvent::Pan {
                    action,
                    phase,
                    translation,
                    velocity,
                } if action == Action::from(view::support::PAN) => {
                    self.leaf(phase, translation.0, velocity.0, now);
                }
                #[cfg(feature = "share")]
                UiEvent::Pan {
                    action,
                    phase,
                    translation,
                    ..
                } if action == Action::from(view::support::TILT) => {
                    self.tilt(phase, translation);
                }
                UiEvent::Pan {
                    action,
                    phase,
                    translation,
                    ..
                } => self.pan(action, phase, translation.1),
                #[cfg(feature = "share")]
                UiEvent::HoverChanged { action, entered }
                    if action == Action::from(view::support::HOVER) =>
                {
                    self.hint_hovered(entered);
                }
                UiEvent::HoverChanged { action, entered } => {
                    let Some(key) = self.kit.hovers.get(action) else {
                        continue;
                    };
                    if key == player_bar::MUTE || key == player_bar::RAISED {
                        self.loud.pointer(key == player_bar::RAISED, entered, now);
                        self.dirty = true;
                    }
                }
                _ => {}
            }
        }
    }

    fn tapped(&mut self, action: Action, at: Option<Point>, now: f64) {
        if let Some(what) = self.kit.taps.get(action) {
            self.perform(what, at, now);
        }
    }

    pub(crate) fn perform(&mut self, what: Do, at: Option<Point>, now: f64) {
        self.dirty = true;
        if artist_play::is_newer(&what) {
            self.forget_artist_play();
        }
        match what {
            Do::Hold | Do::Slide => {}
            Do::Back => {
                self.back();
            }
            Do::Field(key) => self.click_field(key, now),
            Do::Eye => {
                let masked = self.password_is_masked();
                self.mask_password(!masked);
                self.fields.focus(Field::Password, now);
            }
            Do::ClearSearch => {
                self.fields.set_text(Field::Search, "");
                self.fields.focus(Field::Search, now);
                self.search_for_field();
            }
            Do::Recent(term) => {
                self.fields.set_text(Field::Search, &term);
                self.fields.blur(now);
                self.send(PageIntent::Search(vm::SearchIntent::TapRecent { term }));
            }
            Do::SignIn(what) => self.sign_in(what, now),
            Do::SignInAgain => self.sign_in_again(now),
            Do::CloseExpired => self.expired_card.close(),
            Do::TryAgain(what) => {
                let answer = self.trial.begin(now);
                self.wiring.check_connection(0, &answer);
                self.perform(*what, None, now);
            }
            Do::Choose(place) => self.choose(place, now),
            Do::Open(route) => self.open(route),
            Do::Show(route) => self.show(route),
            Do::PageMenu => self.page_menu(),
            Do::SongMenu(of) => self.song_menu(&of, at),
            Do::Artists(artists, line) => self.artists_menu(&artists, &line),
            Do::SortMenu => self.sort_menu(),
            Do::LibraryMenu => self.library_menu(),
            Do::PlayerMenu => self.player_menu(at),
            Do::ShelfSort => self.shelf_sort_menu(),
            Do::Player(intent) => self.player(intent),
            Do::Devices => self.devices_menu(now),
            Do::PlayOn(session) => self.connect(vm::ConnectIntent::PlayOn { session }),
            Do::PlayHere => {
                self.connect(vm::ConnectIntent::PlayHere);
                self.connect(vm::ConnectIntent::DismissNotice);
            }
            Do::TakeOverQueue => self.connect(vm::ConnectIntent::TakeOverSavedQueue),
            Do::DevicesAgain => self.look_again(now),
            Do::Pane(pane) => self.toggle_pane(pane),
            Do::LastPane => self.toggle_column(),
            Do::ClosePane => self.close_column(),
            Do::Sidebar(over) => self.side.sidebar = over,
            Do::Lyric(index) => self.go_to_line(index),
            Do::QueueMenu(entry) => self.queue_menu(entry, at),
            Do::QueueStep(entry, step) => self.step_queued(entry, step),
            Do::SleepMenu => self.sleep_menu(),
            Do::EqualizerMenu => self.equalizer_menu(),
            Do::Settings(what) => self.settings_do(what, now),
            #[cfg(feature = "share")]
            Do::Support(what) => self.support_do(what, now),
            Do::People(open) => self.open_people(open),
            Do::StoredMenu(key) => self.stored_menu(&key, at),
            Do::TileMenu(offer) => self.tile_menu(&offer, at),
            Do::PlayArtist { id, shuffled } => self.play_artist(&id, shuffled),
            Do::Download {
                state,
                load,
                remove,
            } => match state {
                DownloadState::NotLoaded | DownloadState::Failed => self.perform(*load, None, now),
                // What only began stops without a question.
                DownloadState::Waiting | DownloadState::Loading { .. } => {
                    self.perform(*remove, None, now);
                }
                DownloadState::Loaded => self.question = Some(Question::Unload(remove)),
            },
            Do::AboutMore => self.about_open = !self.about_open,
            Do::Link(url) => {
                swiftly_desktop::signin_flows::open_url(&url);
            }
            Do::NewPlaylist => {
                let title = tr("Neue Playlist").to_owned();
                self.ask_name(Question::New { title }, "", now);
            }
            Do::Rename => {
                if let Some(c) = self.controls() {
                    let (title, button) = (c.rename_title, c.rename_button);
                    let question = Question::Rename {
                        title,
                        button,
                        of: None,
                    };
                    self.ask_name(question, &c.name, now);
                }
            }
            Do::RenameThat { id, name } => {
                let question = Question::Rename {
                    title: tr("Umbenennen").to_owned(),
                    button: tr("Sichern").to_owned(),
                    of: Some(id),
                };
                self.ask_name(question, &name, now);
            }
            Do::AskDelete => {
                self.question = self.controls().map(|c| Question::Delete {
                    title: c.delete_title,
                    message: c.delete_message,
                    button: c.delete_label,
                });
            }
            Do::Answer => self.answer(now),
            Do::CloseDialog => self.close_dialog(now),
            Do::RemoveSong(index) => self.remove_song(index, now),
            Do::PutBack(_, songs) => self.put_back(songs),
            Do::Decides(waiting) => {
                if let Phase::Main(m) = &mut self.phase {
                    m.asks.decides = waiting;
                }
            }
            Do::AskDecline { id, title, button } => {
                self.ask_name(Question::Decline { id, title, button }, "", now);
            }
            Do::ArrivalSeen { key, then } => {
                if let Some(s) = self.session() {
                    s.requests.send(vm::RequestsIntent::DismissArrival { key });
                }
                if let Some(then) = then {
                    self.perform(*then, None, now);
                }
            }
            Do::NoteAction => {
                if let Some(act) = self.toast.take().and_then(|t| t.act) {
                    self.perform(act, None, now);
                }
            }
            Do::Marked { id, out } => {
                let ids = vec![id.clone()];
                self.marked = Some((id, *out));
                let subject = vm::AddSubject::Songs { ids };
                self.perform_main(Do::Edit(vm::PlaylistEditIntent::OpenAdd { subject }));
            }
            Do::Unmark => self.unmark(now),
            what => {
                if matches!(what, Do::Edit(vm::PlaylistEditIntent::OpenAdd { .. })) {
                    self.marked = None;
                }
                self.perform_main(what);
            }
        }
    }

    fn unmark(&mut self, now: f64) {
        let marked = self.marked.take();
        self.close_dialog(now);
        let Some((id, out)) = marked else {
            return;
        };
        // The player may have gone on to the next song meanwhile: that one keeps its mark.
        let plays = |s: &crate::wire::Session| {
            let now = &s.heard().now;
            now.favourite && now.track_id.as_deref() == Some(id.as_str())
        };
        if matches!(out, Do::Player(_)) && !self.session().is_some_and(plays) {
            return;
        }
        self.perform(out, None, now);
    }

    fn perform_main(&mut self, what: Do) {
        let Phase::Main(m) = &self.phase else {
            return;
        };
        let started = || m.session.start.send(vm::StartIntent::RecentChanged);
        match what {
            Do::PlayCollection(reference) => {
                self.remember_word();
                m.session.collection.send(vm::CollectionIntent::Run {
                    reference,
                    action: vm::CollectionAction::Play,
                });
                started();
            }
            Do::Collect(reference, action) => {
                let plays = matches!(
                    action,
                    vm::CollectionAction::Shuffle | vm::CollectionAction::Mix
                );
                if plays {
                    self.remember_word();
                }
                let run = vm::CollectionIntent::Run { reference, action };
                m.session.collection.send(run);
                if plays {
                    started();
                }
            }
            Do::Page(intent) => m.send(&self.wiring, intent),
            Do::PagePlay(intent) => {
                self.remember_word();
                m.send(&self.wiring, intent);
                started();
            }
            Do::Edit(intent) => m.session.edit.send(intent),
            Do::Shelf(intent) => m.session.shelf.send(intent),
            Do::Requests(intent) => m.session.requests.send(intent),
            Do::Downloads(intent) => m.session.downloads.vm().send(intent),
            Do::Mute => {
                self.turned_to = None;
                m.session.toggle_mute();
            }
            Do::PlayingAlbum => {
                if let Some(id) = m.session.heard().now.album_id.clone() {
                    self.open(Route::Album(id));
                }
            }
            Do::StartAgain => m.session.start.send(vm::StartIntent::Retry),
            Do::StartRefresh => m.session.start.send(vm::StartIntent::Refresh),
            _ => {}
        }
    }

    // ---- where the window is ---------------------------------------------------------------------------------

    /// What the page in front shows, and its route; `None` before the sign-in.
    pub(crate) fn front_page(&self) -> Option<(PageShown, Option<Route>)> {
        match &self.phase {
            Phase::Main(m) => Some((m.page(&self.wiring), m.trail.front().cloned())),
            Phase::SignIn(_) => None,
        }
    }

    fn send(&self, intent: PageIntent) {
        if let Phase::Main(m) = &self.phase {
            m.send(&self.wiring, intent);
        }
    }

    /// A hit is opened or played: its word belongs to the ones searched last.
    fn remember_word(&self) {
        if let Phase::Main(m) = &self.phase
            && m.trail.searching()
            && m.trail.front().is_none()
        {
            m.send(&self.wiring, PageIntent::Search(vm::SearchIntent::Submit));
        }
    }

    /// Another page is in front.
    fn turned(&mut self) {
        self.shapes = Shapes::default();
        self.trial = server::Trial::default();
        self.hold = None;
        self.side.sidebar = false;
        self.about_open = false;
        self.notch.0.cancel();
        self.notch.1.cancel();
        if let Phase::Main(m) = &mut self.phase {
            m.edit = vm::EditState::Idle;
        }
        self.dirty = true;
    }

    /// The search is closed: its word and its pages go.
    fn leave_search(&mut self) {
        self.fields.set_text(Field::Search, "");
        if self.fields.focused() == Some(Field::Search) {
            self.fields.blur(self.drawn_at);
        }
        if let Phase::Main(m) = &mut self.phase {
            m.found.clear();
            self.wiring
                .search(&m.session)
                .send(vm::SearchIntent::SetText {
                    text: String::new(),
                });
        }
    }

    /// A row of the sidebar. The one that is marked leads to the top of its page.
    fn choose(&mut self, place: Place, now: f64) {
        self.side.sidebar = false;
        let at = self.page_offset();
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let searched = m.trail.searching();
        if !m.trail.choose(place) {
            self.ui.scroll_key_with(SCROLL, -at, feel::select(), now);
            return;
        }
        m.path.clear();
        m.restore = None;
        if searched {
            self.leave_search();
        }
        self.turned();
    }

    /// Opens a page over the one in front.
    pub fn open(&mut self, route: Route) {
        self.close_settings(self.drawn_at);
        self.remember_word();
        let at = self.page_offset();
        self.enter(route, at, false);
    }

    /// Opens a page in the place of every open one.
    fn show(&mut self, route: Route) {
        self.enter(route, 0.0, true);
    }

    fn enter(&mut self, route: Route, at: f64, alone: bool) {
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let searched = m.trail.searching();
        let moved = if alone {
            m.trail.show(route.clone())
        } else {
            m.trail.push(route.clone())
        };
        let Some(page) = moved
            .then(|| Page::open(&self.wiring, &m.session, &route))
            .flatten()
        else {
            return;
        };
        if alone {
            m.path.clear();
        }
        if route == Route::Requests {
            m.asks.decides = false;
        }
        m.stands().push(Stand {
            page,
            left_at: at,
            told: None,
        });
        m.restore = None;
        if alone && searched {
            self.leave_search();
        }
        self.turned();
    }

    /// Opens the search over what is shown.
    pub fn open_search(&mut self) {
        if self.settings.is_some() {
            return;
        }
        let at = self.page_offset();
        if let Phase::Main(m) = &mut self.phase
            && m.trail.open_search()
        {
            m.under_search = at;
            m.restore = None;
            self.turned();
        }
    }

    /// The word in the field changed: the hits follow it.
    fn search_for_field(&mut self) {
        self.open_search();
        let text = self.fields.text(Field::Search).to_owned();
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        // Another word belongs to the hits, not to a page opened from them.
        if !m.found.is_empty() {
            while m.trail.front().is_some() && m.trail.back() {}
            m.found.clear();
            m.restore = None;
        }
        self.wiring
            .search(&m.session)
            .send(vm::SearchIntent::SetText { text });
        self.dirty = true;
    }

    // ---- small windows ---------------------------------------------------------------------------------------

    fn has_dialog(&self) -> bool {
        let edit = self.session().map(|s| s.edit.view());
        edit.is_some_and(|v| dialog_of(self.question.as_ref(), &v, false, &self.fields).is_some())
    }

    /// What may be changed of the playlist in front, and its words.
    fn controls(&self) -> Option<vm::EditControls> {
        match self.front_page() {
            Some((PageShown::Tracks(v), _)) => v.controls.clone(),
            _ => None,
        }
    }

    fn ask_name(&mut self, question: Question, name: &str, now: f64) {
        self.question = Some(question);
        self.fields.set_text(Field::Question, name);
        self.fields.focus(Field::Question, now);
    }

    fn answer(&mut self, now: f64) {
        let name = self.fields.text(Field::Question).trim().to_owned();
        match self.question.clone() {
            Some(Question::New { .. } | Question::Rename { .. }) if name.is_empty() => return,
            Some(Question::New { .. }) => {
                if let Some(s) = self.session() {
                    s.edit.send(vm::PlaylistEditIntent::Create { name });
                }
            }
            Some(Question::Rename { of: Some(id), .. }) => {
                if let Some(s) = self.session() {
                    s.edit.send(vm::PlaylistEditIntent::Rename {
                        playlist_id: id,
                        name,
                    });
                }
            }
            Some(Question::Rename { of: None, .. }) => {
                self.send(PageIntent::Tracks(vm::TrackListIntent::RenamePlaylist {
                    name,
                }));
            }
            Some(Question::Decline { id, .. }) => {
                if let Some(s) = self.session() {
                    let reason = Some(name).filter(|r| !r.is_empty());
                    s.requests.send(vm::RequestsIntent::Decline { id, reason });
                }
            }
            Some(Question::Unload(remove)) => self.perform(*remove, None, now),
            Some(Question::Delete { .. }) => {
                self.send(PageIntent::Tracks(vm::TrackListIntent::DeletePlaylist));
            }
            Some(Question::SignOut { key, .. }) => self.wiring.core.sign_out(&key),
            Some(Question::RemoveAll { .. }) => {
                self.perform(
                    Do::Downloads(vm::SmartDownloadsIntent::RemoveAll),
                    None,
                    now,
                );
            }
            Some(Question::Header { known }) => {
                let (ready, _) = settings::header_ready(
                    known.is_some(),
                    self.fields.text(Field::HeaderName),
                    self.fields.text(Field::HeaderValue),
                );
                if !ready {
                    return;
                }
                self.save_header(known.as_deref());
            }
            None => return,
        }
        self.question = None;
        self.fields.blur(now);
        self.dirty = true;
    }

    fn close_dialog(&mut self, now: f64) {
        if self.question.take().is_some() {
            self.fields.set_text(Field::HeaderValue, "");
            self.fields.blur(now);
        }
        if let Some(s) = self.session()
            && !matches!(s.edit.view().screen, vm::PlaylistEditScreen::Closed)
        {
            s.edit.send(vm::PlaylistEditIntent::Close);
        }
        self.dirty = true;
    }

    /// The song leaves at once; a note offers the way back to the very place. Songs taken out while that note stands join it.
    fn remove_song(&mut self, index: usize, now: f64) {
        let Some((PageShown::Tracks(v), Some(route))) = self.front_page() else {
            return;
        };
        let vm::TrackListScreen::Loaded { rows, .. } = &v.screen else {
            return;
        };
        let Some(row) = rows.iter().find(|r| r.index as usize == index) else {
            return;
        };
        let index = row.index;
        if let Phase::Main(m) = &self.phase {
            self.robbed = m.front().and_then(|stand| stand.page.tracks());
        }
        self.send(PageIntent::Tracks(vm::TrackListIntent::RemoveSong {
            index,
        }));
        let mut songs = match self.toast.as_ref().and_then(|t| t.act.as_ref()) {
            Some(Do::PutBack(of, songs)) if *of == route => songs.clone(),
            _ => Vec::new(),
        };
        songs.push((index, row.id.clone()));
        let count = i64::try_from(songs.len()).unwrap_or(i64::MAX);
        let text = if count > 1 {
            swiftly_l10n::plural("%lld Songs entfernt", count, &[Arg::Int(count)])
        } else {
            t_args("„%@“ entfernt", &[Arg::Str(row.title.clone())])
        };
        self.say(
            text,
            Some((tr("Rückgängig"), Do::PutBack(route, songs))),
            now,
        );
    }

    /// The last one first: every row counts from the list its song left.
    fn put_back(&self, songs: Vec<(u32, String)>) {
        let Some(list) = &self.robbed else {
            return;
        };
        for (index, track_id) in songs.into_iter().rev() {
            list.send(vm::TrackListIntent::RestoreSong { index, track_id });
        }
    }

    fn sign_in(&mut self, what: SignInDo, now: f64) {
        match what {
            SignInDo::Back => {
                self.back();
                return;
            }
            SignInDo::Service(service) => {
                self.way.pick(service);
                return;
            }
            SignInDo::SomeoneElse => {
                self.way.someone_else();
                return;
            }
            SignInDo::OtherAccount => {
                self.other_account(now);
                return;
            }
            SignInDo::Advanced => {
                self.toggle_way_headers(now);
                return;
            }
            SignInDo::AddHeader => {
                self.add_way_header(now);
                return;
            }
            SignInDo::DropHeader(name) => {
                self.drop_way_header(&name);
                return;
            }
            _ => {}
        }
        if what == SignInDo::Go
            && let Some(step) = self.open_sign_in().map(|s| s.vm.view().step)
        {
            self.way.press(step);
        }
        let Some(s) = self.open_sign_in() else {
            return;
        };
        let intent = match (what, s.vm.view().step) {
            (
                SignInDo::Back
                | SignInDo::Service(_)
                | SignInDo::SomeoneElse
                | SignInDo::OtherAccount
                | SignInDo::Advanced
                | SignInDo::AddHeader
                | SignInDo::DropHeader(_),
                _,
            ) => return,
            (SignInDo::Person(id), _) => vm::SignInIntent::ChoosePerson { id },
            (SignInDo::ChangeAddress, _) => vm::SignInIntent::ChangeAddress,
            (SignInDo::QuickConnect, _) => {
                self.code.clear();
                vm::SignInIntent::StartQuickConnect
            }
            (SignInDo::NameAndPassword, _) => vm::SignInIntent::CancelQuickConnect,
            (SignInDo::CopyCode, _) => {
                self.fields.copy(&self.code);
                return;
            }
            (SignInDo::Go, vm::SignInStep::Address) => vm::SignInIntent::SubmitAddress {
                address: self.fields.text(Field::Address).trim().to_owned(),
                headers: self.headers_for_the_way(),
            },
            (SignInDo::Go, vm::SignInStep::Moved) => vm::SignInIntent::AnswerMove { take: true },
            (SignInDo::Go, vm::SignInStep::Credentials) => vm::SignInIntent::SubmitCredentials {
                name: self.fields.text(Field::Name).trim().to_owned(),
                password: self.fields.text(Field::Password).to_owned(),
            },
            (SignInDo::Go, _) => return,
        };
        if let Some(s) = self.open_sign_in() {
            s.vm.send(intent);
        }
    }

    /// Types into the fields of the sign-in and goes on, as the proofs and tests do.
    pub fn type_sign_in(&mut self, address: &str, name: &str, password: &str, now: f64) {
        // Whoever knows the address leaves the first page.
        if self.sign_in_page == Some(sign_in_way::Page::Services) {
            self.way.pick(None);
        }
        self.fields.set_text(Field::Address, address);
        self.fields.set_text(Field::Name, name);
        self.fields.set_text(Field::Password, password);
        self.perform(Do::SignIn(SignInDo::Go), None, now);
    }

    // ---- fields ----------------------------------------------------------------------------------------------

    fn field_at(&self, x: f32, y: f32) -> Option<Field> {
        [
            Field::Search,
            Field::Address,
            Field::Name,
            Field::Password,
            Field::Question,
            Field::Code,
            Field::HeaderName,
            Field::HeaderValue,
        ]
        .into_iter()
        // The search field lies behind the settings.
        .filter(|f| *f != Field::Search || self.settings.is_none())
        .find(|f| self.within(f.key(), x, y))
    }

    /// A click into a field gives it the keyboard; [`Desk::place_text`] puts the caret under the pointer.
    fn click_field(&mut self, key: Field, now: f64) {
        self.fields.focus(key, now);
        if key == Field::Search {
            self.open_search();
        }
    }

    /// Shift went down or up.
    pub fn set_shift(&mut self, on: bool) {
        self.shift = on;
    }

    /// The button went down: a text field answers as in every PC app. A click puts the caret there, Shift marks up to there,
    /// a double click takes the word, a triple click everything, a drag marks. Whether a field took the press.
    fn press_text(&mut self, x: f32, y: f32, now: f64) -> bool {
        self.text_press = None;
        let clicks = self.clicks.press(x, y, now);
        let field::TextHit::Field { live } = self.ui.text_hit(x, y) else {
            return false;
        };
        let mut press = TextPress {
            at: (x, y),
            clicks,
            placed: false,
            held: true,
            until: now + TEXT_PRESS_MS,
        };
        if live {
            if self.fields.focused() == Some(Field::Search) {
                self.open_search();
            }
            self.place_text(&mut press, now);
        } else {
            // The field gets the keyboard now, not with the release; its text is there with the next picture.
            self.kit.cx.mouse_press.set(true);
            self.ui.touch_down(x, y, now);
            self.kit.cx.mouse_press.set(false);
            self.ui.touch_cancel(now);
            self.drain(now);
        }
        self.text_press = Some(press);
        self.dirty = true;
        true
    }

    /// The button went up. Whether the press belonged to a text field.
    fn release_text(&mut self) -> bool {
        let Some(mut press) = self.text_press.take().filter(|p| p.held) else {
            return false;
        };
        press.held = false;
        if !press.placed {
            self.text_press = Some(press);
        }
        self.dirty = true;
        true
    }

    /// Puts the caret or the mark where the press asked for it.
    fn place_text(&mut self, press: &mut TextPress, now: f64) {
        let (x, y) = press.at;
        let event = match press.clicks {
            1 => self.caret_event(x, y, self.shift),
            2 => self
                .text_point(x, y)
                .and_then(|(x, y)| field::double_click_at(&self.kit.cx, x, y)),
            _ => Some(TextInputEvent::SelectAll),
        };
        if let Some(event) = event {
            self.fields.apply(&event, now);
        }
        press.placed = true;
        self.dirty = true;
    }

    /// A press that gave its field the keyboard: once the text is drawn, the caret goes to the pointer.
    fn settle_text_press(&mut self, now: f64) {
        let Some(mut press) = self.text_press.take_if(|p| !p.placed) else {
            return;
        };
        let (x, y) = press.at;
        if self.ui.text_hit(x, y) == (field::TextHit::Field { live: true }) {
            self.place_text(&mut press, now);
            if !press.held {
                return;
            }
        } else if now > press.until {
            return;
        }
        self.text_press = Some(press);
        self.dirty = true;
    }

    /// The pointer moves with the button down on a text field: the mark follows it.
    fn drag_text(&mut self, x: f32, y: f32, now: f64) -> bool {
        let Some(mut press) = self.text_press.take_if(|p| p.held) else {
            return false;
        };
        let (from_x, from_y) = press.at;
        if press.placed && ((x - from_x).abs() > DRAG_PT || (y - from_y).abs() > DRAG_PT) {
            // From here on every step counts, however small.
            press.at = (f32::MAX, f32::MAX);
            if let Some(event) = self.caret_event(x, y, true) {
                self.fields.apply(&event, now);
            }
            self.dirty = true;
        }
        self.text_press = Some(press);
        true
    }

    /// `(x, y)` in the text of the field with the keyboard.
    fn text_point(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let [left, top, ..] = self.ui.frame_of(field::CONTENT_KEY)?;
        Some((x - left, y - top))
    }

    /// The event that puts the caret at `(x, y)`; `extend` marks up to there.
    fn caret_event(&self, x: f32, y: f32, extend: bool) -> Option<TextInputEvent> {
        let (x, y) = self.text_point(x, y)?;
        let index = field::caret_at(&self.kit.cx, x, y)?;
        Some(TextInputEvent::SetCaret { index, extend })
    }

    /// Whether a menu is open.
    pub fn menu_is_open(&self) -> bool {
        self.menu.borrow().is_open()
    }

    // ---- menus -----------------------------------------------------------------------------------------------

    fn close_menu(&mut self) {
        self.leave_devices();
        self.menu.borrow_mut().close();
        self.menu_seen += 1;
        self.dirty = true;
    }

    /// What a menu row does.
    pub(crate) fn act(&self, key: &str, what: Do) -> Action {
        self.kit.on(key, what)
    }

    /// Where a node stands, in layout points: its left and upper edge, its width and height.
    pub fn frame_of(&self, key: &str) -> Option<[f32; 4]> {
        self.ui.frame_of(key)
    }

    pub(crate) fn show_menu(&mut self, rows: Vec<MenuEntry>, anchor: Anchor, width: f32) {
        self.leave_devices();
        match anchor {
            // A right click keeps the system's small menu.
            Anchor::Pointer(_) => self.menu.borrow_mut().open(rows, anchor, width, false),
            Anchor::Button(button) => {
                let end = width >= metric::MENU;
                self.kit.menu_at.set((button, width, end));
                let at = swiftly_layout::Point::new(button.x, button.y);
                self.menu.borrow_mut().open_boxed(rows, "", at);
            }
        }
        self.menu_seen += 1;
    }

    // ---- proofs ----------------------------------------------------------------------------------------------

    /// The middle of the first node with this key, in layout points.
    pub fn place_of(&self, key: &str) -> Option<(f32, f32)> {
        self.ui
            .frame_of(key)
            .map(|[x, y, w, h]| (x + w / 2.0, y + h / 2.0))
    }

    /// How far the page in front is scrolled.
    pub fn scroll_offset(&self) -> f64 {
        self.page_offset()
    }

    /// The ground of the caption strip: the sidebar's while it stands beside the page, as in the player, else the page's.
    pub fn strip_tint(&self) -> swiftly_render::Color {
        use swiftly_design::tokens_generated::color as tone;
        let beside = matches!(self.phase, Phase::Main(_)) && !self.layout().folded;
        let base = swiftly_ui::components::color(if beside {
            tone::SURFACE_CONTROL
        } else {
            tone::SURFACE_BASE
        });
        if self.settings.is_none() && !self.support_open() {
            return base;
        }
        // The strip is dimmed with the app behind the settings.
        let k = 1.0 - swiftly_ui::window_rows::metric::SCRIM;
        swiftly_render::Color::new(base.r * k, base.g * k, base.b * k, base.a)
    }

    /// The picture of `list` without a graphics card.
    pub fn picture(&self, list: &DrawList) -> swiftly_render::RgbaImage {
        self.ui.render(list, view::kit::ground())
    }

    /// Whether everything the page in front asked for is there: the page itself and its pictures.
    pub fn settled(&self) -> bool {
        let loaded = match &self.phase {
            Phase::SignIn(s) => !s.vm.view().busy,
            Phase::Main(m) => match m.page(&self.wiring) {
                PageShown::Start => !matches!(*m.session.start.status(), vm::StartStatus::Loading),
                PageShown::Search(v) => match &v.screen {
                    vm::SearchScreen::Idle { genres_loading, .. } => !genres_loading,
                    screen => !matches!(screen, vm::SearchScreen::Searching { .. }),
                },
                page => !page.waits(),
            },
        };
        let asked = self.settings.as_ref().is_some_and(|s| s.waits());
        let plays = matches!(&self.phase, Phase::Main(m) if m.artist_play.is_some());
        let loaded = loaded && !asked && !plays && !self.lyrics_wait() && !self.lifts();
        let pictures = self
            .kit
            .hub
            .borrow()
            .as_ref()
            .is_none_or(|h| h.image_counts().0 == 0);
        loaded && pictures && !self.tints.waiting() && !self.grounds.waiting() && !self.dirty
    }
}

fn first_phase(wiring: &Wiring) -> Phase {
    if wiring.core.accounts().signed_in() {
        main_phase(wiring)
    } else {
        Phase::SignIn(wiring.sign_in())
    }
}

/// The key of the account the core plays from.
fn active_account(wiring: &Wiring) -> Option<String> {
    wiring.core.accounts().active().map(|row| row.key.clone())
}

fn main_phase(wiring: &Wiring) -> Phase {
    Phase::Main(Box::new(Main {
        account: active_account(wiring),
        session: wiring.session(),
        trail: Trail::default(),
        path: Vec::new(),
        found: Vec::new(),
        under_search: 0.0,
        restore: None,
        edit: vm::EditState::Idle,
        searching_since: None,
        asks: asks::Asks::default(),
        server: server::Server::default(),
        artist_play: None,
    }))
}

/// A press on a text field. It is the field's own until the button goes up.
#[derive(Clone, Copy)]
struct TextPress {
    /// Where; far outside the window once the drag has begun.
    at: (f32, f32),
    /// 1, 2 (a double click) or 3.
    clicks: u8,
    /// The caret or the mark is set.
    placed: bool,
    held: bool,
    /// A field that never gets the keyboard is not waited for any longer.
    until: f64,
}

/// How long a press waits for the text of its field.
const TEXT_PRESS_MS: f64 = 400.0;

/// A hand is never quite still: a drag begins beyond this.
const DRAG_PT: f32 = 3.0;

/// What a field shows: its text, and the caret while it has the keyboard.
fn shown_field(fields: &FieldBook<Field>, key: Field) -> FieldShown {
    FieldShown {
        text: fields.text(key).to_owned(),
        edit: (fields.focused() == Some(key))
            .then(|| fields.state(key).map(|f| f.editor.display()))
            .flatten(),
        bare: key == Field::Password && fields.state(key).is_some_and(|f| !f.editor.is_password()),
    }
}

/// The drawing of the window from what is shown, with the open menu over it.
fn stage(
    kit: &Kit,
    menu: &Rc<RefCell<MenuController>>,
    shown: Shown,
    env: Env,
    cx: Cx,
) -> Ui<Shown> {
    let (kit, menu) = (kit.clone(), Rc::clone(menu));
    let build = move |shown: &Shown, env: &Env, cx: &Cx| {
        kit.hub.begin_build();
        kit.spin.begin();
        let kit = Kit {
            scale: env.scale,
            ..kit.clone()
        };
        let page = view::window(&kit, shown, env);
        // The page stands in the same place of the tree with and without a menu: in another one it would be a new page that
        // comes in once more.
        let mut layers = vec![page];
        let menu = menu.borrow();
        layers.extend(match menu.boxed() {
            Some(open) => Some(view::menu::overlay(&kit, &open, kit.menu_at.get(), env)),
            None => menu.overlay(cx, env),
        });
        swiftly_ui::Node::zstack(swiftly_layout::Alignment::TOP_LEADING, layers)
    };
    Ui::new(build, shown, env, cx)
}

/// The small window that stands: a question of the desk before what the core asks.
fn dialog_of(
    question: Option<&Question>,
    edit: &Arc<vm::PlaylistEditView>,
    marked: bool,
    fields: &FieldBook<Field>,
) -> Option<DialogShown> {
    use vm::PlaylistEditScreen as S;
    let named = |title: &String, button: String| DialogShown::Name {
        title: title.clone(),
        hint: tr("Name"),
        optional: false,
        button,
        field: shown_field(fields, Field::Question),
    };
    match question {
        Some(Question::New { title }) => {
            return Some(named(title, tr("Anlegen").to_owned()));
        }
        Some(Question::Rename { title, button, .. }) => {
            return Some(named(title, button.clone()));
        }
        Some(Question::Decline { title, button, .. }) => {
            return Some(DialogShown::Name {
                title: view::requests::decline_title(title),
                hint: tr("Grund"),
                optional: true,
                button: button.clone(),
                field: shown_field(fields, Field::Question),
            });
        }
        Some(Question::Delete {
            title,
            message,
            button,
        }) => {
            return Some(DialogShown::Ask {
                title: title.clone(),
                message: message.clone(),
                button: button.clone(),
                yes: Do::Answer,
            });
        }
        Some(Question::Unload(_)) => {
            return Some(DialogShown::Ask {
                title: tr("Download entfernen?").to_owned(),
                message: String::new(),
                button: tr("Entfernen").to_owned(),
                yes: Do::Answer,
            });
        }
        Some(Question::SignOut { server, .. }) => {
            return Some(DialogShown::Ask {
                title: t_args("Von %@ abmelden?", &[Arg::Str(server.clone())]),
                message: tr(
                    "Geladene Musik bleibt auf dem Gerät. Die Warteschlange geht verloren.",
                )
                .to_owned(),
                button: tr("Abmelden").to_owned(),
                yes: Do::Answer,
            });
        }
        Some(Question::RemoveAll { gone }) => {
            return Some(DialogShown::Ask {
                title: tr("Alles Geladene entfernen?").to_owned(),
                message: t_args(
                    "%@. Auf dem Server bleibt alles.",
                    &[Arg::Str(gone.clone())],
                ),
                button: tr("Entfernen").to_owned(),
                yes: Do::Answer,
            });
        }
        Some(Question::Header { known }) => {
            let (ready, locked) = settings::header_ready(
                known.is_some(),
                fields.text(Field::HeaderName),
                fields.text(Field::HeaderValue),
            );
            return Some(DialogShown::Header {
                known: known.clone(),
                name: shown_field(fields, Field::HeaderName),
                value: shown_field(fields, Field::HeaderValue),
                locked,
                ready,
            });
        }
        None => {}
    }
    match &edit.screen {
        S::Loading | S::Picker { .. } => Some(DialogShown::Picker(Arc::clone(edit), marked)),
        S::AlreadyIn {
            playlist_id,
            title,
            message,
            add_label,
        } => Some(DialogShown::Ask {
            title: title.clone(),
            message: message.clone(),
            button: add_label.clone(),
            yes: Do::Edit(vm::PlaylistEditIntent::AddAnyway {
                playlist_id: playlist_id.clone(),
            }),
        }),
        S::ConfirmDelete {
            title,
            message,
            action_label,
            ..
        } => Some(DialogShown::Ask {
            title: title.clone(),
            message: message.clone(),
            button: action_label.clone(),
            yes: Do::Edit(vm::PlaylistEditIntent::ConfirmDelete),
        }),
        S::Closed | S::Saving | S::Done { .. } | S::Offline { .. } | S::Failed { .. } => None,
    }
}

/// A number that tells the ground of these covers from another one.
fn name_of(covers: &Covers) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    covers.hash(&mut h);
    h.finish()
}

/// When the clock is looked at again, for the tests.
#[doc(hidden)]
pub fn next_clock(
    position: f64,
    total: Option<f64>,
    rate: f64,
    width: f64,
    pace: ClockPace,
) -> f64 {
    clock_wait(position, total, rate, width, pace)
}

/// The clock of the player, for the tests.
#[doc(hidden)]
pub fn seen_clock(position: f64, total: Option<f64>) -> (u32, Option<u32>, u16) {
    let c = clock_of(position, total);
    (c.elapsed, c.total, c.share)
}
