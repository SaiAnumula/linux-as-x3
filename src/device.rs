//! Finding and talking to the X3's configuration interface through Linux hidraw.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::protocol::{PID_CABLE, PID_RECEIVER, REPORT_DPI, VENDOR_ID};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Receiver,
    Cable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub path: PathBuf,
    pub link: Link,
    /// The node's sysfs directory, used to confirm `path` still is this device.
    sys: PathBuf,
    /// Inode of `sys`. A replugged device can get its old name back, but sysfs
    /// gives it a new inode.
    instance: u64,
}

/// Configuration interfaces present right now, cable first.
pub fn candidates() -> Vec<Node> {
    by_preference(find_in(Path::new("/sys/class/hidraw")))
}

fn by_preference(mut nodes: Vec<Node>) -> Vec<Node> {
    nodes.sort_by_key(|n| n.link != Link::Cable);
    nodes
}

fn find_in(sysfs: &Path) -> Vec<Node> {
    let Ok(entries) = fs::read_dir(sysfs) else {
        return Vec::new();
    };
    let mut nodes: Vec<Node> = entries
        .flatten()
        .filter_map(|e| {
            let dev = e.path().join("device");
            let instance = fs::metadata(e.path()).ok()?.ino();
            let link = link_for(&fs::read_to_string(dev.join("uevent")).ok()?)?;
            let descriptor = fs::read(dev.join("report_descriptor")).ok()?;
            has_feature_report(&descriptor, REPORT_DPI).then(|| Node {
                path: Path::new("/dev").join(e.file_name()),
                link,
                sys: e.path(),
                instance,
            })
        })
        .collect();
    nodes.sort_by(|a, b| a.path.cmp(&b.path));
    nodes
}

fn link_for(uevent: &str) -> Option<Link> {
    let id = uevent.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
    let mut parts = id.split(':').skip(1).map(|p| u32::from_str_radix(p, 16));
    let (Some(Ok(vid)), Some(Ok(pid))) = (parts.next(), parts.next()) else {
        return None;
    };
    if vid != u32::from(VENDOR_ID) {
        return None;
    }
    match u16::try_from(pid).ok()? {
        PID_RECEIVER => Some(Link::Receiver),
        PID_CABLE => Some(Link::Cable),
        _ => None,
    }
}

/// Whether a HID report descriptor declares a Feature item under `report_id`.
fn has_feature_report(descriptor: &[u8], report_id: u8) -> bool {
    let mut current_id = 0u32;
    let mut i = 0;
    while i < descriptor.len() {
        let prefix = descriptor[i];
        if prefix == 0xfe {
            // Long item: size byte, tag byte, data.
            let Some(&size) = descriptor.get(i + 1) else {
                break;
            };
            i += 3 + usize::from(size);
            continue;
        }
        let size = [0, 1, 2, 4][usize::from(prefix & 0x03)];
        let data = descriptor
            .get(i + 1..i + 1 + size)
            .map(|d| d.iter().rev().fold(0u32, |acc, &b| acc << 8 | u32::from(b)))
            .unwrap_or(0);
        match prefix & 0xfc {
            0x84 => current_id = data,
            0xb0 if current_id == u32::from(report_id) => return true,
            _ => {}
        }
        i += 1 + size;
    }
    false
}

/// With `X3_DEBUG` set, every frame in and out is logged to stderr.
fn debug(dir: &str, frame: &[u8]) {
    static START: OnceLock<Option<Instant>> = OnceLock::new();
    if let Some(start) = START.get_or_init(|| std::env::var_os("X3_DEBUG").map(|_| Instant::now()))
    {
        let hex: Vec<String> = frame.iter().map(|b| format!("{b:02x}")).collect();
        eprintln!(
            "{:>9.3} {dir} {}",
            start.elapsed().as_secs_f64(),
            hex.join(" ")
        );
    }
}

pub struct Device {
    file: File,
    pub node: Node,
}

const fn hidiocsfeature(len: usize) -> libc::c_ulong {
    // _IOC(_IOC_WRITE | _IOC_READ, 'H', 0x06, len)
    ((3 << 30) | (len << 16) | ((b'H' as usize) << 8) | 0x06) as libc::c_ulong
}

impl Device {
    pub fn open(node: Node) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&node.path)?;
        // hidraw numbers are reused on hotplug; make sure the opened node is
        // still the mouse that discovery found before writing anything to it.
        let rdev = file.metadata()?.rdev();
        let expected = format!("{}:{}\n", libc::major(rdev), libc::minor(rdev));
        let same_dev = fs::read_to_string(node.sys.join("dev")).is_ok_and(|d| d == expected);
        let same_link = fs::read_to_string(node.sys.join("device/uevent"))
            .is_ok_and(|u| link_for(&u) == Some(node.link));
        let config_interface = fs::read(node.sys.join("device/report_descriptor"))
            .is_ok_and(|d| has_feature_report(&d, REPORT_DPI));
        if !(same_dev && same_link && config_interface) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the device changed while it was being opened",
            ));
        }
        Ok(Self { file, node })
    }

    pub fn set_feature(&self, report: &[u8]) -> io::Result<()> {
        debug(">>", report);
        let mut buf = report.to_vec();
        let mut attempt = 0;
        loop {
            // SAFETY: HIDIOCSFEATURE reads `buf.len()` bytes from a valid, owned buffer.
            let rc = unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    hidiocsfeature(buf.len()),
                    buf.as_mut_ptr(),
                )
            };
            if rc >= 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            attempt += 1;
            // The receiver stalls the first control transfer after it has been idle.
            let transient = matches!(
                err.raw_os_error(),
                Some(libc::EPIPE | libc::EAGAIN | libc::ETIMEDOUT | libc::EIO)
            );
            if !transient || attempt == 3 {
                return Err(err);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits up to `timeout` for one input report. `Ok(None)` means nothing arrived.
    pub fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        let mut pfd = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: one valid pollfd for the duration of the call.
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            return if err.kind() == io::ErrorKind::Interrupted {
                Ok(None)
            } else {
                Err(err)
            };
        }
        if rc == 0 {
            return Ok(None);
        }
        // Drain a queued report (such as an ack) before acting on a hangup.
        if pfd.revents & libc::POLLIN == 0 {
            return Err(io::Error::from_raw_os_error(libc::ENODEV));
        }
        let mut buf = [0u8; 64];
        match self.file.read(&mut buf) {
            Ok(n) => {
                debug("<<", &buf[..n]);
                Ok(Some(buf[..n].to_vec()))
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Interface 2 of the X3 receiver, as read from sysfs on real hardware.
    const RECEIVER_CONFIG: &str = "05010980a101850105011981298315002501950375018106950175058101c0050c0901a1018502150026800319002a8003751095018100c0050a0900a10185031900290015002500750895048101c0050b0900a10185049533b1018505950cb10185069508b10185079507b1018508953ab1018509953fb101850a9507b101850b9507b101850c9505b10185109507b10185a09507b10185229583b10185239583b10185249507b1018525950cb10185269508b10185279507b10185289583b10185299580b101852a9583b101852b9507b101852c9503b101852d9583b10185239582b101852e9504b101c0";
    // Interface 1 of the receiver: the plain mouse, no feature reports.
    const RECEIVER_MOUSE: &str = "05010902a1010901a1000509190129051500250195057501810295017503810105010930093116018026ff7f75109502810609381581257f750895018106050c0a380295018106c0c0";

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn config_interface_is_the_one_with_feature_report_4() {
        assert!(has_feature_report(&hex(RECEIVER_CONFIG), REPORT_DPI));
        assert!(has_feature_report(&hex(RECEIVER_CONFIG), 0xa0));
        assert!(!has_feature_report(&hex(RECEIVER_CONFIG), 0x03));
        assert!(!has_feature_report(&hex(RECEIVER_MOUSE), REPORT_DPI));
    }

    #[test]
    fn uevent_ids_map_to_links() {
        let uevent = |id: &str| format!("DRIVER=hid-generic\nHID_ID={id}\nHID_NAME=Beken\n");
        assert_eq!(
            link_for(&uevent("0003:00001D57:0000FA60")),
            Some(Link::Receiver)
        );
        assert_eq!(
            link_for(&uevent("0003:00001D57:0000FA61")),
            Some(Link::Cable)
        );
        assert_eq!(link_for(&uevent("0003:00003434:0000D030")), None);
        assert_eq!(link_for("HID_NAME=nothing\n"), None);
    }

    #[test]
    fn finds_config_nodes_in_a_sysfs_tree_and_prefers_the_cable() {
        let root = std::env::temp_dir().join(format!("x3-sysfs-{}", std::process::id()));
        let add = |name: &str, id: &str, desc: &str| {
            let dev = root.join(name).join("device");
            fs::create_dir_all(&dev).unwrap();
            fs::write(dev.join("uevent"), format!("HID_ID={id}\n")).unwrap();
            fs::write(dev.join("report_descriptor"), hex(desc)).unwrap();
        };
        add("hidraw6", "0003:00001D57:0000FA60", RECEIVER_MOUSE);
        add("hidraw7", "0003:00001D57:0000FA60", RECEIVER_CONFIG);
        add("hidraw11", "0003:00001D57:0000FA61", RECEIVER_CONFIG);
        let nodes = find_in(&root);
        fs::remove_dir_all(&root).unwrap();

        let found: Vec<(&str, Link)> = nodes
            .iter()
            .map(|n| (n.path.to_str().unwrap(), n.link))
            .collect();
        assert_eq!(
            found,
            [
                ("/dev/hidraw11", Link::Cable),
                ("/dev/hidraw7", Link::Receiver)
            ]
        );
        let reversed: Vec<Node> = nodes.iter().rev().cloned().collect();
        assert_eq!(by_preference(reversed)[0].link, Link::Cable);
    }
}
