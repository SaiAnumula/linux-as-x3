//! Text and decisions shared by the window and the tray, kept free of GTK.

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
}
