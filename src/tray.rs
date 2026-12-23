//! StatusNotifierItem tray icon (shown by Waybar's `tray` module).
//!
//! ksni's calls wait on D-Bus, so the icon lives on its own thread and the GTK
//! thread only sends it snapshots.

use std::sync::mpsc;

use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{MenuItem, OfflineReason, ToolTip};

use x3::device::Link;
use x3::status;

#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Quit,
    /// Whether a tray host is currently showing the icon.
    Visible(bool),
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub link: Option<Link>,
    pub awake: bool,
    pub percent: Option<u8>,
    pub battery_line: String,
    pub low: bool,
}

pub enum Command {
    Show(Snapshot),
    Hide,
}

struct MouseTray {
    snap: Snapshot,
    icon_dir: String,
    actions: async_channel::Sender<Action>,
}

impl MouseTray {
    fn send(&self, a: Action) {
        let _ = self.actions.send_blocking(a);
    }
}

impl ksni::Tray for MouseTray {
    fn id(&self) -> String {
        "x3".into()
    }

    fn title(&self) -> String {
        "X3 mouse".into()
    }

    fn icon_theme_path(&self) -> String {
        self.icon_dir.clone()
    }

    fn icon_name(&self) -> String {
        if self.snap.low {
            "x3-mouse-low"
        } else {
            "x3-mouse"
        }
        .into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: status::summary(self.snap.link, self.snap.awake, self.snap.percent),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Action::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: format!("Battery: {}", self.snap.battery_line),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Open settings".into(),
                activate: Box::new(|t: &mut Self| t.send(Action::Open)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|t: &mut Self| t.send(Action::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn watcher_online(&self) {
        self.send(Action::Visible(true));
    }

    fn watcher_offline(&self, _reason: OfflineReason) -> bool {
        self.send(Action::Visible(false));
        true // keep running; the icon returns when a tray host appears
    }
}

/// Starts the thread that owns the icon. Of several pending commands, only the
/// newest icon is shown.
pub fn start(icon_dir: String, actions: async_channel::Sender<Action>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel::<Command>();
    std::thread::Builder::new()
        .name("x3-tray".into())
        .spawn(move || {
            let mut handle: Option<ksni::blocking::Handle<MouseTray>> = None;
            while let Ok(mut cmd) = rx.recv() {
                let mut hide = matches!(cmd, Command::Hide);
                while let Ok(newer) = rx.try_recv() {
                    hide |= matches!(newer, Command::Hide);
                    cmd = newer;
                }
                // A skipped hide still counts: the new icon then reports whether
                // a tray host shows it, which an update of the old one doesn't.
                if hide && let Some(h) = handle.take() {
                    h.shutdown().wait();
                }
                match cmd {
                    Command::Show(snap) => match &handle {
                        Some(h) => {
                            h.update(|t| t.snap = snap);
                        }
                        None => {
                            let tray = MouseTray {
                                snap,
                                icon_dir: icon_dir.clone(),
                                actions: actions.clone(),
                            };
                            // At login the app can start before Waybar provides the watcher.
                            match tray.assume_sni_available(true).spawn() {
                                Ok(h) => handle = Some(h),
                                Err(e) => {
                                    let _ = actions.send_blocking(Action::Failed(e.to_string()));
                                }
                            }
                        }
                    },
                    Command::Hide => {}
                }
            }
        })
        .expect("spawn tray thread");
    tx
}
