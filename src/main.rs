mod tray;
mod ui;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use gtk::{gio, glib};

use x3::config::{self, Config, State};
use x3::device::Link;
use x3::protocol::{
    self, DEBOUNCE_MS_MIN, DPI_MAX, DPI_SLOTS, POLLING_RATES, Polling, Power, REPORT_DPI,
    REPORT_POLLING, REPORT_POWER, Sensor,
};
use x3::status::{self, AWAKE_TIMEOUT_SECS, Alert, Alerts, LowBatteryAlert, Presence};
use x3::worker::{self, Update, Write};

use ui::Ui;

const APP_ID: &str = "io.github.SaiAnumula.x3";
const DPI_SEND_DELAY: Duration = Duration::from_millis(350);
/// How long a closed app stays for the mouse to answer. It covers a few of the
/// worker's retries; a write still unanswered then goes out on the next start.
const EXIT_WAIT: Duration = Duration::from_secs(15);
/// How long a missing tray host may take to return before the window opens.
const TRAY_HOST_WAIT: Duration = Duration::from_secs(5);
const STATE_SAVE_INTERVAL: Duration = Duration::from_secs(60);

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Where install.sh puts the tray icons.
fn icon_dir() -> String {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("icons/hicolor/scalable/apps")
        .to_string_lossy()
        .into_owned()
}

struct Model {
    config: Config,
    state: State,
    link: Option<Link>,
    awake: bool,
    last_seen: Option<Instant>,
    unavailable: Option<String>,
    /// Outcome of the latest write, shown under the window title.
    note: Option<String>,
    /// A tray host is showing the icon, so hiding the window is safe.
    tray_visible: bool,
    tray_snapshot: Option<tray::Snapshot>,
    /// Set while the app has neither window nor icon and waits for a tray host.
    tray_timer: Option<glib::SourceId>,
    /// Sequence number of the newest write per report id.
    latest_write: BTreeMap<u8, u64>,
    /// Config as it was when each unsettled write was sent, by report id and seq.
    sent: BTreeMap<(u8, u64), Config>,
    /// Config as of the last write the mouse accepted, per report id. Missing
    /// for a report whose write from an earlier run is still unconfirmed.
    accepted: BTreeMap<u8, Config>,
    next_seq: u64,
    alert: LowBatteryAlert,
    /// Active problems shown above the column until resolved or dismissed.
    problems: Alerts,
    /// Stage the mouse reported after its stage button was pressed; cleared
    /// while a DPI write is pending, when a DPI write is sent or confirmed,
    /// or when the mouse disconnects.
    hw_stage: Option<usize>,
    /// The config file was unreadable and could not be moved aside, so saving
    /// would destroy it.
    config_locked: bool,
    dpi_timer: Option<glib::SourceId>,
    /// Set while the app is closed but stays for the mouse to answer; fires
    /// when `EXIT_WAIT` is over.
    exit_timer: Option<glib::SourceId>,
    state_saved_at: Instant,
}

struct App {
    app: adw::Application,
    ui: Ui,
    m: RefCell<Model>,
    /// Set while widgets are filled in from the model, so their handlers stay quiet.
    loading: Cell<bool>,
    commands: mpsc::Sender<Write>,
    tray: mpsc::Sender<tray::Command>,
}

/// Wraps a handler so it holds only a weak reference to the app.
fn weak<W: 'static>(app: &Rc<App>, f: impl Fn(&Rc<App>, &W) + 'static) -> impl Fn(&W) + 'static {
    let w: Weak<App> = Rc::downgrade(app);
    move |widget| {
        if let Some(a) = w.upgrade().filter(|a| !a.loading.get()) {
            f(&a, widget);
        }
    }
}

impl App {
    fn new(app: &adw::Application) -> Rc<Self> {
        let mut load_error = None;
        let mut config_locked = false;
        let path = config::config_path();
        let mut config: Config = config::load(&path).unwrap_or_else(|e| {
            // Keep the broken file; the next save would otherwise overwrite it.
            let kept = path.with_extension(format!("toml.bad-{}", unix_now()));
            load_error = Some(match std::fs::rename(&path, &kept) {
                Ok(()) => format!(
                    "Settings were unreadable ({e}). Using defaults; the old file is at {}",
                    kept.display()
                ),
                Err(r) => {
                    config_locked = true;
                    format!(
                        "Settings were unreadable ({e}) and could not be moved aside ({r}). \
                         Changes will not be saved until {} is fixed or removed.",
                        path.display()
                    )
                }
            });
            Config::default()
        });
        let reordered = config.sanitize();
        let mut state: State = config::load(&config::state_path()).unwrap_or_default();
        // Anything else was not written by this app and must not reach the mouse.
        for (id, slot) in [
            (REPORT_DPI, &mut state.pending_dpi),
            (REPORT_POWER, &mut state.pending_power),
            (REPORT_POLLING, &mut state.pending_polling),
        ] {
            if slot
                .as_ref()
                .is_some_and(|r| r.first() != Some(&id) || protocol::decode(r).is_none())
            {
                *slot = None;
            }
        }
        // The sorted DPI write sent below replaces any unconfirmed one, and no DPI
        // settings count as accepted until the mouse confirms it.
        if reordered {
            state.pending_dpi = None;
        }
        let accepted = [
            (REPORT_DPI, &state.pending_dpi),
            (REPORT_POWER, &state.pending_power),
            (REPORT_POLLING, &state.pending_polling),
        ]
        .into_iter()
        .filter(|&(id, slot)| slot.is_none() && !(reordered && id == REPORT_DPI))
        .map(|(id, _)| (id, config.clone()))
        .collect();
        let alert = LowBatteryAlert::new(state.low_alert_fired);

        let (commands, command_rx) = mpsc::channel();
        let (update_tx, update_rx) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("x3-device".into())
            .spawn(move || worker::run(command_rx, update_tx))
            .expect("spawn device thread");
        let (tray_actions, tray_rx) = async_channel::unbounded();
        let tray = tray::start(icon_dir(), tray_actions);

        let this = Rc::new(Self {
            app: app.clone(),
            ui: ui::build(app),
            m: RefCell::new(Model {
                config,
                state,
                link: None,
                awake: false,
                last_seen: None,
                unavailable: None,
                note: None,
                tray_visible: false,
                tray_snapshot: None,
                tray_timer: None,
                latest_write: BTreeMap::new(),
                sent: BTreeMap::new(),
                accepted,
                next_seq: 0,
                alert,
                problems: Alerts::default(),
                hw_stage: None,
                config_locked,
                dpi_timer: None,
                exit_timer: None,
                state_saved_at: Instant::now(),
            }),
            loading: Cell::new(false),
            commands,
            tray,
        });
        this.connect();
        this.load_widgets();
        this.rebuild_dpi();
        this.refresh();
        if let Some(e) = load_error {
            this.toast(&e);
        }

        // Writes the mouse never confirmed in an earlier run go out again, exactly as sent.
        let pending: Vec<Vec<u8>> = {
            let s = &this.m.borrow().state;
            [&s.pending_dpi, &s.pending_power, &s.pending_polling]
                .into_iter()
                .flatten()
                .cloned()
                .collect()
        };
        for report in pending {
            this.send_report(report);
        }
        // The mouse still cycles the stages in the order the file had them.
        if reordered {
            this.save_config();
            this.send_dpi();
        }
        if this.m.borrow().config.app.tray {
            this.start_tray();
        }

        glib::spawn_future_local(glib::clone!(
            #[weak]
            this,
            async move {
                while let Ok(u) = update_rx.recv().await {
                    this.on_update(u);
                    this.exit_if_settled();
                }
                // The worker returns only once the app drops its command sender,
                // so a closed channel here means the thread died.
                this.device_stopped();
                this.exit_if_settled();
            }
        ));
        glib::spawn_future_local(glib::clone!(
            #[weak]
            this,
            async move {
                while let Ok(a) = tray_rx.recv().await {
                    this.on_tray(a);
                }
            }
        ));
        app.connect_shutdown(glib::clone!(
            #[weak]
            this,
            move |_| this.flush_dpi_edit()
        ));
        let w = Rc::downgrade(&this);
        glib::timeout_add_seconds_local(5, move || match w.upgrade() {
            Some(a) => {
                a.tick();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        this
    }

    fn connect(self: &Rc<Self>) {
        let ui = &self.ui;
        ui.window.connect_close_request(glib::clone!(
            #[weak(rename_to = a)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |w| {
                if a.tray_hides_window() {
                    a.flush_dpi_edit();
                    w.set_visible(false);
                } else {
                    a.exit_once_settled();
                }
                glib::Propagation::Stop
            }
        ));
        ui.apply.connect_clicked(weak(self, |a, _| a.apply()));
        ui.discard
            .connect_clicked(weak(self, |a, _| a.load_widgets()));
        for &(accent, ref b) in &ui.swatches {
            b.connect_toggled(weak(self, move |a, t: &gtk::ToggleButton| {
                if t.is_active() {
                    a.m.borrow_mut().config.app.accent = accent;
                    a.repaint();
                    a.save_config();
                }
            }));
        }
        let w = Rc::downgrade(self);
        ui.stage_list.connect_row_activated(move |_, row| {
            if let Some(a) = w.upgrade().filter(|a| !a.loading.get()) {
                a.select_stage(row.index() as usize);
            }
        });
        for (i, stage) in ui.stages.iter().enumerate() {
            stage
                .entry
                .connect_activate(weak(self, move |a, e: &gtk::Entry| {
                    a.set_stage(i, &e.text())
                }));
            let typed = gtk::EventControllerFocus::new();
            typed.connect_leave(weak(self, move |a, f: &gtk::EventControllerFocus| {
                let Some(e) = f.widget().and_downcast::<gtk::Entry>() else {
                    return;
                };
                // Switching to another window also fires leave, but the entry keeps
                // the window's focus; only a move inside the window ends the edit.
                let still_focused = e
                    .root()
                    .and_then(|r| r.focus())
                    .is_some_and(|w| w.is_ancestor(&e));
                if !still_focused {
                    a.set_stage(i, &e.text());
                }
            }));
            stage.entry.add_controller(typed);
            stage
                .remove
                .connect_clicked(weak(self, move |a, _| a.remove_stage(i)));
        }
        ui.add.connect_clicked(weak(self, |a, _| a.add_stage()));
        ui.alert
            .dismiss
            .connect_clicked(weak(self, |a, _| a.dismiss_alert()));
        for &(color, ref b) in &ui.palette {
            b.connect_clicked(weak(self, move |a, _| a.set_stage_color(color)));
        }
        ui.hex.connect_activate(weak(self, |a, e: &gtk::Entry| {
            match ui::parse_hex(&e.text()) {
                Some(color) => a.set_stage_color(color),
                None => e.add_css_class("error"),
            }
        }));

        for c in [&ui.lift_off, &ui.polling] {
            c.connect_selected_notify(weak(self, |a, _| a.draft_changed()));
        }
        ui.debounce
            .connect_value_notify(weak(self, |a, r: &adw::SpinRow| {
                // The mouse stores debounce in 2 ms units.
                let even = (r.value().round() as u8 & !1).max(DEBOUNCE_MS_MIN);
                if f64::from(even) != r.value() {
                    r.set_value(even.into());
                } else {
                    a.draft_changed();
                }
            }));
        for s in [&ui.angle_snap, &ui.ripple, &ui.motion_sync] {
            s.connect_active_notify(weak(self, |a, _| a.draft_changed()));
        }
        for s in [&ui.sleep, &ui.deep_sleep] {
            s.connect_value_notify(weak(self, |a, _| a.draft_changed()));
        }

        ui.resend.connect_activated(weak(self, |a, _| a.resend()));
        ui.hover_pan
            .connect_active_notify(weak(self, |a, s: &adw::SwitchRow| {
                a.m.borrow_mut().config.app.hover_pan = s.is_active();
                a.ui.set_hover_pan(s.is_active());
                a.save_config();
            }));
        ui.tray
            .connect_active_notify(weak(self, |a, s: &adw::SwitchRow| {
                a.m.borrow_mut().config.app.tray = s.is_active();
                a.save_config();
                if s.is_active() {
                    a.start_tray();
                } else {
                    a.stop_tray();
                }
            }));
        ui.notify
            .connect_active_notify(weak(self, |a, s: &adw::SwitchRow| {
                a.m.borrow_mut().config.app.low_battery_notify = s.is_active();
                a.save_config();
                a.ui.threshold.set_sensitive(s.is_active());
            }));
        ui.threshold
            .connect_value_notify(weak(self, |a, r: &adw::SpinRow| {
                a.m.borrow_mut().config.app.low_battery_percent = r.value() as u8;
                a.save_config();
                a.refresh();
            }));
    }

    fn load_widgets(&self) {
        let c = self.m.borrow().config.clone();
        let ui = &self.ui;
        self.loading.set(true);
        for (accent, b) in &ui.swatches {
            b.set_active(*accent == c.app.accent);
        }
        self.repaint();
        ui.hover_pan.set_active(c.app.hover_pan);
        ui.set_hover_pan(c.app.hover_pan);
        self.set_section(&c, REPORT_DPI);
        self.set_section(&c, REPORT_POWER);
        self.set_section(&c, REPORT_POLLING);
        ui.tray.set_active(c.app.tray);
        ui.notify.set_active(c.app.low_battery_notify);
        ui.threshold.set_value(c.app.low_battery_percent.into());
        ui.threshold.set_sensitive(c.app.low_battery_notify);
        ui.dirty.set_reveal_child(false);
        self.loading.set(false);
    }

    /// Shows the stored settings of one report after the mouse rejected it,
    /// leaving unapplied edits in the other sections as they are.
    fn load_section(&self, report: u8) {
        let c = self.m.borrow().config.clone();
        self.loading.set(true);
        self.set_section(&c, report);
        self.loading.set(false);
        if report == REPORT_DPI {
            self.m.borrow_mut().hw_stage = None;
            self.rebuild_dpi();
        }
        self.draft_changed();
    }

    /// Sets the controls of one report's settings; the caller holds `loading`.
    fn set_section(&self, c: &Config, report: u8) {
        let ui = &self.ui;
        match report {
            REPORT_DPI => {
                ui.lift_off.set_selected(c.sensor.lift_off_2mm.into());
                ui.angle_snap.set_active(c.sensor.angle_snap);
                ui.ripple.set_active(c.sensor.ripple_control);
                ui.motion_sync.set_active(c.sensor.motion_sync);
            }
            REPORT_POWER => {
                ui.debounce.set_value(c.power.debounce_ms.into());
                ui.sleep.set_value(c.power.sleep_minutes.into());
                ui.deep_sleep.set_value(c.power.deep_sleep_minutes.into());
            }
            REPORT_POLLING => {
                let polling = POLLING_RATES.iter().position(|&hz| hz == c.polling.hz);
                ui.polling
                    .set_selected(polling.unwrap_or(POLLING_RATES.len() - 1) as u32);
            }
            _ => {}
        }
    }

    // ----------------------------------------------------------------- DPI stages

    fn rebuild_dpi(&self) {
        self.loading.set(true);
        let light = {
            let m = self.m.borrow();
            let c = &m.config;
            let dpi = &c.dpi;
            let ui = &self.ui;
            for (i, stage) in ui.stages.iter().enumerate() {
                stage.row.set_visible(i < dpi.stages.len());
                stage.remove.set_visible(dpi.stages.len() > 1);
                if let Some(value) = dpi.stages.get(i) {
                    let text = value.to_string();
                    if stage.entry.text() != text {
                        stage.entry.set_text(&text);
                    }
                }
                if i == dpi.active {
                    stage.row.add_css_class("selected");
                } else {
                    stage.row.remove_css_class("selected");
                }
            }
            ui.add.set_visible(dpi.stages.len() < DPI_SLOTS);
            c.app.stage_colors[dpi.active]
        };
        self.show_tags();
        self.ui.light(light, false);
        self.loading.set(false);
    }

    fn show_tags(&self) {
        let m = self.m.borrow();
        let active = m.config.dpi.active;
        for (i, stage) in self.ui.stages.iter().enumerate() {
            stage.start.set_visible(i == active);
            stage.live.set_visible(m.hw_stage == Some(i));
        }
    }

    fn select_stage(self: &Rc<Self>, i: usize) {
        let mut m = self.m.borrow_mut();
        let dpi = &mut m.config.dpi;
        if i < dpi.stages.len() && dpi.active != i {
            dpi.active = i;
            drop(m);
            self.schedule_dpi();
        }
    }

    /// Commits typed DPI for stage `i` and moves it into order; anything unreadable
    /// restores the stored value.
    fn set_stage(self: &Rc<Self>, i: usize, text: &str) {
        let mut m = self.m.borrow_mut();
        let dpi = &mut m.config.dpi;
        match (ui::parse_dpi(text), dpi.stages.get_mut(i)) {
            (Some(value), Some(stage)) if *stage != value => {
                *stage = value;
                dpi.sort();
                drop(m);
                self.schedule_dpi();
            }
            _ => {
                drop(m);
                self.rebuild_dpi();
            }
        }
    }

    fn set_stage_color(&self, color: u32) {
        let i = self.ui.picking.get();
        self.ui.picker.popdown();
        let active = {
            let c = &mut self.m.borrow_mut().config;
            c.app.stage_colors[i] = color;
            c.dpi.active
        };
        self.repaint();
        self.save_config();
        if i == active {
            self.ui.light(color, true);
        }
    }

    fn repaint(&self) {
        let app = &self.m.borrow().config.app;
        self.ui.paint(app.accent, &app.stage_colors);
    }

    fn add_stage(self: &Rc<Self>) {
        let added = {
            let c = &mut self.m.borrow_mut().config;
            if c.dpi.stages.len() >= DPI_SLOTS {
                return;
            }
            let last = c.dpi.stages.last().copied().unwrap_or(800);
            c.dpi.stages.push(last.saturating_add(400).min(DPI_MAX));
            c.dpi.stages.len() - 1
        };
        self.schedule_dpi();
        self.ui.stages[added].entry.grab_focus();
    }

    fn remove_stage(self: &Rc<Self>, i: usize) {
        // The × leaves focus where it was, so a DPI still being typed in another
        // row has not been committed yet; keep it before the rebuild resets the text.
        let typed = self.ui.stages.iter().enumerate().find_map(|(j, s)| {
            let focused = s
                .entry
                .state_flags()
                .contains(gtk::StateFlags::FOCUS_WITHIN);
            focused.then(|| ui::parse_dpi(&s.entry.text()).map(|v| (j, v)))?
        });
        {
            let c = &mut self.m.borrow_mut().config;
            let dpi = &mut c.dpi;
            if dpi.stages.len() <= 1 || i >= dpi.stages.len() {
                return;
            }
            if let Some((j, value)) = typed.filter(|&(j, _)| j != i) {
                dpi.stages[j] = value;
            }
            dpi.stages.remove(i);
            // The color goes with its stage; the freed one waits at the end for the next add.
            c.app.stage_colors[i..].rotate_left(1);
            if dpi.active > i || dpi.active >= dpi.stages.len() {
                dpi.active = dpi.active.saturating_sub(1);
            }
            dpi.sort();
        }
        self.repaint();
        self.schedule_dpi();
    }

    fn schedule_dpi(self: &Rc<Self>) {
        self.m.borrow_mut().hw_stage = None;
        self.rebuild_dpi();
        let color = {
            let c = &self.m.borrow().config;
            c.app.stage_colors[c.dpi.active]
        };
        self.ui.light(color, true);
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(DPI_SEND_DELAY, move || {
            if let Some(a) = w.upgrade() {
                a.m.borrow_mut().dpi_timer = None;
                a.save_config();
                a.send_dpi();
            }
        });
        if let Some(old) = self.m.borrow_mut().dpi_timer.replace(id) {
            old.remove();
        }
    }

    // ------------------------------------------------------------- sending writes

    fn send_dpi(&self) {
        // The report carries the starting stage, so the mouse may leave the one it reported.
        if self.m.borrow_mut().hw_stage.take().is_some() {
            let light = {
                let c = &self.m.borrow().config;
                c.app.stage_colors[c.dpi.active]
            };
            self.show_tags();
            self.ui.light(light, false);
        }
        let report = {
            let c = &self.m.borrow().config;
            protocol::dpi_report(&c.dpi, &c.sensor).map(|r| r.to_vec())
        };
        match report {
            Ok(r) => self.send_report(r),
            Err(e) => self.toast(&format!("Not sent: {e}")),
        }
    }

    fn send_power(&self) {
        let report = protocol::power_report(&self.m.borrow().config.power).map(|r| r.to_vec());
        match report {
            Ok(r) => self.send_report(r),
            Err(e) => self.toast(&format!("Not sent: {e}")),
        }
    }

    fn send_polling(&self) {
        let report = protocol::polling_report(&self.m.borrow().config.polling).map(|r| r.to_vec());
        match report {
            Ok(r) => self.send_report(r),
            Err(e) => self.toast(&format!("Not sent: {e}")),
        }
    }

    /// Records `report` as pending (so a restart replays it) and queues it.
    fn send_report(&self, report: Vec<u8>) {
        // Taken from the report, not the config: a write replayed from an
        // earlier run carries what was sent then, even if the file changed since.
        let mut snapshot = self.m.borrow().config.clone();
        if !snapshot.apply_report(&report) {
            self.toast("Not sent: malformed report");
            return;
        }
        let seq = {
            let mut m = self.m.borrow_mut();
            m.next_seq += 1;
            let seq = m.next_seq;
            m.latest_write.insert(report[0], seq);
            m.sent.insert((report[0], seq), snapshot);
            if let Some(slot) = pending_slot(&mut m.state, report[0]) {
                *slot = Some(report.clone());
            }
            seq
        };
        self.save_state();
        if self.commands.send(Write { seq, report }).is_ok() {
            self.show_progress();
        } else {
            self.device_stopped();
        }
    }

    fn device_stopped(&self) {
        let reset_light = {
            let mut m = self.m.borrow_mut();
            m.link = None;
            m.awake = false;
            let had_stage = m.hw_stage.take().is_some();
            m.problems.stop();
            m.note = Some(Alert::Stopped.title());
            had_stage.then(|| m.config.app.stage_colors[m.config.dpi.active])
        };
        if let Some(light) = reset_light {
            self.show_tags();
            self.ui.light(light, false);
        }
        self.sync_alert();
    }

    fn dismiss_alert(&self) {
        {
            let mut m = self.m.borrow_mut();
            let Some(dismissed) = m.problems.dismiss() else {
                return;
            };
            if m.note.as_deref() == Some(dismissed.title().as_str()) {
                m.note = m.problems.current().map(|a| a.title());
            }
        }
        self.sync_alert();
    }

    fn sync_alert(&self) {
        let alert = self.m.borrow().problems.current();
        let v = &self.ui.alert;
        if let Some(a) = alert {
            v.title.set_label(&a.title());
            v.body.set_label(a.body());
            v.detail.set_label(&a.detail());
            v.dismiss.set_visible(a.dismissible());
            v.frame.set_css_classes(&[
                "alert",
                if a == Alert::Stopped {
                    "error"
                } else {
                    "warning"
                },
            ]);
        }
        v.revealer.set_reveal_child(alert.is_some());
        self.refresh();
    }

    /// Clears the pending copy if `seq` is the newest write of `report`.
    /// Returns whether it was.
    fn settle(&self, report: u8, seq: u64) -> bool {
        let newest = {
            let mut m = self.m.borrow_mut();
            let newest = m.latest_write.get(&report) == Some(&seq);
            if newest && let Some(slot) = pending_slot(&mut m.state, report) {
                *slot = None;
            }
            newest
        };
        if newest {
            self.save_state();
        }
        newest
    }

    /// A typed DPI, or an edit still waiting for its send delay, is saved and queued now.
    fn flush_dpi_edit(self: &Rc<Self>) {
        // Closing the window or quitting from the tray ends a typed edit without
        // the in-window focus move that commits it.
        let typing = self.ui.stages.iter().position(|s| {
            s.entry
                .root()
                .and_then(|r| r.focus())
                .is_some_and(|w| w.is_ancestor(&s.entry))
        });
        if let Some(i) = typing {
            self.set_stage(i, &self.ui.stages[i].entry.text());
        }
        let timer = self.m.borrow_mut().dpi_timer.take();
        if let Some(id) = timer {
            id.remove();
            self.save_config();
            self.send_dpi();
        }
    }

    /// Says whether unconfirmed writes are on their way or wait for a link.
    fn show_progress(&self) {
        let connected = self.m.borrow().link.is_some();
        self.set_note(if connected {
            "Sending…"
        } else {
            "Waiting for the mouse. Changes go out when it's connected."
        });
    }

    fn set_note(&self, note: &str) {
        self.m.borrow_mut().note = Some(note.into());
        self.refresh();
    }

    fn draft(&self) -> (Sensor, Power, Polling) {
        let ui = &self.ui;
        let sensor = Sensor {
            lift_off_2mm: ui.lift_off.selected() == 1,
            ripple_control: ui.ripple.is_active(),
            angle_snap: ui.angle_snap.is_active(),
            motion_sync: ui.motion_sync.is_active(),
        };
        let power = Power {
            debounce_ms: ui.debounce.value() as u8,
            sleep_minutes: ui.sleep.value() as u8,
            deep_sleep_minutes: ui.deep_sleep.value() as u8,
        };
        let polling = Polling {
            hz: POLLING_RATES
                .get(ui.polling.selected() as usize)
                .copied()
                .unwrap_or(Polling::default().hz),
        };
        (sensor, power, polling)
    }

    fn draft_changed(&self) {
        let (sensor, power, polling) = self.draft();
        let c = &self.m.borrow().config;
        self.ui
            .dirty
            .set_reveal_child(sensor != c.sensor || power != c.power || polling != c.polling);
    }

    fn apply(self: &Rc<Self>) {
        let (sensor, power, polling) = self.draft();
        let (sensor_changed, power_changed, polling_changed) = {
            let c = &mut self.m.borrow_mut().config;
            let changed = (sensor != c.sensor, power != c.power, polling != c.polling);
            c.sensor = sensor;
            c.power = power;
            c.polling = polling;
            changed
        };
        self.save_config();
        if power_changed {
            self.send_power();
        }
        if polling_changed {
            self.send_polling();
        }
        if sensor_changed {
            // The sensor switches travel in the DPI report; send it now, current stages included.
            if let Some(id) = self.m.borrow_mut().dpi_timer.take() {
                id.remove();
            }
            self.send_dpi();
        }
        self.ui.dirty.set_reveal_child(false);
    }

    /// Sends the saved state again, for when another tool changed the mouse.
    fn resend(&self) {
        let timer = self.m.borrow_mut().dpi_timer.take();
        if let Some(id) = timer {
            id.remove();
            self.save_config();
        }
        self.send_dpi();
        self.send_power();
        self.send_polling();
    }

    // --------------------------------------------------------------- device news

    fn on_update(&self, u: Update) {
        let link_changed = matches!(u, Update::Connected(_) | Update::Disconnected);
        match u {
            Update::Connected(link) => {
                let mut m = self.m.borrow_mut();
                m.link = Some(link);
                m.unavailable = None;
                m.awake = link == Link::Cable;
            }
            Update::Disconnected => {
                let light = {
                    let mut m = self.m.borrow_mut();
                    m.link = None;
                    m.awake = false;
                    m.hw_stage = None;
                    m.config.app.stage_colors[m.config.dpi.active]
                };
                self.show_tags();
                self.ui.light(light, false);
            }
            Update::Unavailable(msg) => self.m.borrow_mut().unavailable = Some(msg),
            Update::Battery { percent, awake } => self.on_battery(percent, awake),
            Update::DpiStage(n) => {
                let i = usize::from(n.saturating_sub(1)).min(DPI_SLOTS - 1);
                let color = {
                    let mut m = self.m.borrow_mut();
                    let pending_dpi = m.dpi_timer.is_some() || m.state.pending_dpi.is_some();
                    m.hw_stage = (!pending_dpi && i < m.config.dpi.stages.len()).then_some(i);
                    m.config.app.stage_colors[i]
                };
                self.show_tags();
                self.ui.light(color, true);
                self.seen();
            }
            Update::Saved { report, seq } => {
                self.seen();
                if report == REPORT_DPI && self.m.borrow_mut().hw_stage.take().is_some() {
                    let light = {
                        let c = &self.m.borrow().config;
                        c.app.stage_colors[c.dpi.active]
                    };
                    self.show_tags();
                    self.ui.light(light, false);
                }
                let alert_changed = if self.settle(report, seq) {
                    let mut m = self.m.borrow_mut();
                    if let Some(cleared) = m.problems.accept(report) {
                        if m.note.as_deref() == Some(cleared.title().as_str()) {
                            m.note = m.problems.current().map(|a| a.title());
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if alert_changed {
                    self.sync_alert();
                }
                let (pending, current_alert) = {
                    {
                        let mut m = self.m.borrow_mut();
                        if let Some(c) = m.sent.remove(&(report, seq)) {
                            m.accepted.insert(report, c);
                        }
                        // Older writes of this report were replaced in the queue and never sent.
                        m.sent.retain(|&(r, s), _| r != report || s > seq);
                    }
                    let m = self.m.borrow();
                    let s = &m.state;
                    let pending = s.pending_dpi.is_some()
                        || s.pending_power.is_some()
                        || s.pending_polling.is_some();
                    (pending, m.problems.current())
                };
                if !pending {
                    match current_alert {
                        Some(a) => self.set_note(&a.title()),
                        None => self.set_note("Saved to mouse"),
                    }
                }
            }
            Update::Waiting { .. } => {
                self.set_note("Waiting for the mouse. Changes go out when it wakes.")
            }
            Update::Rejected {
                report,
                seq,
                status,
            } => {
                self.m
                    .borrow_mut()
                    .sent
                    .retain(|&(r, s), _| r != report || s > seq);
                if !self.settle(report, seq) {
                    return;
                }
                let restored = {
                    let m = &mut *self.m.borrow_mut();
                    let restored = m
                        .accepted
                        .get(&report)
                        .is_some_and(|a| m.config.restore_section(a, report));
                    // A pending DPI edit would resend the restored values and hide this rejection.
                    if restored
                        && report == REPORT_DPI
                        && let Some(id) = m.dpi_timer.take()
                    {
                        id.remove();
                    }
                    restored
                };
                if restored {
                    self.save_config();
                    self.load_section(report);
                }
                {
                    let mut m = self.m.borrow_mut();
                    m.problems.reject(report, status, restored);
                    if let Some(a) = m.problems.current() {
                        m.note = Some(a.title());
                    }
                }
                self.sync_alert();
                // The change won't reach the mouse, so a window hidden to wait
                // for it comes back to say so.
                if self.m.borrow().exit_timer.is_some() {
                    self.open();
                }
            }
        }
        if link_changed {
            let in_progress = {
                let m = self.m.borrow();
                let alert = m.problems.current().map(|a| a.title());
                // A refused write's title stays, like its card does.
                m.state.has_pending() && (alert.is_none() || m.note != alert)
            };
            if in_progress {
                self.show_progress();
            }
        }
        self.refresh();
    }

    fn seen(&self) {
        let mut m = self.m.borrow_mut();
        m.awake = true;
        m.last_seen = Some(Instant::now());
    }

    fn on_battery(&self, percent: u8, awake: bool) {
        let notify = {
            let mut m = self.m.borrow_mut();
            m.awake = awake;
            m.last_seen = Some(Instant::now());
            let changed = m.state.battery_percent != Some(percent);
            m.state.battery_percent = Some(percent);
            m.state.battery_at = Some(unix_now());
            let app = m.config.app.clone();
            let notify =
                m.alert
                    .should_notify(percent, app.low_battery_percent, app.low_battery_notify);
            let fired = m.alert.fired();
            let alert_changed = m.state.low_alert_fired != fired;
            m.state.low_alert_fired = fired;
            let due = changed || alert_changed || m.state_saved_at.elapsed() >= STATE_SAVE_INTERVAL;
            (due, notify)
        };
        if notify.0 {
            self.save_state();
        }
        if notify.1 {
            let n = gio::Notification::new("Mouse battery low");
            n.set_body(Some(&format!("Your X3 is at {percent}%.")));
            n.set_priority(gio::NotificationPriority::High);
            self.app.send_notification(Some("low-battery"), &n);
        }
    }

    fn tick(&self) {
        {
            let mut m = self.m.borrow_mut();
            let stale = m
                .last_seen
                .is_none_or(|t| t.elapsed().as_secs() >= AWAKE_TIMEOUT_SECS);
            if m.link == Some(Link::Receiver) && stale {
                m.awake = false;
            }
        }
        self.refresh();
    }

    fn refresh(&self) {
        let m = self.m.borrow();
        let line = status::battery_line(m.state.battery_percent, m.state.battery_at, unix_now());
        let presence = status::presence(m.link, m.awake);
        let connection = match (m.link, presence) {
            (Some(Link::Cable), _) => "USB cable".to_string(),
            (Some(Link::Receiver), Presence::Awake) => "2.4 GHz receiver".into(),
            (Some(Link::Receiver), _) => "2.4 GHz receiver · mouse asleep or off".into(),
            (None, _) => m
                .unavailable
                .clone()
                .unwrap_or_else(|| "Not found. Plug in the receiver or the cable.".into()),
        };
        self.ui.connection.set_label(match (m.link, presence) {
            (None, _) if m.unavailable.is_some() => "Unavailable",
            (None, _) => "Offline",
            (Some(Link::Cable), _) => "USB",
            (_, Presence::Awake) => "2.4 GHz",
            _ => "Asleep",
        });
        self.ui.connection.set_tooltip_text(Some(&connection));
        let battery = if m.link == Some(Link::Cable) && m.state.battery_percent.is_some() {
            format!("{line} · not reported over the cable")
        } else if m.link == Some(Link::Cable) {
            "Not reported over the cable".into()
        } else {
            line.clone()
        };
        let ui = &self.ui;
        match m.state.battery_percent {
            Some(p) => {
                ui.battery.set_label(&format!("{p}%"));
                ui.battery_level.set_value(f64::from(p) / 100.0);
                ui.battery_level.set_css_classes(&[
                    "battery",
                    ui::charge_class(p, m.config.app.low_battery_percent),
                ]);
            }
            None => ui.battery.set_label("Battery unknown"),
        }
        ui.battery_icon
            .set_visible(m.state.battery_percent.is_some());
        ui.battery.set_tooltip_text(Some(&battery));
        let subtitle = match (&m.note, m.link) {
            (Some(note), _) => note.as_str(),
            (None, None) => "Not connected",
            (None, Some(_)) => "Connected",
        };
        self.ui.status.set_label(subtitle);
        self.ui.status.set_tooltip_text(Some(subtitle));

        let shows_icon = m.config.app.tray && m.exit_timer.is_none();
        let snap = shows_icon.then(|| tray::Snapshot {
            link: m.link,
            awake: m.awake,
            percent: m.state.battery_percent,
            battery_line: line,
            low: status::is_low(m.state.battery_percent, m.config.app.low_battery_percent),
        });
        drop(m);
        if let Some(snap) = snap {
            let mut m = self.m.borrow_mut();
            if m.tray_snapshot.as_ref() != Some(&snap) {
                m.tray_snapshot = Some(snap.clone());
                let _ = self.tray.send(tray::Command::Show(snap));
            }
        }
    }

    // ------------------------------------------------------------ opening, exiting

    /// Shows the window, calling off an exit that was waiting for the mouse.
    fn open(&self) {
        self.stop_waiting_for_tray();
        let exit = self.m.borrow_mut().exit_timer.take();
        if let Some(id) = exit {
            id.remove();
            if self.m.borrow().config.app.tray {
                self.start_tray();
            }
        }
        self.ui.window.present();
    }

    /// Closes the app. Exiting now would drop a write the mouse has yet to
    /// answer, so the app first waits for it, out of sight.
    fn exit_once_settled(self: &Rc<Self>) {
        self.flush_dpi_edit();
        if self.settled() {
            self.app.quit();
            return;
        }
        self.ui.window.set_visible(false);
        self.stop_tray();
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(EXIT_WAIT, move || {
            if let Some(a) = w.upgrade() {
                // This timer is gone now, and removing it again would panic.
                a.m.borrow_mut().exit_timer = None;
                a.app.quit();
            }
        });
        if let Some(old) = self.m.borrow_mut().exit_timer.replace(id) {
            old.remove();
        }
    }

    fn exit_if_settled(&self) {
        if self.m.borrow().exit_timer.is_some() && self.settled() {
            self.app.quit();
        }
    }

    /// Nothing is left to wait for: the mouse answered every write, or it is
    /// not connected.
    fn settled(&self) -> bool {
        let m = self.m.borrow();
        m.link.is_none() || !m.state.has_pending()
    }

    // ------------------------------------------------------------------- tray

    /// The tray thread reports a missing tray host itself, so assume the icon
    /// shows until told otherwise.
    fn start_tray(&self) {
        {
            let mut m = self.m.borrow_mut();
            m.tray_visible = true;
            m.tray_snapshot = None;
        }
        self.refresh();
    }

    fn stop_tray(&self) {
        self.stop_waiting_for_tray();
        {
            let mut m = self.m.borrow_mut();
            m.tray_visible = false;
            m.tray_snapshot = None;
        }
        let _ = self.tray.send(tray::Command::Hide);
    }

    /// Opens the window if no tray host shows the icon in time, so the app is
    /// not left without either. A host that restarts, or starts after the app
    /// at login, is back sooner than that.
    fn wait_for_tray(self: &Rc<Self>) {
        let mut m = self.m.borrow_mut();
        if m.tray_timer.is_some() {
            return;
        }
        let w = Rc::downgrade(self);
        m.tray_timer = Some(glib::timeout_add_local_once(TRAY_HOST_WAIT, move || {
            if let Some(a) = w.upgrade() {
                a.m.borrow_mut().tray_timer = None;
                a.ui.window.present();
            }
        }));
    }

    fn stop_waiting_for_tray(&self) {
        let timer = self.m.borrow_mut().tray_timer.take();
        if let Some(id) = timer {
            id.remove();
        }
    }

    fn tray_hides_window(&self) -> bool {
        let m = self.m.borrow();
        m.config.app.tray && m.tray_visible
    }

    fn on_tray(self: &Rc<Self>, a: tray::Action) {
        match a {
            tray::Action::Open => self.open(),
            tray::Action::Quit => self.exit_once_settled(),
            // The icon was taken down on purpose; the window stays hidden.
            _ if self.m.borrow().exit_timer.is_some() => {}
            tray::Action::Visible(v) => {
                {
                    let mut m = self.m.borrow_mut();
                    m.tray_visible = v && m.config.app.tray;
                }
                if v {
                    self.stop_waiting_for_tray();
                } else if !self.ui.window.is_visible() {
                    self.wait_for_tray();
                }
            }
            tray::Action::Failed(e) => {
                {
                    let mut m = self.m.borrow_mut();
                    m.tray_visible = false;
                }
                self.stop_waiting_for_tray();
                self.toast(&format!("Tray icon unavailable: {e}"));
                self.ui.window.present();
            }
        }
    }

    // ------------------------------------------------------------------ helpers

    fn toast(&self, msg: &str) {
        self.ui.toasts.add_toast(adw::Toast::new(msg));
    }

    fn save_config(&self) {
        if self.m.borrow().config_locked {
            self.toast("Settings not saved: the unreadable config file is still in place");
            return;
        }
        if let Err(e) = config::save(&config::config_path(), &self.m.borrow().config) {
            self.toast(&format!("Could not save settings: {e}"));
        }
    }

    fn save_state(&self) {
        let mut m = self.m.borrow_mut();
        m.state_saved_at = Instant::now();
        if let Err(e) = config::save(&config::state_path(), &m.state) {
            drop(m);
            self.toast(&format!("Could not save state: {e}"));
        }
    }
}

fn pending_slot(state: &mut State, report: u8) -> Option<&mut Option<Vec<u8>>> {
    match report {
        REPORT_DPI => Some(&mut state.pending_dpi),
        REPORT_POWER => Some(&mut state.pending_power),
        REPORT_POLLING => Some(&mut state.pending_polling),
        _ => None,
    }
}

fn main() -> glib::ExitCode {
    let background = std::env::args().skip(1).any(|a| a == "--background");
    let app = adw::Application::builder().application_id(APP_ID).build();
    let instance: RefCell<Option<Rc<App>>> = RefCell::default();
    app.connect_activate(move |app| {
        if let Some(a) = instance.borrow().as_ref() {
            a.open();
            return;
        }
        let a = App::new(app);
        if !(background && a.tray_hides_window()) {
            a.ui.window.present();
        }
        *instance.borrow_mut() = Some(a);
    });
    // Our own flags are handled above; GApplication would reject them.
    let argv0: Vec<String> = std::env::args().take(1).collect();
    app.run_with_args(&argv0)
}
