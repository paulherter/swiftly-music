//! Build number and Windows resource of Swiftly Music.
//!
//! * The build number is the one the Apple apps ship (`CURRENT_PROJECT_VERSION` in `project-music.yml`), read here once.
//!   `SWIFTLY_MUSIC_BUILD_NUMBER` in the environment wins (the packaging script sets it); a source tree without the file
//!   and without the variable has no build number. The version row (`SWIFTLY_MUSIC_VERSION_ROW`) is one literal in the
//!   binary, so the packaging script finds it there.
//! * Windows target (native or cross-compiled): embeds the program icon and the version details ("Swiftly Music") into
//!   the exe. The decision uses the target, not the build host.
#![allow(clippy::unwrap_used)] // a build script: failing to embed the icon must stop the build

const RC: &str = "swiftly-music.rc";
const ICO: &str = "swiftly-music.ico";

fn is_number(v: &str) -> bool {
    !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())
}

/// The first `CURRENT_PROJECT_VERSION:` of `project-music.yml`, digits only.
fn build_from_project() -> Option<String> {
    let text = std::fs::read_to_string("../../project-music.yml").ok()?;
    text.lines()
        .find_map(|l| l.trim().strip_prefix("CURRENT_PROJECT_VERSION:"))
        .map(|v| v.trim().trim_matches('"').to_owned())
        .filter(|v| is_number(v))
}

fn main() {
    println!("cargo:rerun-if-changed=assets/{RC}");
    println!("cargo:rerun-if-changed=assets/{ICO}");
    println!("cargo:rerun-if-changed=../../project-music.yml");
    println!("cargo:rerun-if-env-changed=SWIFTLY_MUSIC_BUILD_NUMBER");
    let build = std::env::var("SWIFTLY_MUSIC_BUILD_NUMBER")
        .ok()
        .filter(|v| is_number(v))
        .or_else(build_from_project);
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let row = match &build {
        Some(b) => format!("Swiftly Music {version} ({b})"),
        None => format!("Swiftly Music {version}"),
    };
    println!("cargo:rustc-env=SWIFTLY_MUSIC_VERSION_ROW={row}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let build = build.unwrap_or_else(|| "0".to_owned());
        let text = format!("{version}.{build}");
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let rc = std::fs::read_to_string(format!("assets/{RC}"))
            .unwrap()
            .replace("@VER_NUMBERS@", &text.replace('.', ","))
            .replace("@VER_TEXT@", &format!("\"{text}\""));
        std::fs::write(out.join(RC), rc).unwrap();
        std::fs::copy(format!("assets/{ICO}"), out.join(ICO)).unwrap();
        embed_resource::compile(out.join(RC), embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
