//! `swiftly-music`: Swiftly Music for Windows and Linux.

// A release exe on Windows is a GUI program: no console window next to the app. Debug builds keep the console.
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    swiftly_music_desktop::start()
}
