//! Pictures without a window: signs in to a local test server and writes a PNG of a page.
//!
//! `SWIFTLY_MUSIC_PROOF=http://127.0.0.1:47533` turns it on; only this computer's own addresses are taken. Further:
//! `SWIFTLY_MUSIC_PROOF_PNG` (the file, needed), `_USER` and `_PASSWORD` (both "fixture"), `_SIZE` (`1280x800` window
//! points), `_SCALE` (`2`), `_STEPS` (see [`Step`], separated by spaces). The run needs a folder of its own in
//! `SWIFTLY_CONFIG_DIR` and `SWIFTLY_MUTE=1`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use swiftly_desktop::window_strip::WindowStrip;
use swiftly_music_vm as vm;
use swiftly_render::DrawList;

use crate::desk::{Desk, ui_scale};
use crate::nav::Route;
use crate::wire::Wiring;
use crate::{metric, window};

/// Prefix of every variable.
const ENV: &str = "SWIFTLY_MUSIC_PROOF";
/// A page has this long to come.
const PATIENCE: Duration = Duration::from_secs(30);
/// Nothing moves any more after this many quiet frames.
const QUIET_FRAMES: u32 = 45;
const FRAME: Duration = Duration::from_millis(10);

/// One thing done before the picture is taken.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// `sign-in`: stays on the sign-in, nothing is typed.
    SignIn,
    /// `credentials`: the address is sent, the name and password are asked for.
    Credentials,
    /// `album:<id>`, `artist:<id>`, `playlist:<id>`, `genre:<name>` (`_` is a space), `favourites`, `downloaded`, `requests`,
    /// `outside:album=<id>`: opens a page.
    Open(Route),
    /// `play`: plays the open page until its first second was heard.
    Play,
    /// `tap:<key>`: a click on a node.
    Tap(String),
    /// `menu:<key>`: a right click on a node.
    Menu(String),
    /// `last`: the last row of the open menu, by the keyboard.
    Last,
    /// `hover:<key>`: the pointer rests on a node.
    Hover(String),
    /// `scroll:<points>`: the page moves down.
    Scroll(f32),
    /// `who:<names>`: "Wer hört?" over the window, with invented people (`Mara,Jonas`).
    Who(Vec<String>),
    /// `asks`: the server takes requests from now on, with invented ones; `arrived`: one of them has come in as well.
    Asks(bool),
    /// `supporter`: the person supports Swiftly. Debug builds only.
    Supporter,
    /// `support`: the ways to the support window stand, the hint on Start too, with an invented code. Debug builds with the
    /// feature `share` only.
    #[cfg(feature = "share")]
    Support,
    /// `supportcomes`: the phone agrees to the invented code, the open window says thanks. Without motion: the ticket sways for
    /// ever. Debug builds with the feature `share` only.
    #[cfg(feature = "share")]
    SupportComes,
    /// `type:<text>`: text into the field with the keyboard (`_` is a space).
    Type(String),
}

impl Step {
    fn parse(word: &str) -> Result<Self, String> {
        let (name, value) = word.split_once(':').unwrap_or((word, ""));
        Ok(match (name, value) {
            ("sign-in", "") => Self::SignIn,
            ("credentials", "") => Self::Credentials,
            ("play", "") => Self::Play,
            ("favourites", "") => Self::Open(Route::Favourites),
            ("asks", "") => Self::Asks(false),
            ("arrived", "") => Self::Asks(true),
            ("requests", "") => Self::Open(Route::Requests),
            #[cfg(debug_assertions)]
            ("supporter", "") => Self::Supporter,
            #[cfg(all(debug_assertions, feature = "share"))]
            ("support", "") => Self::Support,
            #[cfg(all(debug_assertions, feature = "share"))]
            ("supportcomes", "") => Self::SupportComes,
            ("outside", key) if key.contains('=') => {
                Self::Open(Route::Outside(key.replacen('=', ":", 1)))
            }
            ("downloaded", "") => Self::Open(Route::Downloaded),
            ("album", id) if !id.is_empty() => Self::Open(Route::Album(id.to_owned())),
            ("artist", id) if !id.is_empty() => Self::Open(Route::Artist(id.to_owned())),
            ("playlist", id) if !id.is_empty() => Self::Open(Route::Playlist(id.to_owned())),
            ("genre", name) if !name.is_empty() => Self::Open(Route::Genre(name.replace('_', " "))),
            ("tap", key) if !key.is_empty() => Self::Tap(key.to_owned()),
            ("menu", key) if !key.is_empty() => Self::Menu(key.to_owned()),
            ("last", "") => Self::Last,
            ("hover", key) if !key.is_empty() => Self::Hover(key.to_owned()),
            ("type", text) if !text.is_empty() => Self::Type(text.replace('_', " ")),
            ("who", names) if !names.is_empty() => {
                Self::Who(names.split(',').map(str::to_owned).collect())
            }
            ("scroll", points) => Self::Scroll(
                points
                    .parse()
                    .map_err(|_| format!("not a number of points: {word}"))?,
            ),
            _ => return Err(format!("unknown step: {word}")),
        })
    }
}

/// What is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// The test server on this computer.
    pub server: String,
    /// The name of its test account.
    pub user: String,
    /// Its password.
    pub password: String,
    /// The picture.
    pub png: PathBuf,
    /// The window in points.
    pub size: (u32, u32),
    /// Pixels per window point.
    pub scale: f32,
    /// What happens before the picture.
    pub steps: Vec<Step>,
}

/// Whether `address` is this computer: a proof never signs in anywhere else.
pub fn is_local(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.parse::<u16>().is_ok() => name,
        Some(_) => return false,
        None => host,
    };
    name == "127.0.0.1" || name == "localhost"
}

impl Wish {
    /// The wish in the environment; `None`: an ordinary start.
    pub fn from_env() -> Option<Result<Self, String>> {
        let server = std::env::var(ENV).ok().filter(|s| !s.is_empty())?;
        Some(Self::read(server, |name| {
            std::env::var(format!("{ENV}_{name}")).ok()
        }))
    }

    /// The wish for `server` with the further values `get` knows.
    pub fn read(server: String, get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        if !is_local(&server) {
            return Err(format!("{ENV} takes only a server on this computer"));
        }
        let size = match get("SIZE") {
            None => (metric::WINDOW.0 as u32, metric::WINDOW.1 as u32),
            Some(s) => s
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                .filter(|(w, h)| (320..=4000).contains(w) && (240..=4000).contains(h))
                .ok_or("SIZE is not like 1280x800")?,
        };
        let scale = match get("SCALE") {
            None => 2.0,
            Some(s) => s
                .parse()
                .ok()
                .filter(|v| (0.5..=4.0).contains(v))
                .ok_or("SCALE is not a number from 0.5 to 4")?,
        };
        Ok(Self {
            server,
            user: get("USER").unwrap_or_else(|| "fixture".to_owned()),
            password: get("PASSWORD").unwrap_or_else(|| "fixture".to_owned()),
            png: get("PNG").map(PathBuf::from).ok_or("PNG is missing")?,
            size,
            scale,
            steps: get("STEPS")
                .unwrap_or_default()
                .split_whitespace()
                .map(Step::parse)
                .collect::<Result<_, _>>()?,
        })
    }
}

/// A desk with a clock, driven without a window.
pub struct Stage {
    /// The desk.
    pub desk: Desk,
    start: Instant,
    last: Option<DrawList>,
}

impl Stage {
    /// A desk of `size` window points over the stores in the app's folder.
    pub fn open(size: (u32, u32), scale: f32) -> Result<Self, String> {
        let wiring = Wiring::open(
            &swiftly_desktop::store::config_dir(),
            swiftly_l10n::current_locale(),
            Arc::new(|| {}),
        )?;
        let px = (
            (size.0 as f32 * scale).round() as u32,
            (size.1 as f32 * scale).round() as u32,
        );
        Ok(Self {
            desk: Desk::new(
                window::desk_size(px, scale, true),
                ui_scale(scale),
                swiftly_desktop::frame_surface::app_cx(),
                wiring,
            ),
            start: Instant::now(),
            last: None,
        })
    }

    /// Milliseconds since the start.
    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// One frame.
    pub fn step(&mut self) {
        let now = self.now();
        self.last = Some(self.desk.frame(now));
        std::thread::sleep(FRAME);
    }

    /// Frames until `done`; an error names what was waited for.
    pub fn until(&mut self, what: &str, done: impl Fn(&Desk) -> bool) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        while !done(&self.desk) {
            if Instant::now() > end {
                return Err(format!("waited in vain for {what}"));
            }
            self.step();
        }
        Ok(())
    }

    /// Frames until the page and its pictures are there and stand still.
    pub fn settle(&mut self) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        let mut quiet = 0;
        while quiet < QUIET_FRAMES {
            if Instant::now() > end {
                return Err("the page never came to rest".to_owned());
            }
            self.step();
            quiet = if self.desk.settled() { quiet + 1 } else { 0 };
        }
        Ok(())
    }

    /// Types the account into the sign-in and waits for Start.
    pub fn sign_in(&mut self, server: &str, user: &str, password: &str) -> Result<(), String> {
        self.address(server, user, password)?;
        let now = self.now();
        self.desk.type_sign_in(server, user, password, now);
        self.until("the sign-in", Desk::signed_in)?;
        self.settle()
    }

    fn address(&mut self, server: &str, user: &str, password: &str) -> Result<(), String> {
        let now = self.now();
        self.desk.type_sign_in(server, user, password, now);
        self.until("the step after the address", |d| {
            d.sign_in_step() == Some(vm::SignInStep::Credentials)
        })
    }

    /// The pointer goes to the node with `key`.
    pub fn point_at(&mut self, key: &str) -> Result<(), String> {
        self.until(key, |d| d.place_of(key).is_some())?;
        let (x, y) = self.desk.place_of(key).ok_or(key)?;
        let now = self.now();
        self.desk.pointer_move(x, y, now);
        self.step();
        Ok(())
    }

    /// A click on the node with `key`.
    pub fn tap(&mut self, key: &str) -> Result<(), String> {
        self.point_at(key)?;
        let now = self.now();
        self.desk.press(true, now);
        self.step();
        let now = self.now();
        self.desk.press(false, now);
        self.step();
        Ok(())
    }

    /// The server takes requests from now on: invented ones, with the covers Start has.
    pub fn script_requests(&mut self, arrived: bool) -> Result<(), String> {
        let session = self.desk.session().ok_or("nobody is signed in")?;
        let rails = session.start.rails();
        let covers: Vec<String> = rails
            .rails
            .iter()
            .flat_map(|r| &r.tiles)
            .filter_map(|t| t.images.as_ref()?.px600.clone())
            .collect();
        session.script_requests(crate::proof_asks::part(&covers, arrived));
        self.step();
        Ok(())
    }

    fn perform(&mut self, step: &Step, wish: &Wish) -> Result<(), String> {
        match step {
            Step::SignIn => {}
            Step::Credentials => self.address(&wish.server, &wish.user, &wish.password)?,
            Step::Open(route) => self.desk.open(route.clone()),
            Step::Play => {
                self.tap("page-play")?;
                self.until("the first second of the song", |d| {
                    d.session().is_some_and(|s| {
                        let part = s.player.now();
                        let a = part.anchor;
                        part.playing && a.pos + a.rate * (s.player.mono_now() - a.mono_at) > 1.0
                    })
                })?;
            }
            Step::Tap(key) => self.tap(key)?,
            Step::Menu(key) => {
                self.point_at(key)?;
                let now = self.now();
                self.desk.secondary(now);
            }
            Step::Last => {
                self.until("a menu", |d| d.menu_is_open())?;
                for key in [
                    swiftly_ui::NavKey::Arrow(swiftly_ui::Dir::Up),
                    swiftly_ui::NavKey::Enter,
                ] {
                    let now = self.now();
                    self.desk.nav_key(key, true, now);
                    self.step();
                }
            }
            Step::Hover(key) => self.point_at(key)?,
            Step::Scroll(points) => {
                // Between the sidebar and the right edge, where the page is.
                let now = self.now();
                let (x, y) = (metric::SIDEBAR + 500.0, 400.0);
                self.desk.pointer_move(x, y, now);
                self.desk.wheel(0.0, -points, false, false, now);
            }
            Step::Who(names) => {
                // The people of the picture are invented: the server of the proofs has one account.
                let rows = self.desk.wiring().core.accounts().rows.clone();
                let one = rows.first().ok_or("nobody is signed in")?;
                let address = one.key.split('|').next().unwrap_or_default();
                let rows: Vec<vm::AccountRow> = names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| vm::AccountRow {
                        key: format!("{address}|{name}"),
                        user_name: name.clone(),
                        active: i == 0,
                        image_url: None,
                        ..one.clone()
                    })
                    .collect();
                // The ground drifts for ever: a picture needs it still.
                self.desk.set_reduce_motion(true);
                self.desk.show_who(&rows);
            }
            Step::Asks(arrived) => self.script_requests(*arrived)?,
            Step::Supporter => self.desk.pretend_support(true),
            #[cfg(feature = "share")]
            Step::Support => self.desk.pretend_way_to_support(),
            #[cfg(feature = "share")]
            Step::SupportComes => {
                self.desk.set_reduce_motion(true);
                self.desk.pretend_support_comes();
            }
            Step::Type(text) => {
                let now = self.now();
                self.desk
                    .text(&swiftly_text::TextInputEvent::Text(text.clone()), now);
            }
        }
        self.settle()
    }

    /// What the last picture shows where the node with this key stands.
    pub fn seen(&self, key: &str) -> Result<Vec<u8>, String> {
        let list = self.last.as_ref().ok_or("no picture yet")?;
        let k = self.desk.scale();
        let [x, y, w, h] = self.desk.frame_of(key).ok_or(key)?.map(|v| v * k);
        let image = self.desk.picture(list);
        let across = x.max(0.0) as usize..((x + w) as usize).min(image.width);
        Ok((y.max(0.0) as usize..((y + h) as usize).min(image.height))
            .flat_map(|row| across.clone().map(move |at| (row, at)))
            .flat_map(|(row, at)| {
                let from = (row * image.width + at) * 4;
                image.pixels[from..from + 4].iter().copied()
            })
            .collect())
    }

    /// Writes the last picture, with the caption strip over it.
    pub fn write(&mut self, png: &std::path::Path, width: u32, scale: f32) -> Result<(), String> {
        let now = self.now();
        let list = self.last.take().ok_or("no picture yet")?;
        let px = (width as f32 * scale).round() as u32;
        let mut strip = window::strip_of(px, scale, self.desk.cx());
        strip.set_window_state(false, true);
        let dy = WindowStrip::height_px(scale) as f32 / self.desk.scale();
        strip.set_tint(self.desk.strip_tint());
        let whole = window::under_strip(&list, &mut strip, dy, now);
        let (soft, letters) = whole.soft_letters();
        eprintln!("soft letters: {soft} of {letters}");
        self.desk.picture(&whole).write_png(png)?;
        self.last = Some(list);
        Ok(())
    }
}

/// Draws the picture.
pub fn run(wish: &Wish) -> Result<(), String> {
    if std::env::var_os("SWIFTLY_MUTE").is_none() {
        return Err("a proof runs without sound: set SWIFTLY_MUTE=1".to_owned());
    }
    let mut stage = Stage::open(wish.size, wish.scale)?;
    let stays_out = matches!(wish.steps.first(), Some(Step::SignIn | Step::Credentials));
    if stays_out || stage.desk.signed_in() {
        stage.settle()?;
    } else {
        stage.sign_in(&wish.server, &wish.user, &wish.password)?;
    }
    for step in &wish.steps {
        stage.perform(step, wish)?;
    }
    stage.write(&wish.png, wish.size.0, wish.scale)
}
