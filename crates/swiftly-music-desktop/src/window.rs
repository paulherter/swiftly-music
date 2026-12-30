//! The winit loop around the [`Desk`]: window, caption strip, input, media keys and screen reader.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use swiftly_audio_out::media::{Card, MediaCommand, MediaKeys};
use swiftly_desktop::desk::WinAction;
use swiftly_desktop::ime::{ImeState, ImeSync};
use swiftly_desktop::single_instance::{self, HandOver, Role};
use swiftly_desktop::window_strip::{self, Edge, Look, WindowStrip};
use swiftly_desktop::{a11y_bridge, window_extras, window_rules};
use swiftly_layout::Size;
use swiftly_music_vm as vm;
use swiftly_render::{DrawList, RgbaImage};
use swiftly_text::{EditKey, Mods, TextInputEvent};
use swiftly_ui::{Cx, Dir, Idiom, NavKey};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Icon, Window, WindowId};

use crate::desk::{ClockPace, Desk, ui_scale};
use crate::gpu::{Acquired, Gpu};
use crate::view::kit;
use crate::wake_plan::WakePlan;
use crate::wire::{Wake, Wiring};
use crate::{PRODUCT_NAME, metric};

/// When a covered window asks for an image again.
const RETRY_MS: f64 = 100.0;
/// A picture that is the same as the shown one is drawn again only after so long.
const SAME_PICTURE_MS: f64 = 1000.0;
/// The picture's place moves less often than this in what the system shows.
const MEDIA_STEP_S: f64 = 1.5;
/// How long a second launch waits for the first one to take over.
const HAND_OVER_WAIT: Duration = Duration::from_secs(3);
/// Tasks that report the last position to the server get this long at the end.
const LEAVE: Duration = Duration::from_millis(300);

#[cfg(not(target_os = "linux"))]
const ICON: &[u8] = include_bytes!("../assets/app-icon.png");
#[cfg(not(target_os = "linux"))]
const ICON_SMALL: &[u8] = include_bytes!("../assets/app-icon-64.png");
/// Linux shells draw an icon as given: the launcher's, with its corners cut.
#[cfg(target_os = "linux")]
const ICON: &[u8] = include_bytes!("../../../Distribution/music/icons/swiftly-music-256.png");
#[cfg(target_os = "linux")]
const ICON_SMALL: &[u8] = include_bytes!("../../../Distribution/music/icons/swiftly-music-64.png");

enum UserEvent {
    Access(accesskit_winit::Event),
    /// A view model or a picture has news.
    Wake,
    /// The program was started a second time.
    Launched,
    Media(MediaCommand),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        Self::Access(e)
    }
}

/// The window's own picture (never the Player's).
fn icon(bytes: &[u8]) -> Option<RgbaImage> {
    RgbaImage::from_png(bytes).ok()
}

fn window_icon(bytes: &[u8]) -> Option<Icon> {
    let i = icon(bytes)?;
    Icon::from_rgba(i.pixels, i.width as u32, i.height as u32).ok()
}

fn on_wayland(event_loop: &ActiveEventLoop) -> bool {
    #[cfg(target_os = "linux")]
    {
        winit::platform::wayland::ActiveEventLoopExtWayland::is_wayland(event_loop)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = event_loop;
        false
    }
}

fn hwnd_of(window: &Window) -> Option<*mut std::ffi::c_void> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

/// What the system's media panel was told last.
#[derive(Default)]
struct Told {
    song: Option<(Option<u64>, Option<f64>)>,
    playing: bool,
    position: f64,
    at: f64,
}

struct Running {
    window: Arc<Window>,
    gpu: Gpu,
    desk: Desk,
    strip: Option<WindowStrip>,
    alpha: bool,
    size_px: (u32, u32),
    /// Pixels per window point as the system has it.
    scale: f32,
    adapter: accesskit_winit::Adapter,
    a11y_active: bool,
    a11y_centres: HashMap<u64, (f32, f32)>,
    ime: ImeSync,
    media: Option<MediaKeys>,
    told: Told,
    /// The picture the window shows, and since when.
    shown: Option<(DrawList, f64)>,
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    _held: (
        Option<swiftly_desktop::toplevel_icon::Held>,
        Option<swiftly_desktop::window_shadow::Held>,
    ),
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    start: Instant,
    run: Option<Running>,
    failure: Option<String>,
    mods: ModifiersState,
    cursor_px: (f64, f64),
    edge: Option<Edge>,
    retries: u32,
    retry_at: Option<f64>,
    wake: WakePlan,
    active: bool,
}

/// Opens the window and runs until it closes.
pub fn run() -> Result<(), String> {
    let dir = swiftly_desktop::store::config_dir();
    let primary = match single_instance::acquire(&dir) {
        Ok(Role::Primary(p)) => Some(p),
        Ok(Role::Secondary) => match single_instance::hand_over(&dir, &[], HAND_OVER_WAIT) {
            Ok(HandOver::Delivered | HandOver::Waiting) => return Ok(()),
            Ok(HandOver::TakeOver(p)) => Some(p),
            Err(e) => {
                swiftly_desktop::crash::note_error("single instance", &e.to_string());
                None
            }
        },
        Err(e) => {
            swiftly_desktop::crash::note_error("single instance", &e.to_string());
            None
        }
    };
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("event loop: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    if let Some(p) = primary {
        let proxy = event_loop.create_proxy();
        p.watch(move |_| proxy.send_event(UserEvent::Launched).is_ok());
    }
    let mut app = App {
        proxy: event_loop.create_proxy(),
        start: Instant::now(),
        run: None,
        failure: None,
        mods: ModifiersState::empty(),
        cursor_px: (0.0, 0.0),
        edge: None,
        retries: 0,
        retry_at: None,
        wake: WakePlan::default(),
        active: true,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop: {e}"))?;
    app.failure.map_or(Ok(()), Err)
}

/// Layout points of a window of `px` pixels, without the caption strip.
pub(crate) fn desk_size(px: (u32, u32), scale: f32, strip: bool) -> Size {
    let k = ui_scale(scale);
    let top = if strip {
        WindowStrip::height_px(scale)
    } else {
        0
    };
    Size {
        w: px.0 as f32 / k,
        h: px.1.saturating_sub(top) as f32 / k,
    }
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let own_strip = window_strip::wanted(Idiom::Desktop);
        let alpha = window_rules::window_wants_alpha(own_strip, on_wayland(event_loop));
        let (min_w, min_h) = metric::WINDOW_MIN;
        let attrs = Window::default_attributes()
            .with_title(PRODUCT_NAME)
            .with_window_icon(window_icon(ICON_SMALL))
            .with_decorations(!own_strip)
            .with_inner_size(LogicalSize::new(metric::WINDOW.0, metric::WINDOW.1))
            .with_min_inner_size(LogicalSize::new(min_w, min_h))
            .with_transparent(alpha)
            // The screen-reader adapter must exist before the window is shown.
            .with_visible(false);
        #[cfg(target_os = "linux")]
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(
            attrs,
            crate::APP_ID,
            "swiftly-music",
        );
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            attrs
                .with_taskbar_icon(window_icon(ICON))
                .with_undecorated_shadow(true)
                .with_corner_preference(CornerPreference::Round)
        };
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("window: {e}"))?,
        );
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        let held = {
            let pictures: Vec<_> = [ICON_SMALL, ICON]
                .into_iter()
                .filter_map(icon)
                .map(|i| swiftly_desktop::toplevel_icon::Picture {
                    side: i.width as u32,
                    rgba: i.pixels,
                })
                .collect();
            (
                swiftly_desktop::toplevel_icon::apply(&window, &pictures),
                own_strip
                    .then(|| swiftly_desktop::window_shadow::apply(&window))
                    .flatten(),
            )
        };
        #[cfg(target_os = "windows")]
        {
            swiftly_desktop::win_shell::place_in_work_area(&window, metric::WINDOW_MIN);
            swiftly_desktop::win_backdrop::set(&window, window_rules::GROUND_RGB);
        }
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        // Windows shows the window after its first picture; elsewhere it maps with its first buffer anyway.
        #[cfg(not(target_os = "windows"))]
        reveal(&window);
        window.set_ime_allowed(false);
        window.set_theme(Some(window_rules::THEME));
        let gpu = Gpu::new(event_loop, Arc::clone(&window), alpha)?;
        let px = window.inner_size();
        let scale = window.scale_factor() as f32;
        let cx = swiftly_desktop::frame_surface::app_cx();
        let wake: Wake = {
            let proxy = self.proxy.clone();
            Arc::new(move || {
                let _ = proxy.send_event(UserEvent::Wake);
            })
        };
        swiftly_images::loader::set_arrival_waker(Arc::clone(&wake));
        let wiring = Wiring::open(
            &swiftly_desktop::store::config_dir(),
            swiftly_l10n::current_locale(),
            wake,
        )?;
        let strip = own_strip.then(|| strip_of(px.width, scale, &cx));
        let mut desk = Desk::new(
            desk_size((px.width, px.height), scale, own_strip),
            ui_scale(scale),
            cx,
            wiring,
        );
        desk.set_pace(pace_of(&gpu));
        #[cfg(feature = "share")]
        desk.connect_support();
        let media = {
            let proxy = self.proxy.clone();
            MediaKeys::open(hwnd_of(&window), move |c| {
                let _ = proxy.send_event(UserEvent::Media(c));
            })
        };
        Ok(Running {
            window,
            gpu,
            desk,
            strip,
            alpha,
            size_px: (px.width, px.height),
            scale,
            adapter,
            a11y_active: false,
            a11y_centres: HashMap::new(),
            ime: ImeSync::default(),
            media,
            told: Told::default(),
            shown: None,
            #[cfg(all(
                unix,
                not(any(target_os = "macos", target_os = "ios", target_os = "android"))
            ))]
            _held: held,
        })
    }

    fn ask(&self) {
        if let Some(run) = &self.run {
            run.window.request_redraw();
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let now = self.now();
        let active = self.active;
        self.retry_at = None;
        self.wake.drawn();
        let Some(run) = self.run.as_mut() else {
            return;
        };
        if run.gpu.device_lost() {
            match Gpu::new(event_loop, Arc::clone(&run.window), run.alpha) {
                Ok(g) => {
                    run.gpu = g;
                    run.desk.set_pace(pace_of(&run.gpu));
                }
                Err(_) => {
                    self.retry_at = Some(now + RETRY_MS);
                    return;
                }
            }
        }
        let px = run.window.inner_size();
        let scale = run.window.scale_factor() as f32;
        if px.width == 0 || px.height == 0 {
            // Minimised on Windows.
            return;
        }
        if (px.width, px.height) != run.size_px || (scale - run.scale).abs() > f32::EPSILON {
            run.size_px = (px.width, px.height);
            run.scale = scale;
            run.shown = None;
            run.gpu.resize(px.width, px.height);
            run.desk.resize(
                desk_size(run.size_px, scale, run.strip.is_some()),
                ui_scale(scale),
            );
            if let Some(s) = &mut run.strip {
                s.resize(px.width as f32 / scale, scale, false);
            }
        }
        let now = self.start.elapsed().as_secs_f64() * 1000.0;
        if let Some(s) = &mut run.strip {
            s.set_window_state(run.window.is_maximized(), active);
        }
        let list = run.picture(now);
        let moves =
            run.desk.needs_frame() || run.strip.as_ref().is_some_and(WindowStrip::needs_frame);
        // News that changes nothing to be seen costs no picture: without a graphics card one takes the processor a tenth of
        // a second and more. An animation keeps its beat from the swap chain.
        if !moves
            && let Some((shown, at)) = &run.shown
            && now - at < SAME_PICTURE_MS
            && same_picture(shown, &list)
        {
            run.after_frame(now);
            return;
        }
        let (frame, refit) = match run.gpu.acquire() {
            Acquired::Frame(f, refit) => {
                self.retries = 0;
                (f, refit)
            }
            Acquired::Retry if self.retries < 3 => {
                self.retries += 1;
                run.window.request_redraw();
                return;
            }
            Acquired::Retry | Acquired::Later => {
                self.retry_at = Some(now + RETRY_MS);
                return;
            }
        };
        let Running { desk, gpu, .. } = run;
        desk.with_sources(|src| gpu.draw(frame, &list, kit::ground(), src));
        if refit {
            run.gpu.fit();
        }
        run.after_frame(now);
        run.shown = Some((list, now));
        if moves {
            run.window.request_redraw();
        }
    }

    fn pointer_moved(&mut self, x: f64, y: f64, now: f64) {
        self.cursor_px = (x, y);
        let Some(run) = self.run.as_mut() else {
            return;
        };
        if run.strip.is_some() {
            let s = f64::from(run.scale);
            let free = !run.window.is_maximized() && run.window.fullscreen().is_none();
            let edge = free
                .then(|| {
                    window_strip::resize_edge(
                        (x / s) as f32,
                        (y / s) as f32,
                        (f64::from(run.size_px.0) / s) as f32,
                        (f64::from(run.size_px.1) / s) as f32,
                    )
                })
                .flatten();
            if edge != self.edge {
                self.edge = edge;
                run.leave(now);
            }
            if let Some(e) = edge {
                use winit::window::CursorIcon as I;
                run.window.set_cursor(match e {
                    Edge::North | Edge::South => I::NsResize,
                    Edge::East | Edge::West => I::EwResize,
                    Edge::NorthWest | Edge::SouthEast => I::NwseResize,
                    Edge::NorthEast | Edge::SouthWest => I::NeswResize,
                });
                return;
            }
        }
        run.pointer((x, y), now);
        run.window
            .set_cursor(window_extras::cursor_icon(run.desk.cursor()));
        run.window.request_redraw();
    }

    fn primary(&mut self, down: bool, event_loop: &ActiveEventLoop, now: f64) {
        let px = (self.cursor_px.0 as f32, self.cursor_px.1 as f32);
        let Some(run) = self.run.as_mut() else {
            return;
        };
        if down && let Some(edge) = self.edge {
            use winit::window::ResizeDirection as D;
            let _ = run.window.drag_resize_window(match edge {
                Edge::North => D::North,
                Edge::South => D::South,
                Edge::East => D::East,
                Edge::West => D::West,
                Edge::NorthWest => D::NorthWest,
                Edge::NorthEast => D::NorthEast,
                Edge::SouthWest => D::SouthWest,
                Edge::SouthEast => D::SouthEast,
            });
            return;
        }
        let in_strip = run.in_strip(self.cursor_px.1);
        let action = match &mut run.strip {
            Some(s) if down && in_strip => s.press(px, now),
            Some(s) if !down && s.holding() => s.release(px),
            _ => {
                run.desk.press(down, now);
                None
            }
        };
        match action {
            Some(WinAction::Minimize) => run.window.set_minimized(true),
            Some(WinAction::ToggleMaximize) if run.window.fullscreen().is_none() => {
                run.window.set_maximized(!run.window.is_maximized());
            }
            Some(WinAction::Close) => self.leave(event_loop),
            Some(WinAction::MoveWindow) if run.window.fullscreen().is_none() => {
                let _ = run.window.drag_window();
            }
            _ => {}
        }
        self.ask();
    }

    /// The one way out: the player stops and says where it was.
    fn leave(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(run) = self.run.as_mut() {
            run.window.set_visible(false);
            // What another device plays goes on there.
            let session = run.desk.session();
            if let Some(s) = session {
                s.connect.send(vm::ConnectIntent::SaveQueue);
            }
            if let Some(s) = session.filter(|s| s.player.now().playing) {
                s.player.send(vm::PlayerIntent::Pause);
                std::thread::sleep(LEAVE);
            }
            if let Some(m) = &mut run.media {
                m.clear();
            }
            swiftly_desktop::win_shell::cancel_modal_loop(&run.window);
        }
        event_loop.exit();
    }

    fn key(
        &mut self,
        key: &Key,
        text: Option<&str>,
        down: bool,
        repeat: bool,
        event_loop: &ActiveEventLoop,
        now: f64,
    ) {
        let mods = self.mods;
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let desk = &mut run.desk;
        run.window.request_redraw();
        if down && mods.control_key() && !mods.alt_key() {
            match key {
                Key::Character(c) if c.eq_ignore_ascii_case("f") => {
                    desk.focus_search(now);
                    return;
                }
                Key::Character(c) if c == "," => {
                    desk.open_settings(now);
                    return;
                }
                Key::Character(c) if c.eq_ignore_ascii_case("q") => {
                    self.leave(event_loop);
                    return;
                }
                _ => {}
            }
        }
        if down && mods.alt_key() && *key == Key::Named(NamedKey::ArrowLeft) {
            desk.back();
            return;
        }
        if desk.wants_text() && down {
            if let Some(ev) = edit_event(key, mods)
                && desk.text(&ev, now)
            {
                return;
            }
            match key {
                Key::Named(NamedKey::Backspace) => {
                    let word = Mods {
                        shift: false,
                        word: mods.control_key(),
                        line: false,
                    };
                    desk.text(&TextInputEvent::Key(EditKey::Backspace, word), now);
                    return;
                }
                Key::Named(NamedKey::Enter) => {
                    if !repeat {
                        desk.submit(now);
                    }
                    return;
                }
                Key::Named(NamedKey::Tab) if desk.next_field(mods.shift_key(), now) => return,
                _ => {}
            }
            // AltGr is Ctrl+Alt on Windows and types.
            let shortcut = mods.super_key() || (mods.control_key() != mods.alt_key());
            if let Some(t) = text.filter(|t| !shortcut && !t.chars().any(char::is_control)) {
                desk.text(&TextInputEvent::Text(t.to_owned()), now);
                return;
            }
        }
        match key {
            Key::Named(NamedKey::Escape) if down && !repeat => {
                desk.escape(now);
            }
            Key::Named(NamedKey::Space) if desk.space_plays() => {
                if down && !repeat {
                    desk.player(vm::PlayerIntent::Toggle);
                }
            }
            Key::Named(NamedKey::Space) if desk.space_rests() => {}
            Key::Named(n) => {
                let nav = match n {
                    NamedKey::ArrowUp => NavKey::Arrow(Dir::Up),
                    NamedKey::ArrowDown => NavKey::Arrow(Dir::Down),
                    NamedKey::ArrowLeft => NavKey::Arrow(Dir::Left),
                    NamedKey::ArrowRight => NavKey::Arrow(Dir::Right),
                    NamedKey::Tab if mods.shift_key() => NavKey::ShiftTab,
                    NamedKey::Tab => NavKey::Tab,
                    NamedKey::Enter | NamedKey::Space => NavKey::Enter,
                    _ => return,
                };
                desk.nav_key(nav, down, now);
            }
            _ => {}
        }
    }
}

fn reveal(window: &Window) {
    window.set_visible(true);
    window.focus_window();
}

pub(crate) fn strip_of(width_px: u32, scale: f32, cx: &Cx) -> WindowStrip {
    WindowStrip::new(Look::system(), width_px as f32 / scale, scale, cx.clone())
}

/// The pages moved down by `dy` layout points, with the caption strip over them.
pub(crate) fn under_strip(list: &DrawList, strip: &mut WindowStrip, dy: f32, now: f64) -> DrawList {
    let mut out = DrawList::new(list.width(), list.height() + dy, list.scale());
    out.append_shifted(list, 0.0);
    out.shift_down(dy);
    out.append_shifted(&strip.frame(now, list.scale()), 0.0);
    out
}

/// The keys of a text field that are not text; Backspace and Return go their own way.
fn edit_event(key: &Key, mods: ModifiersState) -> Option<TextInputEvent> {
    use TextInputEvent as E;
    let ctrl = mods.control_key();
    match key {
        Key::Character(c) if ctrl && !mods.alt_key() => match c.to_lowercase().as_str() {
            "a" => Some(E::SelectAll),
            "c" => Some(E::Copy),
            "x" => Some(E::Cut),
            "v" => Some(E::Paste),
            "z" if mods.shift_key() => Some(E::Redo),
            "z" => Some(E::Undo),
            "y" => Some(E::Redo),
            _ => None,
        },
        Key::Named(n) => {
            let k = match n {
                NamedKey::ArrowLeft => EditKey::Left,
                NamedKey::ArrowRight => EditKey::Right,
                NamedKey::Home => EditKey::Home,
                NamedKey::End => EditKey::End,
                NamedKey::Delete => EditKey::Delete,
                _ => return None,
            };
            Some(E::Key(
                k,
                Mods {
                    shift: mods.shift_key(),
                    word: ctrl,
                    line: false,
                },
            ))
        }
        _ => None,
    }
}

/// How finely the time line moves with what draws it.
fn pace_of(gpu: &Gpu) -> ClockPace {
    if gpu.on_processor() {
        ClockPace::SPARING
    } else {
        ClockPace::SMOOTH
    }
}

/// Whether two pictures show the same. A new glyph or cover has a place of its own in its page, so it counts.
fn same_picture(a: &DrawList, b: &DrawList) -> bool {
    (a.width(), a.height(), a.scale()) == (b.width(), b.height(), b.scale())
        && a.quads() == b.quads()
}

impl Running {
    /// Height of the caption strip in pixels.
    fn strip_px(&self) -> f32 {
        if self.strip.is_some() {
            WindowStrip::height_px(self.scale) as f32
        } else {
            0.0
        }
    }

    fn in_strip(&self, y: f64) -> bool {
        y < f64::from(self.strip_px())
    }

    fn pointer(&mut self, px: (f64, f64), now: f64) {
        let top = self.strip_px();
        let k = self.desk.scale();
        let in_strip = self.in_strip(px.1);
        if let Some(s) = &mut self.strip {
            if in_strip || s.holding() {
                s.pointer((px.0 as f32, px.1 as f32));
            } else {
                s.leave();
            }
        }
        if in_strip {
            self.desk.pointer_leave(now);
        } else {
            self.desk
                .pointer_move(px.0 as f32 / k, (px.1 as f32 - top) / k, now);
        }
    }

    fn leave(&mut self, now: f64) {
        if let Some(s) = &mut self.strip {
            s.leave();
        }
        self.desk.pointer_leave(now);
    }

    /// The pages moved down under the caption strip.
    fn picture(&mut self, now: f64) -> DrawList {
        let dy = self.strip_px() / self.desk.scale();
        let list = self.desk.frame(now);
        let Some(strip) = &mut self.strip else {
            return list;
        };
        strip.set_tint(self.desk.strip_tint());
        under_strip(&list, strip, dy, now)
    }

    /// What the system wants to know about the picture that is shown now.
    fn after_frame(&mut self, now: f64) {
        // Layout points of the desk to window points, under the strip.
        let k = self.desk.scale() / self.scale;
        let top = self.strip_px() / self.scale;
        let ime = self.desk.ime(now);
        self.ime.sync(
            &self.window,
            ImeState {
                area: ime
                    .area
                    .map(|[x, y, w, h]| [x * k, y * k + top, w * k, h * k]),
                ..ime
            },
        );
        if self.a11y_active {
            self.publish_tree();
        }
        self.tell_media(now);
    }

    fn publish_tree(&mut self) {
        let mut nodes = self.desk.a11y_nodes();
        let dy = self.strip_px() / self.desk.scale();
        shift(&mut nodes, dy);
        let built = a11y_bridge::build(PRODUCT_NAME, &nodes, self.desk.scale());
        self.a11y_centres = built.centres;
        let update = built.update;
        self.adapter.update_if_active(|| update);
    }

    /// The system's media panel shows the song and what its buttons can do.
    fn tell_media(&mut self, now: f64) {
        let Some(media) = &mut self.media else {
            return;
        };
        let session = self.desk.session();
        let Some((part, mono)) = session.map(|s| (s.player.now(), s.player.mono_now())) else {
            if self.told.song.take().is_some() {
                media.clear();
            }
            return;
        };
        if part.entry.is_none() {
            if self.told.song.take().is_some() {
                media.clear();
            }
            return;
        }
        let position = part.anchor.pos + part.anchor.rate * (mono - part.anchor.mono_at);
        let song = Some((part.entry, part.duration));
        let fresh = self.told.song != song;
        if fresh {
            media.show(&Card {
                title: &part.title,
                artist: part.artist.as_deref(),
                album: part.album.as_deref(),
                cover: None,
                seconds: part.duration,
            });
            media.buttons(true, true);
        }
        let expected = if self.told.playing {
            self.told.position + (now - self.told.at) / 1000.0
        } else {
            self.told.position
        };
        if fresh || self.told.playing != part.playing || (position - expected).abs() > MEDIA_STEP_S
        {
            media.playback(part.playing, position);
            self.told = Told {
                song,
                playing: part.playing,
                position,
                at: now,
            };
        }
    }

    fn media(&mut self, command: MediaCommand) {
        use vm::PlayerIntent as P;
        let intent = match command {
            MediaCommand::Play => P::Play,
            MediaCommand::Pause => P::Pause,
            MediaCommand::Toggle => P::Toggle,
            MediaCommand::Next => P::Next,
            MediaCommand::Previous => P::Previous,
            // The panel's stop keeps the song, as the Mac does.
            MediaCommand::Stop => P::Pause,
            MediaCommand::SeekTo(s) => P::Seek(s),
            MediaCommand::SeekBy(s) => {
                let Some(at) = self.desk.session().map(|session| {
                    let a = session.player.now().anchor;
                    a.pos + a.rate * (session.player.mono_now() - a.mono_at)
                }) else {
                    return;
                };
                P::Seek((at + s).max(0.0))
            }
        };
        // The panel shows the player here, also while another device plays.
        if let Some(s) = self.desk.session() {
            s.player.send(intent);
        }
    }
}

/// The tree of the pages starts under the caption strip.
fn shift(nodes: &mut [swiftly_ui::a11y::A11yNode], dy: f32) {
    for n in nodes {
        if let Some(b) = &mut n.bounds {
            b[1] += dy;
        }
        shift(&mut n.children, dy);
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.run.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(run) => self.run = Some(run),
            Err(e) => {
                self.failure = Some(e);
                event_loop.exit();
                return;
            }
        }
        // Windows sends a hidden window no redraw: its first picture is drawn here, then it is shown.
        #[cfg(target_os = "windows")]
        {
            self.redraw(event_loop);
            if let Some(run) = &self.run {
                reveal(&run.window);
            }
        }
        self.ask();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        let now = self.now();
        let Some(run) = self.run.as_mut() else {
            return;
        };
        match event {
            UserEvent::Wake => {}
            UserEvent::Launched => {
                run.window.set_minimized(false);
                reveal(&run.window);
            }
            UserEvent::Media(c) => run.media(c),
            UserEvent::Access(e) => match e.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    run.a11y_active = true;
                    run.publish_tree();
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => run.a11y_active = false,
                accesskit_winit::WindowEvent::ActionRequested(req) => {
                    if let a11y_bridge::Wanted::Click(id) = a11y_bridge::wanted(&req)
                        && let Some(&(x, y)) = run.a11y_centres.get(&id)
                    {
                        let dy = run.strip_px() / run.desk.scale();
                        run.desk.click_at(x, y - dy, now);
                    }
                }
            },
        }
        run.window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let now = self.now();
        if let Some(run) = self.run.as_mut() {
            run.adapter.process_event(&run.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => self.leave(event_loop),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::ThemeChanged(_) => {
                if let Some(run) = &self.run {
                    run.window.set_theme(Some(window_rules::THEME));
                }
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false) => {
                if let Some(run) = self.run.as_mut() {
                    run.shown = None;
                    run.desk.set_front(true);
                }
                #[cfg(target_os = "windows")]
                if let Some(run) = &self.run {
                    swiftly_desktop::win_shell::keep_in_work_area(&run.window, metric::WINDOW_MIN);
                }
                self.ask();
            }
            WindowEvent::Occluded(true) => {
                if let Some(run) = self.run.as_mut() {
                    run.desk.set_front(false);
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                if let Some(run) = self.run.as_mut() {
                    run.desk.set_shift(self.mods.shift_key());
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let text = event.text.as_ref().map(|t| t.as_str());
                self.key(
                    &event.logical_key,
                    text,
                    event.state == ElementState::Pressed,
                    event.repeat,
                    event_loop,
                    now,
                );
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer_moved(position.x, position.y, now);
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(run) = self.run.as_mut() {
                    run.leave(now);
                }
                self.ask();
            }
            WindowEvent::Focused(on) => {
                self.active = on;
                if let Some(run) = self.run.as_mut() {
                    run.desk.set_active(on);
                    if on {
                        swiftly_desktop::win_dark::ensure(&run.window);
                        run.desk.came_back(now);
                    } else {
                        // A release goes to the window that has the focus now.
                        run.desk.cancel_press(now);
                        if let Some(s) = &mut run.strip {
                            s.cancel();
                        }
                    }
                }
                self.ask();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => self.primary(down, event_loop, now),
                    MouseButton::Right if down => {
                        if let Some(run) = self.run.as_mut()
                            && !run.in_strip(self.cursor_px.1)
                        {
                            run.desk.secondary(now);
                        }
                        self.ask();
                    }
                    MouseButton::Back if down => {
                        if let Some(run) = self.run.as_mut() {
                            run.desk.back();
                        }
                        self.ask();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(run) = self.run.as_mut() {
                    let shift = self.mods.shift_key();
                    match delta {
                        MouseScrollDelta::LineDelta(x, y) => run.desk.wheel(x, y, true, shift, now),
                        MouseScrollDelta::PixelDelta(p) => {
                            let k = f64::from(run.desk.scale());
                            let (x, y) = ((p.x / k) as f32, (p.y / k) as f32);
                            run.desk.wheel(x, y, false, shift, now);
                        }
                    }
                }
                self.ask();
            }
            WindowEvent::Ime(ime) => {
                let ev = match ime {
                    Ime::Preedit(text, cursor) => TextInputEvent::Preedit { text, cursor },
                    Ime::Commit(text) => TextInputEvent::Commit(text),
                    Ime::Enabled | Ime::Disabled => TextInputEvent::CancelComposition,
                };
                if let Some(run) = self.run.as_mut() {
                    run.desk.text(&ev, now);
                }
                self.ask();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = self.now();
        let mut at = self.retry_at;
        if let Some(t) = self.run.as_ref().and_then(|r| r.desk.next_wake(now)) {
            at = Some(at.map_or(t, |a| a.min(t)));
        }
        let (due, at) = self.wake.plan(now, at, RETRY_MS);
        if due {
            self.retry_at = None;
            self.ask();
        }
        event_loop.set_control_flow(match at {
            Some(t) => ControlFlow::WaitUntil(self.start + Duration::from_secs_f64(t / 1000.0)),
            None => ControlFlow::Wait,
        });
    }
}
