//! Keeps the computer from falling asleep while music plays; the screen may go dark.
//!
//! Windows does this by itself for every running audio stream. Linux desktops suspend after a while
//! without input whatever plays, so the desktop portal is asked not to
//! (`org.freedesktop.portal.Inhibit`, flag 4). The request ends with `update(false)` or the process.

/// Follows playback.
pub struct KeepAwake {
    #[cfg(target_os = "linux")]
    reason: String,
    #[cfg(target_os = "linux")]
    worker: Option<std::sync::mpsc::Sender<bool>>,
}

impl KeepAwake {
    /// `reason` is what the desktop may show as the cause, in the language of the app; empty: none.
    pub fn new(reason: String) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = reason;
        Self {
            #[cfg(target_os = "linux")]
            reason,
            #[cfg(target_os = "linux")]
            worker: None,
        }
    }

    /// Call it when `playing` changes. Does not wait for the session bus.
    pub fn update(&mut self, playing: bool) {
        #[cfg(target_os = "linux")]
        {
            let worker = self
                .worker
                .get_or_insert_with(|| linux::spawn(self.reason.clone()));
            let _ = worker.send(playing);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = playing;
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::sync::mpsc::{Sender, channel};

    use zbus::blocking::Connection;
    use zbus::zvariant::{OwnedObjectPath, Value};

    /// The session must not suspend.
    const SUSPEND: u32 = 4;

    pub(super) fn spawn(reason: String) -> Sender<bool> {
        let (tx, rx) = channel::<bool>();
        let _ = std::thread::Builder::new()
            .name("music-awake".into())
            .spawn(move || {
                // Without a session bus there is nobody to ask.
                let Ok(bus) = Connection::session() else {
                    return;
                };
                let mut held: Option<OwnedObjectPath> = None;
                for playing in rx {
                    if playing && held.is_none() {
                        held = acquire(&bus, &reason);
                    } else if !playing && let Some(request) = held.take() {
                        release(&bus, &request);
                    }
                }
                if let Some(request) = held.take() {
                    release(&bus, &request);
                }
            });
        tx
    }

    fn acquire(bus: &Connection, reason: &str) -> Option<OwnedObjectPath> {
        let mut options: HashMap<&str, Value<'_>> = HashMap::new();
        if !reason.is_empty() {
            options.insert("reason", Value::from(reason));
        }
        bus.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", SUSPEND, options),
        )
        .ok()?
        .body()
        .deserialize::<OwnedObjectPath>()
        .ok()
    }

    fn release(bus: &Connection, request: &OwnedObjectPath) {
        let _ = bus.call_method(
            Some("org.freedesktop.portal.Desktop"),
            request.as_str(),
            Some("org.freedesktop.portal.Request"),
            "Close",
            &(),
        );
    }
}
