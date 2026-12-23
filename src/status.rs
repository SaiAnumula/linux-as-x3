//! Text and decisions shared by the window and the tray, kept free of GTK.

use std::collections::BTreeMap;

use crate::device::Link;
use crate::protocol::{REPORT_DPI, REPORT_POLLING, REPORT_POWER};

/// Over the receiver the mouse reports battery every few seconds while awake;
/// this long without a word means it is asleep or switched off.
pub const AWAKE_TIMEOUT_SECS: u64 = 30;

pub fn age(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86_400),
    }
}

pub fn battery_line(percent: Option<u8>, at: Option<u64>, now: u64) -> String {
    match (percent, at) {
        (Some(p), Some(t)) => format!("{p}% · {}", age(now.saturating_sub(t))),
        (Some(p), None) => format!("{p}%"),
        (None, _) => "Unknown".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Absent,
    Asleep,
    Awake,
}

pub fn presence(link: Option<Link>, awake: bool) -> Presence {
    match (link, awake) {
        (None, _) => Presence::Absent,
        (Some(Link::Cable), _) | (Some(Link::Receiver), true) => Presence::Awake,
        (Some(Link::Receiver), false) => Presence::Asleep,
    }
}

pub fn summary(link: Option<Link>, awake: bool, percent: Option<u8>) -> String {
    let detail = match (presence(link, awake), link, percent) {
        (Presence::Absent, ..) => "not connected".into(),
        (Presence::Asleep, ..) => "asleep".into(),
        (Presence::Awake, Some(Link::Cable), _) => "on cable".into(),
        (Presence::Awake, _, Some(p)) => format!("{p}%"),
        (Presence::Awake, _, None) => "connected".into(),
    };
    format!("X3 · {detail}")
}

/// Status line under the window title. Over the receiver, an unanswered write
/// asks for a nudge, which wakes the mouse, and then rest, because its answers
/// arrive garbled while it moves. This stays until every queued write settles
/// or the link changes.
pub fn subtitle(note: Option<&str>, link: Option<Link>, waiting: bool, has_pending: bool) -> &str {
    if waiting && link == Some(Link::Receiver) && has_pending {
        return "To apply, nudge the mouse, then let go";
    }
    match (note, link) {
        (Some(note), _) => note,
        (None, None) => "Not connected",
        (None, Some(_)) => "Connected",
    }
}

pub fn is_low(percent: Option<u8>, threshold: u8) -> bool {
    percent.is_some_and(|p| p < threshold)
}

/// Fires once each time the battery drops below the threshold.
#[derive(Debug, Default)]
pub struct LowBatteryAlert {
    fired: bool,
}

impl LowBatteryAlert {
    /// `fired`: this drop was already announced before the app restarted.
    pub fn new(fired: bool) -> Self {
        Self { fired }
    }

    pub fn fired(&self) -> bool {
        self.fired
    }

    pub fn should_notify(&mut self, percent: u8, threshold: u8, enabled: bool) -> bool {
        if percent >= threshold {
            self.fired = false;
            return false;
        }
        let notify = enabled && !self.fired;
        self.fired = true;
        notify
    }
}

/// A problem that stays on screen until it is resolved or dismissed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    /// The mouse refused a write. `restored`: the window went back to the
    /// values it last accepted; otherwise those are unknown and the refused
    /// values stay.
    Rejected {
        report: u8,
        status: u8,
        restored: bool,
    },
    /// The device thread exited, so nothing reaches the mouse any more.
    Stopped,
}

impl Alert {
    pub fn title(&self) -> String {
        match self {
            Self::Rejected { report, .. } => {
                let what = match *report {
                    REPORT_DPI => "DPI and sensor settings",
                    REPORT_POWER => "Power settings",
                    REPORT_POLLING => "Polling rate",
                    _ => "Settings",
                };
                format!("{what} rejected")
            }
            Self::Stopped => "Device connection stopped".into(),
        }
    }

    pub fn body(&self) -> &'static str {
        match self {
            Self::Rejected { restored: true, .. } => "Restored the values the mouse last accepted.",
            Self::Rejected {
                restored: false, ..
            } => {
                "The values the mouse last accepted are unknown, so yours are kept. Adjust them and try again."
            }
            Self::Stopped => "Changes can't reach the mouse. Restart the app.",
        }
    }

    /// Technical detail for bug reports.
    pub fn detail(&self) -> String {
        match self {
            Self::Rejected { report, status, .. } => {
                format!("Report 0x{report:02x} · status {status}")
            }
            Self::Stopped => "The x3-device thread exited".into(),
        }
    }

    pub fn dismissible(&self) -> bool {
        matches!(self, Self::Rejected { .. })
    }
}

/// Active problems shown above the column, newest rejection first, with a
/// stopped device thread outranking everything else.
#[derive(Debug, Default)]
pub struct Alerts {
    stopped: bool,
    rejections: BTreeMap<u8, (u64, Alert)>,
    next_order: u64,
}

impl Alerts {
    pub fn current(&self) -> Option<Alert> {
        if self.stopped {
            return Some(Alert::Stopped);
        }
        self.rejections
            .values()
            .max_by_key(|(order, _)| *order)
            .map(|(_, alert)| *alert)
    }

    pub fn reject(&mut self, report: u8, status: u8, restored: bool) {
        self.next_order += 1;
        let alert = Alert::Rejected {
            report,
            status,
            restored,
        };
        self.rejections.insert(report, (self.next_order, alert));
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// Clears a rejection after the mouse accepts a write for `report`.
    pub fn accept(&mut self, report: u8) -> Option<Alert> {
        self.rejections.remove(&report).map(|(_, alert)| alert)
    }

    /// Dismisses the currently shown rejection; does nothing when stopped.
    pub fn dismiss(&mut self) -> Option<Alert> {
        if self.stopped {
            return None;
        }
        let (&report, _) = self
            .rejections
            .iter()
            .max_by_key(|(_, (order, _))| *order)?;
        self.rejections.remove(&report).map(|(_, alert)| alert)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_naturally() {
        assert_eq!(age(5), "just now");
        assert_eq!(age(12 * 60 + 30), "12 min ago");
        assert_eq!(age(3 * 3600), "3 h ago");
        assert_eq!(age(2 * 86_400 + 5), "2 d ago");
        assert_eq!(
            battery_line(Some(70), Some(1000), 1000 + 720),
            "70% · 12 min ago"
        );
        assert_eq!(battery_line(None, None, 0), "Unknown");
    }

    #[test]
    fn summary_reflects_link_and_sleep() {
        assert_eq!(summary(None, false, Some(70)), "X3 · not connected");
        assert_eq!(
            summary(Some(Link::Receiver), false, Some(70)),
            "X3 · asleep"
        );
        assert_eq!(summary(Some(Link::Receiver), true, Some(70)), "X3 · 70%");
        assert_eq!(summary(Some(Link::Receiver), true, None), "X3 · connected");
        assert_eq!(summary(Some(Link::Cable), false, Some(70)), "X3 · on cable");
    }

    #[test]
    fn alerts_tell_restored_from_unknown_and_keep_the_codes() {
        let restored = Alert::Rejected {
            report: REPORT_POWER,
            status: 2,
            restored: true,
        };
        assert_eq!(restored.title(), "Power settings rejected");
        assert!(restored.body().starts_with("Restored"));
        assert_eq!(restored.detail(), "Report 0x05 · status 2");
        assert!(restored.dismissible());
        let unknown = Alert::Rejected {
            report: REPORT_DPI,
            status: 1,
            restored: false,
        };
        assert_eq!(unknown.title(), "DPI and sensor settings rejected");
        assert!(unknown.body().contains("unknown"));
        assert!(!Alert::Stopped.dismissible());
    }

    #[test]
    fn alerts_queue_shows_newest_reveals_next_and_prioritizes_stopped() {
        let mut alerts = Alerts::default();
        assert_eq!(alerts.current(), None);
        assert_eq!(alerts.dismiss(), None);

        let dpi = Alert::Rejected {
            report: REPORT_DPI,
            status: 1,
            restored: true,
        };
        let power = Alert::Rejected {
            report: REPORT_POWER,
            status: 2,
            restored: false,
        };
        alerts.reject(REPORT_DPI, 1, true);
        assert_eq!(alerts.current(), Some(dpi));
        alerts.reject(REPORT_POWER, 2, false);
        assert_eq!(alerts.current(), Some(power));

        // Accepting the newest section reveals the earlier rejection.
        assert_eq!(alerts.accept(REPORT_POWER), Some(power));
        assert_eq!(alerts.current(), Some(dpi));

        // Re-rejecting another section puts it on top; dismissing reveals the earlier one.
        let polling = Alert::Rejected {
            report: REPORT_POLLING,
            status: 3,
            restored: true,
        };
        alerts.reject(REPORT_POLLING, 3, true);
        assert_eq!(alerts.current(), Some(polling));
        assert_eq!(alerts.dismiss(), Some(polling));
        assert_eq!(alerts.current(), Some(dpi));
        assert_eq!(alerts.dismiss(), Some(dpi));
        assert_eq!(alerts.current(), None);

        // Stopped outranks rejections and cannot be dismissed or displaced.
        alerts.reject(REPORT_DPI, 1, true);
        alerts.stop();
        assert_eq!(alerts.current(), Some(Alert::Stopped));
        assert_eq!(alerts.dismiss(), None);
        alerts.reject(REPORT_POWER, 2, true);
        assert_eq!(alerts.current(), Some(Alert::Stopped));
        assert_eq!(alerts.accept(REPORT_DPI), Some(dpi));
        assert_eq!(alerts.current(), Some(Alert::Stopped));
    }

    #[test]
    fn low_battery_alert_fires_once_per_drop() {
        let mut a = LowBatteryAlert::default();
        assert!(!a.should_notify(20, 15, true));
        assert!(a.should_notify(10, 15, true));
        assert!(!a.should_notify(10, 15, true));
        assert!(!a.should_notify(20, 15, true)); // charged back up: re-arms
        assert!(a.should_notify(10, 15, true));
    }

    #[test]
    fn disabled_alert_stays_quiet_and_does_not_fire_late() {
        let mut a = LowBatteryAlert::default();
        assert!(!a.should_notify(10, 15, false));
        assert!(!a.should_notify(10, 15, true));
    }

    #[test]
    fn restart_while_low_does_not_repeat_the_alert() {
        let mut a = LowBatteryAlert::new(true);
        assert!(!a.should_notify(10, 15, true));
        assert!(!a.should_notify(20, 15, true));
        assert!(a.should_notify(10, 15, true));
    }

    #[test]
    fn subtitle_asks_for_a_nudge_only_when_waiting_on_receiver() {
        let wait = "Waiting for the mouse. Changes go out when it wakes.";
        assert_eq!(
            subtitle(Some(wait), Some(Link::Receiver), true, true),
            "To apply, nudge the mouse, then let go"
        );
        assert_eq!(
            subtitle(Some("Sending…"), Some(Link::Receiver), true, true),
            "To apply, nudge the mouse, then let go"
        );
        // Never shown on the cable, when disconnected, when not waiting, or with nothing pending.
        assert_eq!(subtitle(Some(wait), Some(Link::Cable), true, true), wait);
        assert_eq!(subtitle(Some(wait), None, true, true), wait);
        assert_eq!(
            subtitle(Some("Sending…"), Some(Link::Receiver), false, true),
            "Sending…"
        );
        assert_eq!(
            subtitle(Some("Saved to mouse"), Some(Link::Receiver), true, false),
            "Saved to mouse"
        );
        assert_eq!(subtitle(None, None, false, false), "Not connected");
        assert_eq!(
            subtitle(None, Some(Link::Receiver), false, false),
            "Connected"
        );
    }
}
