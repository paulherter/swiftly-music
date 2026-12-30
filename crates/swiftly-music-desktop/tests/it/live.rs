//! The whole desk against the fixture server of `Werkzeuge/` on this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use swiftly_music_desktop::nav::Route;
use swiftly_music_desktop::proof::Stage;
use swiftly_music_vm as vm;
use swiftly_music_vm::DownloadState;
use swiftly_text::TextInputEvent;
use swiftly_ui::a11y::A11yNode;
use swiftly_ui::{Dir, NavKey};

struct Server {
    child: Child,
    address: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn server() -> Option<Server> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .ok()?
        .port();
    listening(port)
}

fn listening(port: u16) -> Option<Server> {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../Werkzeuge/music-fixture-server.py"
    );
    let mut child = Command::new("python3")
        .args([script, "--port", &port.to_string()])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Its first line says that it listens.
    let mut line = String::new();
    BufReader::new(child.stdout.take()?)
        .read_line(&mut line)
        .ok()?;
    line.contains("127.0.0.1").then(|| Server {
        child,
        address: format!("http://127.0.0.1:{port}"),
    })
}

/// Whether something with this key stands on the screen.
fn there(d: &swiftly_music_desktop::desk::Desk, key: &str) -> bool {
    d.place_of(key).is_some()
}

/// Every name of `names` is an element of its own for a screen reader, and it can be pressed. What only lies under others to
/// catch a click must not swallow them. With `beside`, only what stands level with that element counts: the page above the
/// player has a play button too.
fn reads(
    d: &swiftly_music_desktop::desk::Desk,
    beside: Option<&str>,
    names: &[&'static str],
) -> Result<(), String> {
    /// Half the height of the player bar, in points.
    const LEVEL: f32 = 40.0;
    fn walk(nodes: &[A11yNode], level: Option<f32>, out: &mut Vec<String>) {
        for n in nodes {
            let here = level.is_none_or(|y| {
                (n.bounds).is_some_and(|[_, top, _, h]| (top + h / 2.0 - y).abs() < LEVEL)
            });
            if n.activatable && here {
                out.push(n.label.clone());
            }
            if !n.merge {
                walk(&n.children, level, out);
            }
        }
    }
    let level = match beside {
        Some(key) => Some(d.place_of(key).ok_or_else(|| format!("no {key}"))?.1),
        None => None,
    };
    let mut said = Vec::new();
    walk(&d.a11y_nodes(), level, &mut said);
    let missing: Vec<&str> = (names.iter().copied())
        .filter(|name| !said.iter().any(|s| s == swiftly_l10n::tr(name)))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("a screen reader misses {missing:?} in {said:#?}"))
    }
}

/// One test, because one process has one profile and one account.
#[test]
fn from_the_sign_in_to_a_song_that_plays() -> Result<(), String> {
    if std::env::var_os("SWIFTLY_MUTE").is_none() {
        swiftly_test_support::skip!(Ok(()); "SWIFTLY_MUTE=1 is not set, and a test makes no sound");
    }
    let Some(server) = server() else {
        swiftly_test_support::skip!(Ok(()); "python3 or the fixture server is missing");
    };
    let mut stage = Stage::open((1280, 800), 1.0)?;
    assert!(!stage.desk.signed_in());
    stage.settle()?;
    // The first page asks which server it is; its three tiles stand in the middle of the window, not of its glow.
    let middle = |stage: &Stage, key: &str| -> Result<(), String> {
        let (x, _) = stage.desk.place_of(key).ok_or(key)?;
        let x = x * stage.desk.scale();
        if (x - 640.0).abs() < 1.0 {
            Ok(())
        } else {
            Err(format!("{key} stands at {x}"))
        }
    };
    middle(&stage, "service-jellyfin")?;
    assert!(stage.desk.place_of("sign-in-back").is_none());
    stage.tap("service-navidrome")?;
    stage.settle()?;
    middle(&stage, "sign-in-go")?;
    stage.tap("sign-in-back")?;
    stage.settle()?;
    assert!(stage.desk.place_of("service-engine").is_some());
    own_headers_are_entered(&mut stage)?;
    stage.sign_in(&server.address, "fixture", "fixture")?;
    let core = &stage.desk.wiring().core;
    let rows = core.accounts().rows.clone();
    let key = rows.iter().find(|r| r.active).ok_or("no account")?;
    let names: Vec<String> = core
        .own_headers(&key.key)
        .into_iter()
        .map(|h| h.name)
        .collect();
    assert_eq!(names, ["X-Door", "X-Second"]);

    // The sidebar stands as on the Mac: Start and the heading under it are 44 high with 12 between them.
    let y = |key: &str| {
        stage
            .desk
            .place_of(key)
            .map(|(_, y)| y)
            .ok_or(key.to_owned())
    };
    let pitch = y("sidebar-library")? - y("place:Start")?;
    assert!((pitch - 56.0).abs() < 0.6, "{pitch}");

    who_listens_is_asked_and_left(&mut stage)?;

    stage.desk.open(Route::Album("al1".to_owned()));
    stage.settle()?;
    assert!(stage.desk.place_of("page-play").is_some());

    // The right click opens the song's menu, Esc closes it and stays on the page.
    stage.point_at("song:1")?;
    let now = stage.now();
    stage.desk.secondary(now);
    stage.step();
    assert!(stage.desk.menu_is_open());
    assert!(stage.desk.escape(now));
    assert!(!stage.desk.menu_is_open());
    assert!(stage.desk.place_of("page-play").is_some());

    stage.tap("page-play")?;
    stage.until("the song", |d| {
        d.session().is_some_and(|s| s.player.now().playing)
    })?;
    assert!(stage.desk.place_of("player-play").is_some());
    stage.desk.player(vm::PlayerIntent::Pause);
    stage.until("the pause", |d| {
        d.session().is_some_and(|s| !s.player.now().playing)
    })?;
    stage.settle()?;
    reads(
        &stage.desk,
        Some("player-play"),
        &[
            "Zufall",
            "Vorheriger Titel",
            "Abspielen",
            "Nächster Titel",
            "Wiederholen",
            "Abspielstelle",
            "Songtext",
            "Warteschlange",
            "Ton aus",
            "Lautstärke",
        ],
    )?;
    the_column_opens_changes_and_closes(&mut stage)?;
    a_narrow_window_is_read_out(&mut stage)?;
    a_marked_song_leaves_through_its_playlists(&mut stage)?;
    an_album_is_loaded_and_goes_again(&mut stage)?;

    assert!(stage.desk.back());
    stage.settle()?;
    assert!(stage.desk.place_of("page-play").is_none());

    every_page_opens(&mut stage)?;
    a_tile_has_a_menu(&mut stage)?;
    removed_songs_come_back_from_another_page(&mut stage)?;
    the_search_finds_and_goes_back(&mut stage)?;
    a_new_playlist_is_asked_for(&mut stage)?;
    what_is_missing_is_asked_for(&mut stage)?;
    the_profile_picture_opens_a_menu(&mut stage)?;
    the_settings_open_and_close(&mut stage)?;
    nothing_moves_behind_a_window(&mut stage)?;
    the_wheel_sets_the_volume(&mut stage)?;
    escape_leads_out_of_the_settings_step_by_step(&mut stage)?;
    who_supports_finds_the_look_in_the_account(&mut stage)?;
    #[cfg(feature = "share")]
    the_support_window_opens_and_closes(&mut stage)?;
    a_click_beside_the_settings_closes_them(&mut stage)?;
    a_sign_in_runs_out(&mut stage, &server)?;
    the_server_goes_and_comes_back(&mut stage, server)
}

/// Clicks `count` times at a point of the window.
fn clicks(stage: &mut Stage, (x, y): (f32, f32), count: usize) {
    for _ in 0..count {
        let now = stage.now();
        stage.desk.pointer_move(x, y, now);
        stage.desk.press(true, now);
        stage.step();
        let now = stage.now();
        stage.desk.press(false, now);
        stage.step();
    }
}

/// Text fields answer the mouse as in every PC app: the first press gives the keyboard, a click takes the mark away, a double
/// click takes the word (beside the text the nearest one), a triple click everything, a drag and Shift mark. The field is
/// empty before and after.
fn a_field_answers_clicks(stage: &mut Stage, key: &str) -> Result<(), String> {
    let marked = |stage: &Stage, want: &str, what: &str| {
        let got = stage.desk.marked_text();
        if got.as_deref() == Some(want) {
            Ok(())
        } else {
            Err(format!("{key}: {what} marks {got:?}, not {want:?}"))
        }
    };
    // The keyboard comes with the press, not with the release.
    stage.point_at(key)?;
    let now = stage.now();
    stage.desk.press(true, now);
    assert!(stage.desk.wants_text(), "{key}");
    stage.desk.press(false, now);
    stage.settle()?;
    let now = stage.now();
    let words = TextInputEvent::Text("nord big licht".to_owned());
    assert!(stage.desk.text(&words, now));
    stage.settle()?;
    let [left, top, w, h] = stage.desk.frame_of("field.text").ok_or("no text")?;
    let [field_left, _, field_w, _] = stage.desk.frame_of(key).ok_or("no field")?;
    let y = top + h / 2.0;
    if left < field_left || left + w > field_left + field_w {
        return Err(format!("{key}: the text of another field is found"));
    }
    let beside = left + w + 12.0;
    clicks(stage, (left + 4.0, y), 2);
    marked(stage, "nord", "a double click")?;
    clicks(stage, (beside, y), 2);
    marked(stage, "licht", "a double click beside the text")?;
    clicks(stage, (beside, y), 1);
    marked(stage, "nord big licht", "a triple click")?;
    clicks(stage, (left + 1.0, y), 1);
    marked(stage, "", "a click")?;
    stage.desk.set_shift(true);
    clicks(stage, (beside + 6.0, y), 1);
    stage.desk.set_shift(false);
    marked(stage, "nord big licht", "a click with Shift")?;
    let now = stage.now();
    stage.desk.pointer_move(beside, y, now);
    stage.desk.press(true, now);
    stage.desk.pointer_move(left - 1.0, y, now);
    stage.step();
    let now = stage.now();
    stage.desk.press(false, now);
    marked(stage, "nord big licht", "a drag")?;
    let now = stage.now();
    let gone = TextInputEvent::Key(
        swiftly_text::EditKey::Backspace,
        swiftly_text::Mods::default(),
    );
    assert!(stage.desk.text(&gone, now));
    stage.settle()
}

/// "Erweitert" under the address: one header is added, one taken out again, one stays typed.
fn own_headers_are_entered(stage: &mut Stage) -> Result<(), String> {
    stage.tap("service-navidrome")?;
    stage.settle()?;
    assert!(stage.desk.place_of("field-header-name").is_none());
    a_field_answers_clicks(stage, "field-address")?;
    stage.tap("sign-in-advanced")?;
    stage.settle()?;
    let write = |stage: &mut Stage, name: &str| {
        let now = stage.now();
        stage.desk.text(&TextInputEvent::Text(name.to_owned()), now);
        assert!(stage.desk.next_field(false, now));
        let value = TextInputEvent::Text("invented".to_owned());
        stage.desk.text(&value, now);
        stage.step();
    };
    for name in ["X-Wrong", "X-Door"] {
        write(stage, name);
        let now = stage.now();
        stage.desk.submit(now);
        stage.settle()?;
    }
    stage.tap("sign-in-header-drop:X-Wrong")?;
    stage.settle()?;
    assert!(stage.desk.place_of("sign-in-header-drop:X-Wrong").is_none());
    assert!(stage.desk.place_of("sign-in-header-drop:X-Door").is_some());
    stage.tap("field-header-name")?;
    write(stage, "X-Second");
    Ok(())
}

impl Server {
    /// Switches what the server plays (`/fixture/mode`).
    fn plays(&self, state: &str) -> Result<(), String> {
        let host = self.address.trim_start_matches("http://");
        let mut line = TcpStream::connect(host).map_err(|e| e.to_string())?;
        let ask = format!(
            "GET /fixture/mode?state={state} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        );
        line.write_all(ask.as_bytes()).map_err(|e| e.to_string())?;
        let mut said = [0_u8; 12];
        line.read_exact(&mut said).map_err(|e| e.to_string())?;
        if said.ends_with(b"200") {
            Ok(())
        } else {
            Err(format!("the server does not play {state}"))
        }
    }
}

/// The server refuses the stored sign-in: a card on Start, the page that cannot load, and the password that ends both.
fn a_sign_in_runs_out(stage: &mut Stage, server: &Server) -> Result<(), String> {
    stage.tap("place:Start")?;
    stage.settle()?;
    server.plays("expired")?;
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    session.start.send(vm::StartIntent::Refresh);
    stage.until("the card", |d| there(d, "expired-again"))?;
    stage.tap("expired-close")?;
    stage.settle()?;
    assert!(!there(&stage.desk, "expired-again"));

    stage.desk.open(Route::Album("al11".to_owned()));
    stage.until("the page", |d| there(d, "status-action"))?;
    // "Anderes Konto" begins with the first page; the account that ran out stays, and the way back leads to the page.
    stage.tap("status-action")?;
    stage.settle()?;
    stage.tap("sign-in-other")?;
    stage.settle()?;
    assert!(there(&stage.desk, "service-jellyfin"));
    assert!(!there(&stage.desk, "field-password"));
    let accounts = stage.desk.wiring().core.accounts();
    assert!(accounts.active().is_some_and(|a| a.expired));
    assert!(stage.desk.back());
    // The page stands behind the settings all the time: it is back once their window is gone.
    let in_front =
        |d: &swiftly_music_desktop::desk::Desk, key: &str| there(d, key) && !there(d, "window");
    stage.until("the page again", |d| in_front(d, "status-action"))?;

    // Who and where are known: only the password is asked for, also by a server that does not answer.
    server.plays("down")?;
    stage.tap("status-action")?;
    stage.settle()?;
    let now = stage.now();
    let word = TextInputEvent::Text("fixture".to_owned());
    assert!(stage.desk.text(&word, now));
    stage.desk.submit(now);
    stage.settle()?;
    assert!(there(&stage.desk, "field-password"));
    assert!(!there(&stage.desk, "field-name"));
    assert!(!there(&stage.desk, "field-address"));
    // Where its words begin and end is secret: a double click takes the whole password.
    let [left, top, _, h] = stage.desk.frame_of("field.text").ok_or("no password")?;
    clicks(stage, (left + 4.0, top + h / 2.0), 2);
    assert_eq!(stage.desk.marked_text().as_deref(), Some("fixture"));
    // It is back: the same button asks it once more and sends what was typed.
    server.plays("ok")?;
    let now = stage.now();
    stage.desk.submit(now);
    // Signed in, the settings go too.
    stage.until("the app", |d| in_front(d, "profile"))?;
    stage.settle()?;
    let accounts = stage.desk.wiring().core.accounts();
    assert!(accounts.active().is_some_and(|a| !a.expired));
    assert_eq!(accounts.rows.len(), 1);
    Ok(())
}

/// A page that could not load, and the list that says that the server is away, come back without a tap.
fn the_server_goes_and_comes_back(stage: &mut Stage, server: Server) -> Result<(), String> {
    let port = server.address.rsplit(':').next();
    let port = port.and_then(|p| p.parse().ok()).ok_or("no port")?;
    drop(server);
    let playlists = |d: &swiftly_music_desktop::desk::Desk| {
        d.session().is_some_and(|s| {
            let view = s.shelf.view();
            view.outage.is_some() || matches!(view.screen, vm::LibraryScreen::Failed { .. })
        })
    };
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    session.shelf.send(vm::LibraryIntent::Refresh);
    stage.until("the sentence in the sidebar's list", playlists)?;
    stage.desk.open(Route::Album("al9".to_owned()));
    stage.settle()?;
    assert!(stage.desk.place_of("page-play").is_none());

    let _server = listening(port).ok_or("the server does not start again")?;
    stage.until("the page", |d| d.place_of("page-play").is_some())?;
    stage.until("the sidebar's list", |d| !playlists(d))
}

/// The question takes the window until it is left.
fn who_listens_is_asked_and_left(stage: &mut Stage) -> Result<(), String> {
    let rows = stage.desk.wiring().core.accounts().rows.clone();
    let mut two = rows.clone();
    two.extend(rows.iter().map(|r| vm::AccountRow {
        key: format!("{}-2", r.key),
        user_name: "Jonas".to_owned(),
        active: false,
        ..r.clone()
    }));
    stage.desk.set_reduce_motion(true);
    stage.desk.show_who(&two);
    stage.settle()?;
    assert!(stage.desk.who_asks());
    // Nothing behind it moves.
    stage.tap("sidebar-library")?;
    assert!(stage.desk.who_asks());
    let now = stage.now();
    assert!(stage.desk.escape(now));
    assert!(!stage.desk.who_asks());
    stage.settle()?;

    // By keyboard: the first key shows the person who is signed in, Enter keeps her.
    stage.desk.show_who(&two);
    stage.settle()?;
    let right = NavKey::Arrow(Dir::Right);
    for key in [right, right, NavKey::Arrow(Dir::Left)] {
        let now = stage.now();
        stage.desk.nav_key(key, true, now);
        stage.desk.nav_key(key, false, now);
        stage.step();
    }
    assert!(stage.desk.who_asks());
    let now = stage.now();
    stage.desk.nav_key(NavKey::Enter, true, now);
    stage.desk.nav_key(NavKey::Enter, false, now);
    assert!(!stage.desk.who_asks());
    stage.settle()?;
    stage.desk.set_reduce_motion(false);
    assert!(stage.desk.session().is_some());
    Ok(())
}

/// The profile picture opens its menu, and that the settings.
fn open_settings(stage: &mut Stage) -> Result<(), String> {
    stage.tap("profile")?;
    stage.until("the menu", |d| there(d, "people-settings"))?;
    stage.tap("people-settings")?;
    stage.settle()?;
    assert!(stage.desk.place_of("people-card").is_none());
    Ok(())
}

/// Under the profile picture stand the accounts, one more, the settings and signing out; Escape and a click beside close it.
fn the_profile_picture_opens_a_menu(stage: &mut Stage) -> Result<(), String> {
    let closed = |d: &swiftly_music_desktop::desk::Desk| !there(d, "people-card");
    stage.tap("profile")?;
    stage.settle()?;
    let people = stage.desk.wiring().core.accounts();
    let me = people.active().ok_or("nobody is signed in")?.key.clone();
    let person = format!("people:{me}");
    for row in [&*person, "people-add", "people-settings", "people-out"] {
        assert!(stage.desk.place_of(row).is_some(), "{row}");
    }
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.until("Escape", closed)?;

    // Whoever is signed in already stays.
    stage.tap("profile")?;
    stage.tap(&person)?;
    stage.until("the row", closed)?;
    let now_in = stage.desk.wiring().core.accounts();
    assert_eq!(now_in.active().map(|a| a.key.clone()), Some(me));

    // Down from nothing is the first row: past the only account and the new one stand the settings.
    stage.tap("profile")?;
    for key in [Dir::Down; 3] {
        let now = stage.now();
        stage.desk.nav_key(NavKey::Arrow(key), true, now);
    }
    let now = stage.now();
    stage.desk.nav_key(NavKey::Enter, true, now);
    stage.until("the settings", |d| there(d, "window"))?;
    stage.settle()?;
    assert!(stage.desk.place_of("people-card").is_none());
    stage.tap("place:close")?;
    stage.settle()?;

    // Signing out asks first.
    stage.tap("profile")?;
    stage.settle()?;
    stage.tap("people-out")?;
    stage.settle()?;
    reads(&stage.desk, None, &["Abbrechen", "Abmelden"])?;
    assert!(stage.desk.signed_in());
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.settle()?;
    assert!(stage.desk.signed_in());
    Ok(())
}

/// Every page of the settings, a window over the page they were opened on.
fn the_settings_open_and_close(stage: &mut Stage) -> Result<(), String> {
    let scale = stage.desk.scale();
    open_settings(stage)?;
    // A window over the app, which keeps its size and its place behind it.
    let [x, y, w, h] = stage.desk.frame_of("window").ok_or("no window")?;
    assert!(x > 0.0 && y > 0.0, "{x} {y}");
    assert!(w <= 860.0 && h <= 640.0, "{w} {h}");
    assert!((stage.desk.scale() - scale).abs() < f32::EPSILON);
    assert!(stage.desk.place_of("list-new").is_some());
    assert!(stage.desk.place_of("settings-out").is_some());
    // No switch for the lyrics any more: an old "off", here or from another device, does not last.
    let off = vm::MusicSettingsIntent::SetLyrics(false);
    stage.desk.wiring().core.settings().send(off);
    stage.until("the lyrics are on again", |d| {
        d.wiring().core.settings().part().lyrics
    })?;
    for (page, sign) in [
        ("settings-downloads", "settings-only"),
        ("settings-look", "settings-tint"),
        ("settings-server", "settings-headers"),
        ("settings-help", "settings-news"),
        ("settings-playback", "settings-equalizer"),
    ] {
        stage.tap(page)?;
        stage.settle()?;
        assert!(stage.desk.place_of(sign).is_some(), "{page}: {sign}");
    }
    // The lowest band goes up with the pointer.
    let (x, y) = stage.desk.place_of("settings-band:0").ok_or("no band")?;
    let now = stage.now();
    stage.desk.pointer_move(x, y, now);
    stage.desk.press(true, now);
    stage.desk.pointer_move(x, y - 60.0, now);
    stage.desk.press(false, now);
    stage.settle()?;
    let part = stage.desk.wiring().core.settings().part();
    assert_eq!(part.eq_preset, vm::EqPreset::Custom);
    assert!(part.eq_custom[0] > 0, "{:?}", part.eq_custom);

    // The X closes them.
    stage.tap("place:close")?;
    stage.settle()?;
    assert!(stage.desk.place_of("window").is_none());
    assert!((stage.desk.scale() - scale).abs() < f32::EPSILON);
    assert!(stage.desk.place_of("list-new").is_some());
    Ok(())
}

/// The pointer goes to the page's scroll bar, the wheel turns there if it should, and the pointer pulls the bar down.
fn pulls_the_bar(stage: &mut Stage, wheel: bool) -> Result<f64, String> {
    let [left, top, w, _] = stage.desk.frame_of("page-scroll").ok_or("no page")?;
    // Below the search row, which lies over the bar while a column stands beside the page.
    let (x, y) = (left + w - 6.0, top + 100.0);
    let now = stage.now();
    stage.desk.pointer_move(x, y, now);
    stage.step();
    if wheel {
        let now = stage.now();
        stage.desk.wheel(0.0, -1.0, true, false, now);
        stage.settle()?;
        let moved = stage.desk.scroll_offset();
        if moved.abs() > 0.01 {
            return Err(format!("the wheel moved the page to {moved}"));
        }
    }
    let now = stage.now();
    stage.desk.press(true, now);
    for by in [20.0, 60.0] {
        stage.step();
        let now = stage.now();
        stage.desk.pointer_move(x, y + by, now);
    }
    stage.step();
    let now = stage.now();
    stage.desk.press(false, now);
    stage.settle()?;
    Ok(stage.desk.scroll_offset())
}

/// With the settings open, the page behind them could still be scrolled at its bar. Neither the pointer nor a
/// key reaches it behind the settings, a question, or a menu.
fn nothing_moves_behind_a_window(stage: &mut Stage) -> Result<(), String> {
    use swiftly_music_desktop::desk::Desk;
    stage.desk.open(Route::Playlist("pl1".to_owned()));
    stage.settle()?;
    assert!(pulls_the_bar(stage, false)? > 40.0, "it can be pulled");
    assert!(stage.desk.back());
    stage.settle()?;
    stage.desk.open(Route::Playlist("pl1".to_owned()));
    stage.settle()?;
    let plays = |d: &Desk| d.session().is_some_and(|s| s.player.now().playing);
    assert!(!plays(&stage.desk));

    type Open = fn(&mut Stage) -> Result<(), String>;
    let opened: [(&str, Open, &str); 3] = [
        (
            "the settings",
            |s| {
                let now = s.now();
                s.desk.open_settings(now);
                s.settle()
            },
            "window",
        ),
        ("a question", |s| s.tap("sidebar-plus"), "field-question"),
        ("the menu", |s| s.tap("profile"), "people-card"),
    ];
    for (name, open, sign) in opened {
        open(stage)?;
        stage.settle()?;
        assert!(there(&stage.desk, sign), "{name}");
        // A click beside a window closes it: every try has it open anew.
        let moved = pulls_the_bar(stage, true)?;
        assert!(moved.abs() < 0.01, "{name}: {moved}");
        if !there(&stage.desk, sign) {
            open(stage)?;
            stage.settle()?;
        }
        // Space does not play, Ctrl+F does not type into the search behind it, the way back closes the window and no page.
        assert!(!stage.desk.space_plays(), "{name}");
        let now = stage.now();
        let typed = stage.desk.wants_text();
        stage.desk.focus_search(now);
        assert_eq!(stage.desk.wants_text(), typed, "{name}");
        assert!(stage.desk.back());
        stage.settle()?;
        assert!(!there(&stage.desk, sign), "{name}");
        assert!(there(&stage.desk, "page-play"), "{name}");
    }
    Ok(())
}

/// The wheel over the loudspeaker and over its slider: steps of 5 %, a touchpad without steps, and the page stands still.
fn the_wheel_sets_the_volume(stage: &mut Stage) -> Result<(), String> {
    let share = |stage: &Stage| -> Result<f64, String> {
        let s = stage.desk.session().ok_or("nobody is signed in")?;
        Ok(s.player.volume().volume)
    };
    let turn = |stage: &mut Stage, dy: f32, lines: bool| {
        let now = stage.now();
        stage.desk.wheel(0.0, dy, lines, false, now);
        stage.step();
    };
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    session.player.send(vm::PlayerIntent::SetVolume(0.5));
    stage.settle()?;
    let page = stage.desk.scroll_offset();
    let is = |stage: &Stage, wanted: f64| -> Result<(), String> {
        let now = share(stage)?;
        if (now - wanted).abs() < 0.001 {
            Ok(())
        } else {
            Err(format!("the volume is {now}, not {wanted}"))
        }
    };
    for key in ["player-mute", "player-volume"] {
        stage.point_at(key)?;
        turn(stage, 1.0, true);
        is(stage, 0.55)?;
        turn(stage, -1.0, true);
        turn(stage, -1.0, true);
        is(stage, 0.45)?;
        // Many turns at once are three.
        turn(stage, 9.0, true);
        is(stage, 0.6)?;
        turn(stage, -2.0, true);
        is(stage, 0.5)?;
        // A touchpad speaks in points, and none of them is lost.
        for _ in 0..24 {
            turn(stage, 1.0, false);
        }
        is(stage, 0.55)?;
        for _ in 0..24 {
            turn(stage, -1.0, false);
        }
        is(stage, 0.5)?;
    }
    // Down to nothing and up again.
    for _ in 0..12 {
        turn(stage, -1.0, true);
    }
    is(stage, 0.0)?;
    turn(stage, 1.0, true);
    is(stage, 0.05)?;
    // Silent stays silent on the way down; the way up begins at nothing.
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    session.player.send(vm::PlayerIntent::SetVolume(0.8));
    session.player.send(vm::PlayerIntent::SetMuted(true));
    stage.settle()?;
    turn(stage, -1.0, true);
    let muted = |s: &Stage| s.desk.session().is_some_and(|s| s.player.volume().muted);
    assert!(muted(stage));
    turn(stage, 1.0, true);
    assert!(!muted(stage));
    is(stage, 0.05)?;
    assert!((stage.desk.scroll_offset() - page).abs() < 0.01);

    // Behind the settings the wheel does not reach it.
    let (x, y) = stage.desk.place_of("player-volume").ok_or("no slider")?;
    let now = stage.now();
    stage.desk.open_settings(now);
    stage.settle()?;
    stage.desk.pointer_move(x, y, now);
    turn(stage, 1.0, true);
    is(stage, 0.05)?;
    let now = stage.now();
    assert!(stage.desk.escape(now));
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    session.player.send(vm::PlayerIntent::SetVolume(1.0));
    stage.settle()
}

/// Escape closes an open menu first, then the page over an area, then the window.
fn escape_leads_out_of_the_settings_step_by_step(stage: &mut Stage) -> Result<(), String> {
    let escape = |stage: &mut Stage| {
        let now = stage.now();
        assert!(stage.desk.escape(now));
        stage.settle()
    };
    open_settings(stage)?;
    stage.tap("settings-playback")?;
    stage.settle()?;
    let before = stage.desk.wiring().core.settings().part().eq_preset;
    stage.tap("settings-equalizer")?;
    stage.settle()?;
    assert!(stage.desk.place_of("window.menu").is_some());
    escape(stage)?;
    assert!(stage.desk.place_of("window.menu").is_none());
    assert!(stage.desk.place_of("settings-equalizer").is_some());
    let after = stage.desk.wiring().core.settings().part().eq_preset;
    assert_eq!(before, after);

    stage.tap("settings-help")?;
    stage.settle()?;
    stage.tap("settings-licences")?;
    stage.settle()?;
    assert!(stage.desk.place_of("settings-back").is_some());
    escape(stage)?;
    assert!(stage.desk.place_of("settings-back").is_none());
    assert!(stage.desk.place_of("settings-licences").is_some());
    escape(stage)?;
    assert!(stage.desk.place_of("window").is_none());
    assert!(stage.desk.place_of("profile").is_some());
    Ok(())
}

/// Without support nothing in the account leads to a page this build does not have; with it "Dein Look" leads to the looks.
fn who_supports_finds_the_look_in_the_account(stage: &mut Stage) -> Result<(), String> {
    open_settings(stage)?;
    assert!(!there(&stage.desk, "settings-your-look"));
    assert!(!there(&stage.desk, "settings-support"));
    stage.desk.pretend_support(true);
    stage.settle()?;
    assert!(!there(&stage.desk, "settings-support"));
    stage.tap("settings-your-look")?;
    stage.settle()?;
    assert!(there(&stage.desk, "settings-tint"));
    stage.desk.pretend_support(false);
    stage.tap("place:close")?;
    stage.settle()
}

/// The hint and the row lead to the support window. Escape closes it and leaves the settings open; "Look ausprobieren" leads
/// to the looks.
#[cfg(feature = "share")]
fn the_support_window_opens_and_closes(stage: &mut Stage) -> Result<(), String> {
    // Without the service's line there is no way to the window; with it the row stands, and nothing is asked before a tap.
    open_settings(stage)?;
    assert!(!there(&stage.desk, "settings-support"));
    stage.tap("place:close")?;
    stage.settle()?;
    stage.desk.connect_support();
    open_settings(stage)?;
    assert!(there(&stage.desk, "settings-support"));
    stage.tap("place:close")?;
    stage.settle()?;
    stage.desk.pretend_way_to_support();
    open_settings(stage)?;
    stage.tap("settings-support")?;
    stage.settle()?;
    assert!(there(&stage.desk, "support-page") && there(&stage.desk, "support-code"));
    let now = stage.now();
    stage.desk.nav_key(NavKey::Arrow(Dir::Right), true, now);
    stage.settle()?;
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.settle()?;
    assert!(!there(&stage.desk, "support-page") && there(&stage.desk, "window"));
    stage.tap("settings-support")?;
    stage.settle()?;
    stage.tap("support-try")?;
    stage.settle()?;
    assert!(!there(&stage.desk, "support-page") && there(&stage.desk, "settings-tint"));
    // The phone agrees: the window says thanks and stays, and the arrows turn the ticket.
    stage.desk.set_reduce_motion(true);
    stage.tap("place:close")?;
    open_settings(stage)?;
    stage.tap("settings-support")?;
    stage.settle()?;
    stage.desk.pretend_support_comes();
    stage.settle()?;
    assert!(there(&stage.desk, "support-turn") && !there(&stage.desk, "support-code"));
    let now = stage.now();
    stage.desk.nav_key(NavKey::Arrow(Dir::Right), true, now);
    stage.settle()?;
    stage.tap("support-home")?;
    stage.settle()?;
    assert!(!there(&stage.desk, "support-page") && !there(&stage.desk, "window"));
    stage.desk.set_reduce_motion(false);
    open_settings(stage)?;
    stage.settle()?;
    // Who supports by now is asked no more.
    assert!(!there(&stage.desk, "settings-support"));
    stage.desk.pretend_support(false);
    stage.tap("place:close")?;
    stage.settle()
}

/// A click beside the window closes it and nothing else; one on its own ground does nothing.
fn a_click_beside_the_settings_closes_them(stage: &mut Stage) -> Result<(), String> {
    let click = |stage: &mut Stage, x: f32, y: f32| {
        let now = stage.now();
        stage.desk.pointer_move(x, y, now);
        stage.desk.press(true, now);
        stage.desk.press(false, now);
        stage.settle()
    };
    let (new_x, new_y) = stage.desk.place_of("sidebar-plus").ok_or("no sidebar")?;
    open_settings(stage)?;
    let [x, y, w, h] = stage.desk.frame_of("window").ok_or("no window")?;
    // Under the areas nothing answers.
    click(stage, x + 40.0, y + h - 12.0)?;
    assert!(stage.desk.place_of("window").is_some());
    // The sidebar's plus, which stands behind the shade on every page, is not pressed.
    let beside = new_x < x || new_x > x + w || new_y < y || new_y > y + h;
    let (at_x, at_y) = if beside {
        (new_x, new_y)
    } else {
        (x / 2.0, y / 2.0)
    };
    click(stage, at_x, at_y)?;
    assert!(stage.desk.place_of("window").is_none());
    assert!(stage.desk.place_of("dialog-name").is_none());
    assert!(stage.desk.place_of("sidebar-plus").is_some());
    Ok(())
}

fn the_column_opens_changes_and_closes(stage: &mut Stage) -> Result<(), String> {
    let order = |d: &swiftly_music_desktop::desk::Desk| -> Vec<u64> {
        d.session().map_or_else(Vec::new, |s| {
            let queue = s.player.queue();
            let next = queue.rows.iter();
            next.filter(|r| r.place == vm::RowPlace::Upcoming)
                .map(|r| r.entry)
                .collect()
        })
    };
    stage.tap("player-queue")?;
    stage.settle()?;
    assert!(stage.desk.place_of("side-queue").is_some());
    reads(&stage.desk, None, &["Leeren"])?;
    let before = order(&stage.desk);
    assert!(before.len() > 2, "{before:?}");

    // At its grip the first song goes one place down.
    stage.point_at(&format!("queue:{}:grip", before[0]))?;
    let (x, y) = stage
        .desk
        .place_of(&format!("queue:{}:grip", before[0]))
        .ok_or("no grip")?;
    let now = stage.now();
    stage.desk.press(true, now);
    for step in 1..=12_u8 {
        let now = stage.now();
        stage.desk.pointer_move(x, y + 5.0 * f32::from(step), now);
        stage.step();
    }
    let now = stage.now();
    stage.desk.press(false, now);
    stage.settle()?;
    let after = order(&stage.desk);
    assert_eq!(after[..2], [before[1], before[0]]);

    // The list of the devices stands and goes again; the music plays here.
    stage.tap("player-devices")?;
    stage.step();
    assert!(stage.desk.menu_is_open());
    let here = stage
        .desk
        .session()
        .map(|s| s.connect.output().state.clone());
    assert_eq!(here, Some(vm::OutputState::ThisDevice));
    stage.settle()?;
    let page = stage.seen("page-play")?;
    let now = stage.now();
    assert!(stage.desk.escape(now));
    assert!(!stage.desk.menu_is_open());
    // The page under it stands still: it does not come in once more.
    stage.step();
    assert!(!page.is_empty() && page == stage.seen("page-play")?);

    stage.tap("player-lyrics")?;
    stage.settle()?;
    assert!(stage.desk.place_of("side-queue").is_none());
    assert!(stage.desk.place_of("side-body").is_some());
    assert!(stage.desk.place_of("side-about").is_none());
    // The column always stands; the second click brings the song back.
    stage.tap("player-lyrics")?;
    stage.settle()?;
    assert!(stage.desk.place_of("side-lyrics").is_none());
    assert!(stage.desk.place_of("side-about").is_some());
    Ok(())
}

/// The folded sidebar over the page and the slider over the loudspeaker: what stands in them is there for a screen reader.
fn a_narrow_window_is_read_out(stage: &mut Stage) -> Result<(), String> {
    let k = swiftly_music_desktop::desk::ui_scale(1.0);
    // The size it came with, the caption strip left out like in `Stage::open`.
    let strip = swiftly_desktop::window_strip::WindowStrip::height_px(1.0);
    let resize = |stage: &mut Stage, width: f32| {
        let size = swiftly_layout::Size {
            w: width / k,
            h: (800 - strip) as f32 / k,
        };
        stage.desk.resize(size, k);
        stage.settle()
    };
    resize(stage, 700.0)?;
    stage.point_at("player-mute")?;
    stage.settle()?;
    reads(&stage.desk, None, &["Lautstärke", "Ton aus"])?;
    stage.tap("sidebar-show")?;
    stage.settle()?;
    assert!(there(&stage.desk, "sidebar-over"));
    reads(&stage.desk, None, &["Start"])?;
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.settle()?;
    resize(stage, 1280.0)
}

/// The plus marks the song; its tick opens the playlists, whose first row takes the mark away again.
fn a_marked_song_leaves_through_its_playlists(stage: &mut Stage) -> Result<(), String> {
    let marked = |d: &swiftly_music_desktop::desk::Desk| {
        d.session().is_some_and(|s| s.player.now().favourite)
    };
    let before = marked(&stage.desk);
    for round in 0..2 {
        if !marked(&stage.desk) {
            stage.tap("player-heart")?;
            stage.until("the mark", marked)?;
        }
        stage.tap("player-heart")?;
        stage.until("the playlists", |d| there(d, "picker-new"))?;
        assert!(marked(&stage.desk), "the tick alone takes nothing away");
        if round == 0 {
            stage.tap("picker-marked")?;
            stage.until("no mark", |d| !marked(d))?;
        } else {
            let now = stage.now();
            assert!(stage.desk.escape(now));
            assert!(marked(&stage.desk));
        }
        stage.settle()?;
        assert!(stage.desk.place_of("picker-new").is_none());
    }
    assert!(before, "the song of this page is marked at the start");
    Ok(())
}

/// From the button of the album page to its tile in Geladen, and away.
fn an_album_is_loaded_and_goes_again(stage: &mut Stage) -> Result<(), String> {
    let tile = "tile:stored:album:al1";
    stage.tap("page-download")?;
    stage.until("the loaded album", |d| {
        d.wiring().core.downloads().collection("album:al1") == DownloadState::Loaded
    })?;
    stage.tap("shelf:downloaded")?;
    stage.settle()?;
    assert!(stage.desk.place_of(tile).is_some());

    // It asks before anything goes.
    stage.tap(tile)?;
    stage.settle()?;
    stage.tap("page-download")?;
    stage.settle()?;
    assert!(stage.desk.place_of("dialog-yes").is_some());
    stage.tap("dialog-yes")?;
    stage.until("the empty computer", |d| {
        d.wiring().core.downloads().used_bytes == 0
    })?;
    assert!(stage.desk.back());
    stage.settle()?;
    assert!(stage.desk.place_of(tile).is_none());
    stage.tap("place:Start")?;
    stage.settle()?;
    stage.desk.open(Route::Album("al1".to_owned()));
    stage.settle()
}

/// The library page with one kind of music.
fn library(stage: &mut Stage, kind: vm::LibraryCapsule) -> Result<(), String> {
    stage.tap("place:Start")?;
    stage.tap("sidebar-library")?;
    stage.settle()?;
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    let library = stage.desk.wiring().library(session);
    // A second click on the chosen one would show everything again.
    if library.view().selected != Some(kind) {
        stage.tap(&format!("list-filter:{kind:?}"))?;
        stage.settle()?;
    }
    Ok(())
}

/// The places of the sidebar, every kind of the library and the pages behind a tile.
fn every_page_opens(stage: &mut Stage) -> Result<(), String> {
    for (kind, sign) in [
        (vm::LibraryCapsule::Albums, "list-sort"),
        (vm::LibraryCapsule::Artists, "list-sort"),
        (vm::LibraryCapsule::Songs, "list-shuffle"),
        (vm::LibraryCapsule::Playlists, "list-new"),
    ] {
        library(stage, kind)?;
        assert!(stage.desk.place_of(sign).is_some(), "{kind:?}: {sign}");
    }
    // The first order is the Mac's.
    let session = stage.desk.session().ok_or("nobody is signed in")?;
    let sort = stage.desk.wiring().library(session).view().sort;
    assert_eq!(sort, swiftly_music::library_order::LibrarySort::Recent);
    for (route, sign) in [
        (Route::Favourites, "page-play"),
        (Route::Artist("ar1".to_owned()), "page-play"),
    ] {
        stage.desk.open(route.clone());
        stage.settle()?;
        assert!(stage.desk.place_of(sign).is_some(), "{route:?}: {sign}");
    }
    stage.tap("place:Start")?;
    stage.settle()
}

/// A right click on the node with `key`, then the row `row` of its menu by keyboard (the first is 1).
fn choose_from_menu(stage: &mut Stage, key: &str, row: usize) -> Result<(), String> {
    use swiftly_ui::{Dir, NavKey};
    stage.point_at(key)?;
    let now = stage.now();
    stage.desk.secondary(now);
    stage.step();
    if !stage.desk.menu_is_open() {
        return Err(format!("{key} has no menu"));
    }
    for _ in 0..row {
        let now = stage.now();
        stage.desk.nav_key(NavKey::Arrow(Dir::Down), true, now);
    }
    let now = stage.now();
    stage.desk.nav_key(NavKey::Enter, true, now);
    stage.desk.nav_key(NavKey::Enter, false, now);
    stage.step();
    if stage.desk.menu_is_open() {
        return Err(format!("the menu of {key} stays"));
    }
    Ok(())
}

/// Albums, playlists and artists play, open and change from the right click on their tile.
fn a_tile_has_a_menu(stage: &mut Stage) -> Result<(), String> {
    use swiftly_music::model::CollectionKind;
    let plays = |kind: CollectionKind, id: String| {
        move |d: &swiftly_music_desktop::desk::Desk| {
            d.session().is_some_and(|s| {
                let now = s.player.now();
                let from = now.context.as_ref().and_then(|c| c.reference.as_ref());
                now.playing && from.is_some_and(|r| r.kind == kind && r.id == id)
            })
        }
    };
    library(stage, vm::LibraryCapsule::Albums)?;
    // Whichever stands first in the order of the list.
    let id = (1..=16)
        .map(|i| format!("al{i}"))
        .filter_map(|id| {
            let (x, y) = stage.desk.place_of(&format!("tile:list:album:{id}"))?;
            Some((y, x, id))
        })
        .min_by(|a, b| {
            (a.0, a.1)
                .partial_cmp(&(b.0, b.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(.., id)| id)
        .ok_or("no album stands")?;
    let tile = format!("tile:list:album:{id}");
    choose_from_menu(stage, &tile, 1)?;
    stage.until("the album", plays(CollectionKind::Album, id))?;
    // "Album öffnen" is the last of eight.
    choose_from_menu(stage, &tile, 8)?;
    stage.settle()?;
    assert!(stage.desk.place_of("page-play").is_some());

    library(stage, vm::LibraryCapsule::Artists)?;
    choose_from_menu(stage, "tile:list:artist:ar2", 1)?;
    let artist = plays(CollectionKind::Artist, "ar2".to_owned());
    stage.until("the artist", artist)?;
    stage.desk.player(vm::PlayerIntent::Pause);

    // The sidebar's row has a menu too; its seventh row is "Umbenennen". The sidebar mixes everything: its filter brings the
    // playlists up.
    stage.tap("sidebar-filter:Playlists")?;
    stage.settle()?;
    choose_from_menu(stage, "shelf:Playlist:pl1", 7)?;
    stage.settle()?;
    assert!(stage.desk.place_of("field-question").is_some());
    let now = stage.now();
    let word = swiftly_text::TextInputEvent::Text(" 2".to_owned());
    assert!(stage.desk.text(&word, now));
    stage.desk.submit(now);
    stage.until("the new name", |d| {
        d.session().is_some_and(|s| match &s.shelf.view().screen {
            vm::LibraryScreen::Loaded { rows, .. } => {
                rows.iter().any(|r| r.id == "pl1" && r.title.contains('2'))
            }
            _ => false,
        })
    })?;
    // Before a playlist goes it asks.
    stage.tap("sidebar-filter:Playlists")?;
    library(stage, vm::LibraryCapsule::Playlists)?;
    choose_from_menu(stage, "tile:list:playlist:pl1", 8)?;
    stage.settle()?;
    assert!(stage.desk.place_of("dialog-yes").is_some());
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.tap("place:Start")?;
    stage.settle()
}

/// Two songs leave a playlist, another page is opened, and the note's one button still brings both back to their places.
fn removed_songs_come_back_from_another_page(stage: &mut Stage) -> Result<(), String> {
    let target = || vm::TrackListTarget::Playlist {
        id: "pl2".to_owned(),
    };
    let read = |stage: &mut Stage| -> Result<Vec<String>, String> {
        let session = stage.desk.session().ok_or("nobody is signed in")?;
        let page = stage.desk.wiring().tracks(session, target());
        let songs = || match &page.vm.view().screen {
            vm::TrackListScreen::Loaded { rows, .. } => {
                Some(rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>())
            }
            _ => None,
        };
        stage.until("the playlist", |_| songs().is_some())?;
        Ok(songs().unwrap_or_default())
    };
    let before = read(stage)?;
    assert!(before.len() > 3);
    stage.desk.open(Route::Playlist("pl2".to_owned()));
    stage.settle()?;
    for _ in 0..2 {
        // "Aus Playlist entfernen" is the last of eight: the heart is no entry, it is the plus of the row.
        choose_from_menu(stage, "song:0", 8)?;
    }
    library(stage, vm::LibraryCapsule::Artists)?;
    // The server hears of each change a moment later.
    let becomes = |stage: &mut Stage, wanted: &[String]| -> Result<(), String> {
        for _ in 0..100 {
            if read(stage)? == wanted {
                return Ok(());
            }
        }
        assert_eq!(read(stage)?, wanted);
        Ok(())
    };
    becomes(stage, &before[2..])?;
    stage.tap("note-action")?;
    becomes(stage, &before)?;
    stage.tap("place:Start")?;
    stage.settle()
}

fn the_search_finds_and_goes_back(stage: &mut Stage) -> Result<(), String> {
    library(stage, vm::LibraryCapsule::Albums)?;
    let now = stage.now();
    stage.desk.focus_search(now);
    stage.settle()?;
    assert!(stage.desk.place_of("list-sort").is_none());
    a_field_answers_clicks(stage, "field-search")?;
    let now = stage.now();
    let word = swiftly_text::TextInputEvent::Text("a".to_owned());
    assert!(stage.desk.text(&word, now));
    stage.until("the hits", |d| d.place_of("search-chip:0").is_some())?;
    stage.settle()?;
    // Escape takes the word, then leads back to where the search was opened.
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.settle()?;
    assert!(stage.desk.place_of("search-chip:0").is_none());
    assert!(stage.desk.escape(now));
    stage.settle()?;
    assert!(stage.desk.place_of("list-sort").is_some());
    Ok(())
}

/// The test server takes no requests, so nothing of them shows; with invented ones the pages stand.
fn what_is_missing_is_asked_for(stage: &mut Stage) -> Result<(), String> {
    use swiftly_music_desktop::proof_asks::{ARTIST, FREE, WAITS};
    let there = |stage: &Stage, key: &str| stage.desk.place_of(key).is_some();
    assert!(!stage.desk.session().is_some_and(|s| s.asking().is_on()));
    stage.script_requests(true)?;
    stage.until("the card", |d| d.place_of("arrival-act").is_some())?;
    for key in [FREE, WAITS, ARTIST] {
        stage.desk.open(Route::Outside(key.to_owned()));
        stage.settle()?;
        assert!(there(stage, "request"), "{key}");
        assert!(!there(stage, "page-play"), "{key}");
    }
    // Something nobody asked for has a plus of its own, something that waits has only its word.
    let rail = "tile:outside-Alben";
    assert!(there(stage, &format!("{rail}:{FREE}:ask")));
    assert!(!there(stage, &format!("{rail}:{WAITS}:ask")));

    stage.desk.open(Route::Requests);
    stage.settle()?;
    assert!(there(stage, "request-again:r0"));
    assert!(there(stage, "request-again:r3"));
    assert!(!there(stage, "request-again:r1"));
    stage.tap("requests-waiting")?;
    stage.settle()?;
    assert!(!there(stage, "request-again:r0"));
    stage.tap("request-no:r4")?;
    stage.settle()?;
    // The reason may stay empty.
    assert!(there(stage, "dialog-yes"));
    let now = stage.now();
    assert!(stage.desk.escape(now));
    stage.settle()?;
    assert!(!there(stage, "dialog-yes"));
    // Back to the page that was in front before.
    stage.tap("sidebar-library")?;
    stage.settle()
}

fn a_new_playlist_is_asked_for(stage: &mut Stage) -> Result<(), String> {
    // The albums, which the search was opened from, have no such button.
    library(stage, vm::LibraryCapsule::Playlists)?;
    stage.tap("list-new")?;
    stage.settle()?;
    assert!(stage.desk.place_of("field-question").is_some());
    // Without a name nothing happens.
    let now = stage.now();
    stage.desk.submit(now);
    stage.step();
    assert!(stage.desk.place_of("field-question").is_some());
    // The search field stands behind the window: the clicks belong to the name.
    a_field_answers_clicks(stage, "field-question")?;
    let now = stage.now();
    let word = swiftly_text::TextInputEvent::Text("Morning".to_owned());
    assert!(stage.desk.text(&word, now));
    stage.desk.submit(now);
    stage.settle()?;
    assert!(stage.desk.place_of("field-question").is_none());
    let made = |d: &swiftly_music_desktop::desk::Desk| {
        d.session().is_some_and(|s| match &s.shelf.view().screen {
            vm::LibraryScreen::Loaded { rows, .. } => rows.iter().any(|r| r.title == "Morning"),
            _ => false,
        })
    };
    stage.until("the new playlist", made)
}
