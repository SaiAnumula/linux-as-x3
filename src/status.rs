//! Text and decisions shared by the window and the tray, kept free of GTK.

use crate::device::Link;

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
