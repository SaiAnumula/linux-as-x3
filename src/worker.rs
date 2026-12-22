//! Background thread that owns the mouse: connects, listens, and delivers writes.

use std::collections::BTreeMap;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use crate::device::{self, Device, Link};
use crate::protocol::{self, Event, PREAMBLE, REPORT_PREAMBLE};

/// A complete feature report. `seq` identifies this write so an older write's
/// acknowledgement is never mistaken for a newer one's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub seq: u64,
    pub report: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Connected(Link),
    /// No mouse is attached: the connection dropped, or a device that could not
    /// be opened is gone.
    Disconnected,
    /// The config interface exists but cannot be opened (usually permissions).
    Unavailable(String),
    Battery {
        percent: u8,
        awake: bool,
    },
    DpiStage(u8),
    Saved {
        report: u8,
        seq: u64,
    },
    Rejected {
        report: u8,
        seq: u64,
        status: u8,
    },
    /// No acknowledgement; the write stays queued until the mouse answers.
    Waiting {
        report: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    Rejected(u8),
    NoAck,
}

pub trait Transport {
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()>;
    fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>>;
}

impl Transport for Device {
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        Device::set_feature(self, report)
    }
    fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        Device::read(self, timeout)
    }
}

/// The mouse drops writes that arrive right after it accepted one, presumably
/// while it stores the setting; the vendor app paces writes similarly.
const SETTLE: Duration = Duration::from_millis(150);
/// Over the receiver the mouse ignores a report sent right after the preamble ack.
const PREAMBLE_GAP: Duration = Duration::from_millis(200);
const PREAMBLE_ACK_TIMEOUT: Duration = Duration::from_millis(400);
const REPORT_ACK_TIMEOUT: Duration = Duration::from_millis(600);
const READ_SLICE: Duration = Duration::from_millis(100);
const SCAN_INTERVAL: Duration = Duration::from_secs(1);
const CABLE_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const RETRY_INTERVAL: Duration = Duration::from_secs(5);
const QUICK_DROP: Duration = Duration::from_secs(5);

/// Sends the preamble and `report`, waiting for the mouse to acknowledge each.
/// Events that arrive meanwhile go to `other`.
pub fn deliver(
    t: &mut impl Transport,
    report: &[u8],
    mut other: impl FnMut(Event),
) -> io::Result<Outcome> {
    // The mouse answers in order, so an ack left over from an earlier write that
    // timed out arrives before this write's preamble ack. Discard anything already
    // queued so it cannot be credited to this write.
    while let Some(frame) = t.read(Duration::ZERO)? {
        match protocol::parse_event(&frame) {
            Some(Event::Ack { .. }) | None => {}
            Some(e) => other(e),
        }
    }
    for (frame, timeout) in [
        (&PREAMBLE[..], PREAMBLE_ACK_TIMEOUT),
        (report, REPORT_ACK_TIMEOUT),
    ] {
        t.set_feature(frame)?;
        match await_ack(t, frame[0], timeout, &mut other)? {
            Some(0) => {}
            Some(status) if frame[0] != REPORT_PREAMBLE => return Ok(Outcome::Rejected(status)),
            Some(_) | None => return Ok(Outcome::NoAck),
        }
        if frame[0] == REPORT_PREAMBLE {
            std::thread::sleep(PREAMBLE_GAP);
        }
    }
    std::thread::sleep(SETTLE);
    Ok(Outcome::Accepted)
}

fn await_ack(
    t: &mut impl Transport,
    id: u8,
    timeout: Duration,
    other: &mut impl FnMut(Event),
) -> io::Result<Option<u8>> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let Some(frame) = t.read(left)? else { continue };
        match protocol::parse_event(&frame) {
            Some(Event::Ack { report, status }) if report == id => return Ok(Some(status)),
            Some(e) => other(e),
            None => {}
        }
    }
}

/// Writes not yet acknowledged, latest per report id.
#[derive(Debug, Default)]
pub struct Queue(BTreeMap<u8, Write>);

/// The device is gone, as opposed to a transfer that failed.
fn is_gone(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::ENODEV | libc::ENXIO | libc::ESHUTDOWN)
    )
}

impl Queue {
    pub fn push(&mut self, w: Write) {
        self.0.insert(w.report[0], w);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Tries every queued write in report-id order. Accepted and rejected writes
    /// leave the queue; unacknowledged or failed ones stay. Returns an error only
    /// when the device is gone.
    pub fn flush(
        &mut self,
        t: &mut impl Transport,
        mut emit: impl FnMut(Update),
    ) -> io::Result<()> {
        let ids: Vec<u8> = self.0.keys().copied().collect();
        for id in ids {
            let outcome = match deliver(t, &self.0[&id].report, |e| {
                if let Some(u) = event_update(e) {
                    emit(u);
                }
            }) {
                Ok(o) => o,
                Err(e) if is_gone(&e) => return Err(e),
                Err(_) => Outcome::NoAck,
            };
            match outcome {
                Outcome::Accepted => {
                    let seq = self.0.remove(&id).map_or(0, |w| w.seq);
                    emit(Update::Saved { report: id, seq });
                }
                Outcome::Rejected(status) => {
                    let seq = self.0.remove(&id).map_or(0, |w| w.seq);
                    emit(Update::Rejected {
                        report: id,
                        seq,
                        status,
                    });
                }
                Outcome::NoAck => emit(Update::Waiting { report: id }),
            }
        }
        Ok(())
    }
}

/// Stray acks and unknown codes carry nothing the UI shows.
fn event_update(e: Event) -> Option<Update> {
    match e {
        Event::Battery { percent, awake } => Some(Update::Battery { percent, awake }),
        Event::DpiStage(n) => Some(Update::DpiStage(n)),
        Event::Ack { .. } | Event::Other { .. } => None,
    }
}

fn shows_life(e: &Event) -> bool {
    matches!(
        e,
        Event::Battery { awake: true, .. } | Event::DpiStage(_) | Event::Other { .. }
    )
}

fn open_message(e: &io::Error) -> String {
    if e.kind() == io::ErrorKind::PermissionDenied {
        "No permission to open the mouse. Install the udev rule and replug the receiver.".into()
    } else {
        format!("Cannot open the mouse: {e}")
    }
}

/// What to report after a scan that opened nothing, given the last reported
/// open error. A repeated result reports nothing.
fn failed_scan_update(reported: &mut Option<String>, error: Option<String>) -> Option<Update> {
    if *reported == error {
        return None;
    }
    reported.clone_from(&error);
    Some(error.map_or(Update::Disconnected, Update::Unavailable))
}

/// Runs until `commands` closes.
pub fn run(commands: Receiver<Write>, updates: async_channel::Sender<Update>) {
    let emit = |u: Update| {
        let _ = updates.send_blocking(u);
    };
    let mut queue = Queue::default();
    let mut dev: Option<Device> = None;
    let mut connected_at = Instant::now();
    let mut quick_drops = 0u32;
    let mut unavailable: Option<String> = None;
    let mut next_scan = Instant::now();
    let mut next_cable_check = Instant::now();
    let mut retry_at: Option<Instant> = None;

    loop {
        // Gather commands; block briefly only while there is no device to read.
        let first = if dev.is_none() {
            match commands.recv_timeout(next_scan.saturating_duration_since(Instant::now())) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            None
        };
        let mut fresh = first.is_some();
        if let Some(c) = first {
            queue.push(c);
        }
        loop {
            match commands.try_recv() {
                Ok(c) => {
                    queue.push(c);
                    fresh = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if fresh {
            retry_at = Some(Instant::now());
        }

        let now = Instant::now();
        let on_receiver = matches!(&dev, Some(d) if d.node.link == Link::Receiver);
        let check_cable = on_receiver && now >= next_cable_check;
        if check_cable {
            next_cable_check = now + CABLE_CHECK_INTERVAL;
        }
        if (dev.is_none() && now >= next_scan) || check_cable {
            next_scan = now + SCAN_INTERVAL;
            let mut error = None;
            for node in device::candidates() {
                if check_cable && node.link != Link::Cable {
                    continue;
                }
                let link = node.link;
                match Device::open(node) {
                    Ok(d) => {
                        dev = Some(d);
                        connected_at = now;
                        unavailable = None;
                        error = None;
                        retry_at = retry_at.map(|t| t.max(now)).or(Some(now));
                        emit(Update::Connected(link));
                        break;
                    }
                    Err(e) => error = Some(open_message(&e)),
                }
            }
            if dev.is_none()
                && let Some(u) = failed_scan_update(&mut unavailable, error)
            {
                emit(u);
            }
        }

        let Some(d) = dev.as_mut() else { continue };

        let mut io_result = Ok(());
        if !queue.is_empty() && retry_at.is_some_and(|t| Instant::now() >= t) {
            io_result = queue.flush(d, emit);
            retry_at = (!queue.is_empty()).then(|| Instant::now() + RETRY_INTERVAL);
        }
        if io_result.is_ok() {
            io_result = d.read(READ_SLICE).map(|frame| {
                let Some(e) = frame.as_deref().and_then(protocol::parse_event) else {
                    return;
                };
                if !queue.is_empty() && shows_life(&e) {
                    retry_at = Some(Instant::now());
                }
                if let Some(u) = event_update(e) {
                    emit(u);
                }
            });
        }
        if io_result.is_err() {
            dev = None;
            // A node that keeps failing right after opening is retried less often.
            quick_drops = if connected_at.elapsed() < QUICK_DROP {
                (quick_drops + 1).min(5)
            } else {
                0
            };
            next_scan = Instant::now() + SCAN_INTERVAL * (1 << quick_drops);
            emit(Update::Disconnected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Answers each write with scripted input frames.
    #[derive(Default)]
    struct Fake {
        written: Vec<Vec<u8>>,
        replies: VecDeque<Vec<Vec<u8>>>,
        inbox: VecDeque<Vec<u8>>,
        /// errno every write fails with.
        fail: Option<i32>,
    }

    impl Fake {
        fn replying(replies: Vec<Vec<Vec<u8>>>) -> Self {
            Self {
                replies: replies.into(),
                ..Self::default()
            }
        }
    }

    impl Transport for Fake {
        fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
            if let Some(errno) = self.fail {
                return Err(io::Error::from_raw_os_error(errno));
            }
            self.written.push(report.to_vec());
            if let Some(frames) = self.replies.pop_front() {
                self.inbox.extend(frames);
            }
            Ok(())
        }
        fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            let frame = self.inbox.pop_front();
            if frame.is_none() {
                std::thread::sleep(timeout);
            }
            Ok(frame)
        }
    }

    fn ack(id: u8, status: u8) -> Vec<u8> {
        vec![0x03, 0x10, 0x50, status, id]
    }

    const BATTERY_60: [u8; 5] = [0x03, 0x10, 0x40, 0x01, 0x06];

    #[test]
    fn delivery_sends_preamble_first_and_waits_for_both_acks() {
        let mut t = Fake::replying(vec![
            vec![ack(0x0c, 0)],
            vec![BATTERY_60.to_vec(), ack(0x05, 0)],
        ]);
        let mut seen = Vec::new();
        let outcome = deliver(&mut t, &[0x05, 0x0f, 1], |e| seen.push(e)).unwrap();
        assert_eq!(outcome, Outcome::Accepted);
        assert_eq!(t.written, [PREAMBLE.to_vec(), vec![0x05, 0x0f, 1]]);
        assert_eq!(
            seen,
            [Event::Battery {
                percent: 60,
                awake: true
            }]
        );
    }

    #[test]
    fn stale_ack_from_an_earlier_write_is_not_credited() {
        let mut t = Fake::default();
        t.inbox.push_back(ack(0x04, 0));
        let outcome = deliver(&mut t, &[0x04], |_| {}).unwrap();
        assert_eq!(outcome, Outcome::NoAck);
    }

    #[test]
    fn checksum_rejection_is_reported() {
        let mut t = Fake::replying(vec![vec![ack(0x0c, 0)], vec![ack(0x05, 1)]]);
        let outcome = deliver(&mut t, &[0x05], |_| {}).unwrap();
        assert_eq!(outcome, Outcome::Rejected(1));
    }

    #[test]
    fn nonzero_preamble_ack_is_no_answer_not_a_rejection() {
        let mut t = Fake::replying(vec![vec![ack(REPORT_PREAMBLE, 1)]]);
        let outcome = deliver(&mut t, &[0x05], |_| {}).unwrap();
        assert_eq!(outcome, Outcome::NoAck);
        assert_eq!(t.written, [PREAMBLE.to_vec()]);
    }

    #[test]
    fn silent_mouse_means_no_ack_and_the_report_is_not_sent() {
        let mut t = Fake::default();
        let outcome = deliver(&mut t, &[0x04], |_| {}).unwrap();
        assert_eq!(outcome, Outcome::NoAck);
        assert_eq!(t.written, [PREAMBLE.to_vec()]);
    }

    #[test]
    fn open_error_is_reported_once_and_withdrawn_when_the_device_goes_away() {
        let mut reported = None;
        let unavailable = |msg: &str| Some(Update::Unavailable(msg.into()));
        for (error, want) in [
            (None, None),
            (Some("denied"), unavailable("denied")),
            (Some("denied"), None),
            (Some("busy"), unavailable("busy")),
            (None, Some(Update::Disconnected)),
            (None, None),
            (Some("busy"), unavailable("busy")),
        ] {
            let got = failed_scan_update(&mut reported, error.map(String::from));
            assert_eq!(got, want, "after {error:?}");
        }
    }

    #[test]
    fn queue_keeps_latest_write_per_report_until_acknowledged() {
        let w = |seq, report: Vec<u8>| Write { seq, report };
        let mut q = Queue::default();
        q.push(w(1, vec![0x04, 1]));
        q.push(w(2, vec![0x05, 1]));
        q.push(w(3, vec![0x04, 2]));

        // Asleep: nothing answers, both stay queued.
        let mut t = Fake::default();
        let mut updates = Vec::new();
        q.flush(&mut t, |u| updates.push(u)).unwrap();
        assert_eq!(
            updates,
            [Update::Waiting { report: 4 }, Update::Waiting { report: 5 }]
        );
        assert!(!q.is_empty());

        // Awake: the newest DPI write and the power write go through.
        let mut t = Fake::replying(vec![
            vec![ack(0x0c, 0)],
            vec![ack(0x04, 0)],
            vec![ack(0x0c, 0)],
            vec![ack(0x05, 0)],
        ]);
        updates.clear();
        q.flush(&mut t, |u| updates.push(u)).unwrap();
        assert_eq!(
            updates,
            [
                Update::Saved { report: 4, seq: 3 },
                Update::Saved { report: 5, seq: 2 }
            ]
        );
        assert_eq!(t.written[1], [0x04, 2]);
        assert!(q.is_empty());
    }

    #[test]
    fn rejected_write_leaves_the_queue_with_its_own_seq_and_flush_continues() {
        let mut q = Queue::default();
        q.push(Write {
            seq: 1,
            report: vec![0x04, 1],
        });
        q.push(Write {
            seq: 7,
            report: vec![0x04, 2],
        });
        q.push(Write {
            seq: 8,
            report: vec![0x05, 1],
        });
        let mut t = Fake::replying(vec![
            vec![ack(REPORT_PREAMBLE, 0)],
            vec![ack(0x04, 3)],
            vec![ack(REPORT_PREAMBLE, 0)],
            vec![ack(0x05, 0)],
        ]);
        let mut updates = Vec::new();
        q.flush(&mut t, |u| updates.push(u)).unwrap();
        assert_eq!(
            updates,
            [
                Update::Rejected {
                    report: 4,
                    seq: 7,
                    status: 3
                },
                Update::Saved { report: 5, seq: 8 }
            ]
        );
        assert!(q.is_empty());
    }

    #[test]
    fn failed_transfer_keeps_the_write_but_a_vanished_device_is_an_error() {
        let mut q = Queue::default();
        q.push(Write {
            seq: 1,
            report: vec![0x05, 1],
        });
        let mut t = Fake {
            fail: Some(libc::EPIPE),
            ..Fake::default()
        };
        let mut updates = Vec::new();
        q.flush(&mut t, |u| updates.push(u)).unwrap();
        assert_eq!(updates, [Update::Waiting { report: 5 }]);
        assert!(!q.is_empty());

        t.fail = Some(libc::ENODEV);
        assert!(q.flush(&mut t, |_| {}).is_err());
        assert!(!q.is_empty());
    }
}
