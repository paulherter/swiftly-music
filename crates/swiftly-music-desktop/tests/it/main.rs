//! The crate's integration tests as one test binary: every file in this folder is a module below
//! (`Werkzeuge/check-test-mods.py` fails on a file that is not listed here).

// Every test gets a folder of its own before the first one runs; none reaches the profile of the person at this computer.
swiftly_test_support::own_test_profile!(swiftly_desktop::store::set_config_dir_override);

mod asking;
mod bar;
mod connect;
mod cover_ground;
mod downloads;
mod home;
mod licences;
mod live;
mod looks;
mod nav;
mod packages;
mod player_support;
mod proof;
mod settings;
mod shapes;
mod sign_in_way;
mod speakers;
mod stored_covers;
mod wake_plan;
mod who;
