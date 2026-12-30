//! Swiftly Music for Windows and Linux: one Rust app for both.
//!
//! The pages, the player and the queue are the view models of `swiftly-music-vm`; this crate is their host. [`wire`]
//! brings the network, the stores and the sound output, [`desk`] turns view models into the drawn window and input back
//! into intents, [`window`] is the winit loop around it and [`proof`] the same desk without a window.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod asking;
pub mod connect;
pub mod cover_ground;
pub mod desk;
pub mod downloads;
mod gpu;
mod grounds;
pub mod home;
pub mod licences;
pub mod links;
pub mod looks;
mod menus;
pub mod metric;
pub mod nav;
pub mod net;
mod pages;
pub mod player_support;
pub mod proof;
#[doc(hidden)]
pub mod proof_asks;
pub mod sign_in_way;
pub mod speakers;
pub mod steps;
pub mod stored_covers;
mod tints;
mod view;
pub mod wake_plan;
pub mod window;
pub mod wire;
pub mod words;

use std::process::ExitCode;

/// The id the shell finds the desktop file and its icon by (Wayland `app_id`, X11 `WM_CLASS`).
pub const APP_ID: &str = "de.paulherter.swiftly.music";
/// The product's name in the window title and the taskbar.
pub const PRODUCT_NAME: &str = "Swiftly Music";
/// The version of the app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// "Swiftly Music 1.0.0 (4)": name, version and build number (`build.rs`; the packaging script looks for it in the binary).
pub const VERSION_ROW: &str = env!("SWIFTLY_MUSIC_VERSION_ROW");

/// The whole program: reads the arguments, then opens the window or draws a proof picture.
pub fn start() -> ExitCode {
    swiftly_desktop::win_shell::attach_parent_console();
    let wish = proof::Wish::from_env();
    if wish.is_some() {
        swiftly_desktop::own_dir::require();
    }
    // While there is only this thread.
    swiftly_desktop::local_address::keep_from_the_proxy();
    home::choose();
    swiftly_desktop::crash::install();
    swiftly_desktop::device_language::start_in_device_language();
    let done = match wish {
        Some(Ok(wish)) => proof::run(&wish),
        Some(Err(e)) => Err(e),
        None => window::run(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("swiftly-music: {e}");
            swiftly_desktop::crash::note_error("start", &e);
            ExitCode::FAILURE
        }
    }
}
