//! The licence list names every library of others that Music is built from.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a manifest names under `[dependencies]`, for every system: the libraries of others that are always built in, and
/// the folders of our own crates.
fn dependencies(manifest: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut others, mut own, mut inside) = (Vec::new(), Vec::new(), false);
    for line in manifest.lines() {
        if line.starts_with('[') {
            // `loom` only stands in for the standard library in one kind of test.
            let target = line.starts_with("[target.") && !line.contains("swiftly_loom");
            inside = line == "[dependencies]" || target && line.ends_with(".dependencies]");
            continue;
        }
        let Some((name, what)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let name = name.trim();
        if name.starts_with('#') || name.contains(' ') {
            continue;
        }
        if let Some((_, path)) = what.split_once("path = \"") {
            own.extend(path.split('"').next());
        } else if !what.contains("optional = true") {
            others.push(name);
        }
    }
    (others, own)
}

/// "name version" of every entry of `LICENSES/rust-crates.txt`.
fn listed(list: &str) -> BTreeSet<&str> {
    list.lines()
        .filter_map(|l| l.strip_prefix("  - "))
        .map(|l| l.split_once(" (").map_or(l, |(entry, _)| entry))
        .collect()
}

/// The libraries that have no entry in the version `Cargo.lock` holds.
fn unlisted<'a>(names: &[&'a str], lock: &str, list: &BTreeSet<&str>) -> Vec<&'a str> {
    let known = |name: &str| {
        let head = format!("name = \"{name}\"\nversion = \"");
        lock.split(head.as_str())
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .any(|version| list.contains(format!("{name} {version}").as_str()))
    };
    names.iter().filter(|n| !known(n)).copied().collect()
}

/// Red after a new or raised library: run `cargo about` as `about.toml` says.
#[test]
fn every_library_music_names_is_in_the_licence_list() -> Result<(), String> {
    let root = Path::new(ROOT);
    let lock = read(&root.join("Cargo.lock"))?.replace("\r\n", "\n");
    let list = read(&root.join("LICENSES/rust-crates.txt"))?;
    let list = listed(&list);
    let mut seen = BTreeSet::new();
    let mut open = VecDeque::from([PathBuf::from(env!("CARGO_MANIFEST_DIR"))]);
    while let Some(folder) = open.pop_front() {
        let folder = folder
            .canonicalize()
            .map_err(|e| format!("{}: {e}", folder.display()))?;
        if !seen.insert(folder.clone()) {
            continue;
        }
        let manifest = read(&folder.join("Cargo.toml"))?;
        let (others, own) = dependencies(&manifest);
        let missing = unlisted(&others, &lock, &list);
        assert!(missing.is_empty(), "{}: {missing:?}", folder.display());
        // `workspace-hack` only repeats what the others bring along, under names of its own.
        let own = own.iter().filter(|path| !path.ends_with("workspace-hack"));
        open.extend(own.map(|path| folder.join(path)));
    }
    assert!(seen.len() > 20, "only {} crates were read", seen.len());
    Ok(())
}

#[test]
fn a_library_without_an_entry_is_reported() {
    let manifest = "[package]\nname = \"x\"\n\n[dependencies]\n# A comment = here.\nheard = \"1\"\n\
                    raised = { version = \"2\" }\nnever = { version = \"3\", optional = true }\n\
                    ours = { path = \"../ours\" }\n\n[target.'cfg(windows)'.dependencies]\nnew = \"1\"\n\n\
                    [dev-dependencies]\ntests = \"1\"\n";
    let lock = "name = \"heard\"\nversion = \"1.0.0\"\n\nname = \"raised\"\nversion = \"2.1.0\"\n\n\
                name = \"new\"\nversion = \"1.0.0\"\n";
    let list = listed("Used by:\n  - heard 1.0.0 (https://example.org)\n  - raised 2.0.0\n");
    let (others, own) = dependencies(manifest);
    assert_eq!(others, ["heard", "raised", "new"]);
    assert_eq!(own, ["../ours"]);
    assert_eq!(unlisted(&others, lock, &list), ["raised", "new"]);
}
