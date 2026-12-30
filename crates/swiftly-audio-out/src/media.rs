//! Media keys, headset buttons and the system's player card: SMTC on Windows, MPRIS on Linux, through
//! the same `souvlaki` the video player uses, but registered under the music app's own name.

use std::ffi::c_void;
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

/// What the person asked for outside the window; each one is a `PlayerIntent`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    /// Seconds into the song.
    SeekTo(f64),
    /// Seconds forward (negative: back).
    SeekBy(f64),
}

/// The name of the player on the session bus, after `org.mpris.MediaPlayer2.`.
const BUS_NAME: &str = "de.swiftly.music";

/// souvlaki registers on a thread of its own and says nothing when that fails, so it is asked before.
#[cfg(target_os = "linux")]
fn name_is_free() -> bool {
    let name = format!("org.mpris.MediaPlayer2.{BUS_NAME}");
    zbus::blocking::Connection::session()
        .and_then(|bus| {
            bus.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &name,
            )
        })
        .is_ok_and(|reply| reply.body().deserialize::<bool>().is_ok_and(|taken| !taken))
}

/// The distance of a skip button that names none.
const SKIP_SECONDS: f64 = 10.0;

/// The command of a system event; `None` for what the player has no use for.
fn command_of(event: &MediaControlEvent) -> Option<MediaCommand> {
    let signed = |direction: SeekDirection, by: f64| {
        MediaCommand::SeekBy(if direction == SeekDirection::Forward {
            by
        } else {
            -by
        })
    };
    Some(match event {
        MediaControlEvent::Play => MediaCommand::Play,
        MediaControlEvent::Pause => MediaCommand::Pause,
        MediaControlEvent::Toggle => MediaCommand::Toggle,
        MediaControlEvent::Next => MediaCommand::Next,
        MediaControlEvent::Previous => MediaCommand::Previous,
        MediaControlEvent::Stop => MediaCommand::Stop,
        MediaControlEvent::Seek(direction) => signed(*direction, SKIP_SECONDS),
        MediaControlEvent::SeekBy(direction, by) => signed(*direction, by.as_secs_f64()),
        MediaControlEvent::SetPosition(MediaPosition(at)) => MediaCommand::SeekTo(at.as_secs_f64()),
        _ => return None,
    })
}

/// What the card shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Card<'a> {
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    /// A `file://` address of the cached cover. Never the server's address: other programs read this,
    /// and it can hold a token.
    pub cover: Option<&'a str>,
    pub seconds: Option<f64>,
}

/// The registration with the system; dropping it takes the card away.
pub struct MediaKeys {
    controls: MediaControls,
}

impl MediaKeys {
    /// `window` is the HWND of the app's window (Windows only; its message loop must run on this
    /// thread). `on_command` is called from a thread of the system. `None` when the system has no
    /// place for it: Windows without a window, Linux without a session bus or with this name taken by
    /// another running copy.
    pub fn open(
        window: Option<*mut c_void>,
        on_command: impl Fn(MediaCommand) + Send + 'static,
    ) -> Option<Self> {
        if cfg!(windows) && window.is_none_or(<*mut c_void>::is_null) {
            return None;
        }
        #[cfg(target_os = "linux")]
        if !name_is_free() {
            return None;
        }
        let mut controls = MediaControls::new(PlatformConfig {
            dbus_name: BUS_NAME,
            display_name: "Swiftly Music",
            hwnd: window,
        })
        .ok()?;
        controls
            .attach(move |event| {
                if let Some(command) = command_of(&event) {
                    on_command(command);
                }
            })
            .ok()?;
        Some(Self { controls })
    }

    /// A new song.
    pub fn show(&mut self, card: &Card<'_>) {
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(card.title),
            artist: card.artist,
            album: card.album,
            cover_url: card.cover.filter(|c| c.starts_with("file://")),
            duration: card
                .seconds
                .and_then(|s| Duration::try_from_secs_f64(s).ok()),
            track_id: None,
        });
    }

    /// Call it on play, pause and seek; on Linux also every few seconds, where the card does not run
    /// its own clock.
    pub fn playback(&mut self, playing: bool, position: f64) {
        let progress = Duration::try_from_secs_f64(position.max(0.0))
            .ok()
            .map(MediaPosition);
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        });
    }

    /// Which of the two buttons do something.
    pub fn buttons(&mut self, next: bool, previous: bool) {
        let _ = self.controls.set_navigation(next, previous);
    }

    /// The queue is empty.
    pub fn clear(&mut self) {
        let _ = self.controls.set_playback(MediaPlayback::Stopped);
        let _ = self.controls.set_metadata(MediaMetadata::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_events_become_commands() {
        assert_eq!(
            command_of(&MediaControlEvent::Toggle),
            Some(MediaCommand::Toggle)
        );
        assert_eq!(
            command_of(&MediaControlEvent::Seek(SeekDirection::Backward)),
            Some(MediaCommand::SeekBy(-SKIP_SECONDS))
        );
        assert_eq!(
            command_of(&MediaControlEvent::SetPosition(MediaPosition(
                Duration::from_secs(90)
            ))),
            Some(MediaCommand::SeekTo(90.0))
        );
        assert_eq!(command_of(&MediaControlEvent::SetVolume(0.5)), None);
    }

    #[cfg(windows)]
    #[test]
    fn without_a_window_there_is_no_card() {
        assert!(MediaKeys::open(None, |_| {}).is_none());
        assert!(MediaKeys::open(Some(std::ptr::null_mut()), |_| {}).is_none());
    }
}
