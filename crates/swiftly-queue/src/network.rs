//! Which line the device is on, and when a change counts. Port of `Netzregeln.swift`
//! (`Verbindung`, `Ladeerlaubnis`, `Netzentprellung`).

/// Over which line the device is online right now. `Cellular` means a line the system treats
/// as expensive: mobile data or a personal hotspot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Connection {
    Wifi,
    Cellular,
    None,
}

/// Whether downloading is allowed. With "only over Wi-Fi" it waits on mobile data, without
/// network never (Finamp's `requireWifiForDownloads`).
pub fn may_download(connection: Connection, wifi_only: bool) -> bool {
    match connection {
        Connection::Wifi => true,
        Connection::Cellular => !wifi_only,
        Connection::None => false,
    }
}

/// A network change counts only when it holds.
///
/// At the edge of the Wi-Fi the phone reports `wifi -> cellular -> wifi` every second or so
/// (log of 15.10.: changes after 2.5 s, 5 s, 10 s). The top bit rate when streaming, the loading
/// of the exact copy ([`crate::exact_copy::may_load`]) and offline mode hang on the connection;
/// every flutter cancelled the download and started it again.
///
/// So a new connection counts only when it stood for [`QUIET_TIME`] without a contrary report;
/// until then the old one holds. Only the first report after the start counts at once: before
/// that the app knows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NetDebounce {
    holds: Option<Connection>,
    candidate: Option<Connection>,
    since: f64,
}

/// Seconds a new connection has to stand.
pub const QUIET_TIME: f64 = 5.0;

impl NetDebounce {
    pub fn new() -> Self {
        Self::default()
    }

    /// What holds; `None` before the first report.
    pub fn holds(&self) -> Option<Connection> {
        self.holds
    }

    /// What the system reported differently last, as long as it does not hold.
    pub fn candidate(&self) -> Option<Connection> {
        self.candidate
    }

    /// This connection holds from now on, without waiting: music stands still for it.
    pub fn settle(&mut self, new: Connection) {
        self.holds = Some(new);
        self.candidate = None;
    }

    /// A report of the system, `now` on a steady clock. Returns the connection when it counts
    /// at once (the first report), else `None`: then [`NetDebounce::check`] decides at the
    /// [`NetDebounce::due`] time.
    pub fn report(&mut self, new: Connection, now: f64) -> Option<Connection> {
        let Some(old) = self.holds else {
            self.holds = Some(new);
            self.candidate = None;
            return Some(new);
        };
        if new == old {
            // Back before the change counted: it stays as it was.
            self.candidate = None;
            return None;
        }
        // The same report once more does not stop the clock; another one (`cellular`, then
        // `none`) starts over.
        if Some(new) != self.candidate {
            self.candidate = Some(new);
            self.since = now;
        }
        None
    }

    /// When [`NetDebounce::check`] is due; `None` when nothing is pending.
    pub fn due(&self) -> Option<f64> {
        self.candidate.map(|_| self.since + QUIET_TIME)
    }

    /// If the candidate held long enough, it counts from now on and is returned. Else `None`.
    pub fn check(&mut self, now: f64) -> Option<Connection> {
        let new = self.candidate?;
        if now < self.since + QUIET_TIME {
            return None;
        }
        self.holds = Some(new);
        self.candidate = None;
        Some(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Connection::{Cellular, None as NoNet, Wifi};

    #[test]
    fn the_first_report_counts_at_once() {
        let mut e = NetDebounce::new();
        assert_eq!(e.report(Cellular, 100.0), Some(Cellular));
        assert_eq!(e.holds(), Some(Cellular));
        assert_eq!(e.due(), None);
    }

    #[test]
    fn a_stable_change_counts_after_5_seconds_not_before() {
        let mut e = NetDebounce::new();
        e.report(Wifi, 0.0);
        assert_eq!(e.report(Cellular, 10.0), None);
        assert_eq!(e.holds(), Some(Wifi));
        assert_eq!(e.due(), Some(10.0 + QUIET_TIME));
        assert_eq!(e.check(14.9), None);
        assert_eq!(e.holds(), Some(Wifi));
        assert_eq!(e.check(15.0), Some(Cellular));
        assert_eq!(e.holds(), Some(Cellular));
        assert_eq!(e.due(), None);
        assert_eq!(e.check(30.0), None);
    }

    #[test]
    fn fluttering_under_5_seconds_changes_nothing() {
        let mut e = NetDebounce::new();
        e.report(Wifi, 0.0);
        assert_eq!(e.report(Cellular, 10.0), None);
        assert_eq!(e.report(Wifi, 12.5), None);
        assert_eq!(e.due(), None);
        assert_eq!(e.check(20.0), None);
        assert_eq!(e.holds(), Some(Wifi));
    }

    #[test]
    fn the_sequence_from_the_phone_log_only_what_holds_5_seconds() {
        // 17.10., [Netz] lines from 1790469532.426, relative: eight changes.
        let sequence = [
            (0.0, Cellular),
            (11.933, Wifi),
            (16.925, Cellular),
            (20.510, Wifi),
            (30.374, Cellular),
            (37.075, Wifi),
            (37.470, Cellular),
            (55.612, Wifi),
        ];
        let mut e = NetDebounce::new();
        e.report(Wifi, -60.0);
        let mut held = Vec::new();
        for (time, new) in sequence {
            if let Some(due) = e.due()
                && due <= time
                && let Some(v) = e.check(due)
            {
                held.push(v);
            }
            e.report(new, time);
        }
        if let Some(due) = e.due()
            && let Some(v) = e.check(due)
        {
            held.push(v);
        }
        // The short ones (4.99 s Wi-Fi, 0.4 s Wi-Fi) drop out, the long ones stay.
        assert_eq!(held, [Cellular, Wifi, Cellular, Wifi]);
        assert_eq!(e.holds(), Some(Wifi));
    }

    #[test]
    fn the_same_report_again_does_not_stop_the_clock() {
        let mut e = NetDebounce::new();
        e.report(Wifi, 0.0);
        e.report(Cellular, 10.0);
        e.report(Cellular, 13.0);
        assert_eq!(e.check(15.0), Some(Cellular));
    }

    #[test]
    fn another_candidate_starts_over() {
        let mut e = NetDebounce::new();
        e.report(Wifi, 0.0);
        e.report(Cellular, 10.0);
        e.report(NoNet, 13.0);
        assert_eq!(e.check(15.0), None);
        assert_eq!(e.holds(), Some(Wifi));
        assert_eq!(e.check(18.0), Some(NoNet));
    }

    #[test]
    fn download_permission_per_connection() {
        assert!(may_download(Wifi, true));
        assert!(may_download(Cellular, false));
        assert!(!may_download(Cellular, true));
        assert!(!may_download(NoNet, false));
    }
}
