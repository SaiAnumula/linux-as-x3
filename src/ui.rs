mod camera;
mod mesh;
mod render;
mod scene;
mod style;

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use camera::{Camera, Focus};
use gtk::{
    Align,
    Orientation::{Horizontal, Vertical},
};
use scene::Scene;
use x3::{
    config::{Accent, LOW_BATTERY_PERCENT_MAX, LOW_BATTERY_PERCENT_MIN},
    protocol::{
        DEBOUNCE_MS_MAX, DEBOUNCE_MS_MIN, DPI_MAX, DPI_MIN, DPI_SLOTS, DPI_STEP, POLLING_RATES,
        SLEEP_MAX_MINUTES, SLEEP_MIN_MINUTES,
    },
};

pub use style::PALETTE;

/// Width of the right-hand column; the preview centers the mouse in what is left.
const PANEL: i32 = 354;

pub struct Stage {
    pub row: gtk::ListBoxRow,
    pub entry: gtk::Entry,
    /// Marks the saved starting stage.
    pub start: gtk::Label,
    /// Marks the stage the mouse reported last.
    pub live: gtk::Label,
    pub remove: gtk::Button,
}

/// A persistent problem shown above the column's pages.
pub struct AlertView {
    pub revealer: gtk::Revealer,
    pub frame: gtk::Box,
    pub title: gtk::Label,
    pub body: gtk::Label,
    pub detail: gtk::Label,
    pub dismiss: gtk::Button,
}

pub struct Ui {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub status: gtk::Label,
    pub connection: gtk::Label,
    pub battery: gtk::Label,
    pub battery_icon: gtk::Box,
    pub battery_level: gtk::LevelBar,
    pub stage_list: gtk::ListBox,
    pub stages: Vec<Stage>,
    pub add: gtk::Button,
    pub alert: AlertView,
    /// Stage whose color the picker edits.
    pub picking: Rc<Cell<usize>>,
    pub picker: gtk::Popover,
    pub palette: Vec<(u32, gtk::Button)>,
    pub hex: gtk::Entry,
    pub lift_off: adw::ComboRow,
    pub polling: adw::ComboRow,
    pub debounce: adw::SpinRow,
    pub angle_snap: adw::SwitchRow,
    pub ripple: adw::SwitchRow,
    pub motion_sync: adw::SwitchRow,
    pub sleep: adw::SpinRow,
    pub deep_sleep: adw::SpinRow,
    pub apply: gtk::Button,
    pub discard: gtk::Button,
    pub dirty: gtk::Revealer,
    pub tray: adw::SwitchRow,
    pub notify: adw::SwitchRow,
    pub threshold: adw::SpinRow,
    pub hover_pan: adw::SwitchRow,
    pub resend: adw::ButtonRow,
    pub swatches: Vec<(Accent, gtk::ToggleButton)>,
    scene: Scene,
    provider: gtk::CssProvider,
}

impl Ui {
    pub fn paint(&self, accent: Accent, stages: &[u32; DPI_SLOTS]) {
        let (_, _, hex) = style::COLORS
            .into_iter()
            .find(|(a, ..)| *a == accent)
            .unwrap_or(style::COLORS[0]);
        style::paint(&self.provider, hex, stages);
        self.scene.accent.set(style::rgb(hex));
        self.scene.redraw();
    }
    /// Shows `color` on the preview's sensor light.
    pub fn light(&self, color: u32, pulse: bool) {
        self.scene.led.set(style::rgb(color));
        if pulse {
            self.scene.update(Camera::flash);
        } else {
            self.scene.redraw();
        }
    }
    pub fn set_hover_pan(&self, enabled: bool) {
        self.scene.update(|c| c.set_hover_pan(enabled));
    }
}

/// Reads a typed DPI, snapped to the mouse's step and range.
pub fn parse_dpi(text: &str) -> Option<u16> {
    let digits: String = text.chars().filter(|c| !matches!(c, ',' | ' ')).collect();
    let v: f64 = digits.parse::<u32>().ok()?.into();
    let step = f64::from(DPI_STEP);
    Some(((v / step).round() * step).clamp(DPI_MIN.into(), DPI_MAX.into()) as u16)
}

/// Reads `#rrggbb` or `rrggbb`.
pub fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// Battery color by charge, never the accent.
pub fn charge_class(percent: u8, low_threshold: u8) -> &'static str {
    match percent {
        p if p <= 20 || p < low_threshold => "low",
        21..=50 => "mid",
        _ => "good",
    }
}

fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes([class])
        .xalign(0.)
        .build()
}
fn status_label(class: &str) -> gtk::Label {
    gtk::Label::builder()
        .css_classes([class])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.)
        .build()
}
fn spin(title: &str, min: u8, max: u8, step: u8) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min.into(), max.into(), step.into());
    row.set_title(title);
    row
}
fn switch(title: &str, subtitle: &str) -> adw::SwitchRow {
    adw::SwitchRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build()
}
fn group(rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    for row in rows {
        g.add(*row);
    }
    g
}
fn section(page: &gtk::Box, title: &str, note: Option<&str>, content: &impl IsA<gtk::Widget>) {
    let b = gtk::Box::new(Vertical, 8);
    let header = gtk::Box::new(Horizontal, 8);
    let eyebrow = label(title, "eyebrow");
    eyebrow.set_hexpand(true);
    eyebrow.set_valign(Align::Baseline);
    header.append(&eyebrow);
    if let Some(note) = note {
        let note = label(note, "note");
        note.set_valign(Align::Baseline);
        header.append(&note);
    }
    b.append(&header);
    b.append(content);
    page.append(&b);
}
fn page() -> gtk::Box {
    gtk::Box::builder()
        .orientation(Vertical)
        .spacing(22)
        .margin_start(16)
        .margin_end(16)
        .margin_top(4)
        .margin_bottom(20)
        .build()
}
fn scrolled(child: &gtk::Box) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(child)
        .build()
}

fn stage_row(
    i: usize,
    picker: &gtk::Popover,
    hex: &gtk::Entry,
    picking: &Rc<Cell<usize>>,
) -> Stage {
    let line = gtk::Box::new(Horizontal, 10);
    let dot = gtk::Button::builder()
        .css_classes(["flat"])
        .tooltip_text(format!("Stage {} color", i + 1))
        .valign(Align::Center)
        .child(
            &gtk::Box::builder()
                .css_classes(["dot"])
                .halign(Align::Center)
                .valign(Align::Center)
                .build(),
        )
        .build();
    let (picker, hex, picking) = (picker.clone(), hex.clone(), picking.clone());
    dot.connect_clicked(move |b| {
        picking.set(i);
        hex.set_text("");
        hex.remove_css_class("error");
        if picker.parent().is_some() {
            picker.unparent();
        }
        picker.set_parent(b);
        picker.popup();
    });
    line.append(&dot);
    line.append(&label(&(i + 1).to_string(), "index"));
    let entry = gtk::Entry::builder()
        .input_purpose(gtk::InputPurpose::Digits)
        .width_chars(6)
        .max_width_chars(6)
        .max_length(6)
        .xalign(1.)
        .valign(Align::Center)
        .tooltip_text(format!("{DPI_MIN}–{DPI_MAX} DPI in steps of {DPI_STEP}"))
        .build();
    line.append(&entry);
    // Keeps × at the row's end whichever tags show.
    line.append(&gtk::Box::builder().hexpand(true).build());
    let start = label("Start", "tag");
    start.add_css_class("start");
    start.set_valign(Align::Center);
    start.set_tooltip_text(Some("Starting stage. Click another row to change it."));
    line.append(&start);
    let live = label("On mouse", "tag");
    live.add_css_class("live");
    live.set_valign(Align::Center);
    live.set_tooltip_text(Some("The stage the mouse switched to"));
    line.append(&live);
    let remove = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .css_classes(["flat", "remove"])
        .tooltip_text(format!("Remove stage {}", i + 1))
        .valign(Align::Center)
        // Taking focus would commit a typed DPI, and the re-sort that follows
        // would put another stage under the pointer before the click lands.
        .focus_on_click(false)
        .build();
    line.append(&remove);
    let row = gtk::ListBoxRow::builder()
        .child(&line)
        .css_classes(["stage", &format!("s{i}")])
        .build();
    Stage {
        row,
        entry,
        start,
        live,
        remove,
    }
}

fn alert_view() -> AlertView {
    let wrapped = |class: &str| {
        let l = label("", class);
        l.set_wrap(true);
        l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        // A wrapped label otherwise asks for its whole text on one line,
        // which would widen the fixed column.
        l.set_max_width_chars(1);
        l.set_hexpand(true);
        l
    };
    let title = wrapped("alert-title");
    let body = wrapped("alert-body");
    let detail = wrapped("alert-detail");
    // Lets the codes be copied into a bug report.
    detail.set_selectable(true);
    let dismiss = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .css_classes(["flat"])
        .tooltip_text("Dismiss")
        .valign(Align::Start)
        .build();
    let heading = gtk::Box::new(Horizontal, 8);
    heading.append(&title);
    heading.append(&dismiss);
    let frame = gtk::Box::builder()
        .orientation(Vertical)
        .spacing(2)
        .css_classes(["alert"])
        .accessible_role(gtk::AccessibleRole::Alert)
        .margin_start(16)
        .margin_end(16)
        .margin_bottom(12)
        .build();
    frame.append(&heading);
    frame.append(&body);
    frame.append(&detail);
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .transition_duration(180)
        .child(&frame)
        .build();
    AlertView {
        revealer,
        frame,
        title,
        body,
        detail,
        dismiss,
    }
}

fn color_picker() -> (gtk::Popover, Vec<(u32, gtk::Button)>, gtk::Entry) {
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(6)
        .build();
    let palette: Vec<_> = PALETTE
        .iter()
        .enumerate()
        .map(|(i, &hex)| {
            let b = gtk::Button::builder()
                .css_classes(["pick", &format!("p{i}")])
                .tooltip_text(format!("#{hex:06x}"))
                .build();
            grid.attach(&b, i as i32 % 6, i as i32 / 6, 1, 1);
            (hex, b)
        })
        .collect();
    let hex = gtk::Entry::builder()
        .placeholder_text("#rrggbb")
        .max_length(7)
        .width_chars(8)
        .build();
    hex.connect_changed(|e| e.remove_css_class("error"));
    let content = gtk::Box::new(Vertical, 10);
    content.append(&grid);
    content.append(&hex);
    let picker = gtk::Popover::builder()
        .child(&content)
        .css_classes(["picker"])
        .build();
    // The picker is shared by the stage dots, so it has a parent only while open.
    picker.connect_closed(|p| {
        let p = p.clone();
        gtk::glib::idle_add_local_once(move || {
            if !p.is_visible() && p.parent().is_some() {
                p.unparent();
            }
        });
    });
    (picker, palette, hex)
}

pub fn build(app: &adw::Application) -> Ui {
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let provider = style::install();
    let area = gtk::GLArea::new();
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&area));
    let fallback = label("", "status");
    fallback.set_halign(Align::Center);
    fallback.set_valign(Align::Center);
    fallback.set_margin_end(PANEL);
    fallback.set_can_target(false);
    fallback.set_visible(false);
    overlay.add_overlay(&fallback);
    let scene = Scene::new(&area, &fallback);

    // Identity and live status, straight on the canvas.
    let title = gtk::Box::new(Horizontal, 10);
    let brand = label("Attack Shark X3", "brand");
    brand.set_valign(Align::Baseline);
    let status = status_label("status");
    status.set_valign(Align::Baseline);
    title.append(&brand);
    title.append(&status);
    let meta = gtk::Box::new(Horizontal, 6);
    let battery_level = gtk::LevelBar::for_interval(0., 1.);
    battery_level.add_css_class("battery");
    let battery_icon = gtk::Box::new(Horizontal, 0);
    battery_icon.set_valign(Align::Center);
    battery_icon.append(&battery_level);
    let nub = gtk::Box::builder()
        .css_classes(["battery-nub"])
        .valign(Align::Center)
        .build();
    battery_icon.append(&nub);
    let battery = status_label("meta");
    let connection = status_label("meta");
    connection.add_css_class("dim");
    connection.set_margin_start(6);
    meta.append(&battery_icon);
    meta.append(&battery);
    meta.append(&connection);
    scene.watch(&meta, Focus::Power);
    let identity = gtk::Box::new(Vertical, 4);
    identity.append(&title);
    identity.append(&meta);
    identity.set_halign(Align::Start);
    identity.set_margin_start(22);
    identity.set_margin_top(16);
    identity.set_margin_bottom(12);
    let handle = gtk::WindowHandle::builder()
        .child(&identity)
        .valign(Align::Start)
        .margin_end(PANEL)
        .build();
    overlay.add_overlay(&handle);

    // Right column: the device page, or app settings behind the gear.
    let column = gtk::Box::new(Vertical, 0);
    column.add_css_class("column");
    column.set_width_request(PANEL);
    column.set_halign(Align::End);
    overlay.add_overlay(&column);
    let header = gtk::Box::new(Horizontal, 6);
    header.set_margin_start(16);
    header.set_margin_end(10);
    header.set_margin_top(10);
    header.set_margin_bottom(10);
    let heading = label("Mouse", "column-title");
    heading.set_hexpand(true);
    let gear = gtk::ToggleButton::builder()
        .icon_name("emblem-system-symbolic")
        .tooltip_text("App settings")
        .css_classes(["flat", "icon-button"])
        .valign(Align::Center)
        .build();
    header.append(&heading);
    header.append(&gear);
    header.append(&gtk::WindowControls::new(gtk::PackType::End));
    column.append(&gtk::WindowHandle::builder().child(&header).build());
    let alert = alert_view();
    column.append(&alert.revealer);
    let pages = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(150)
        .vexpand(true)
        .build();
    column.append(&pages);

    let device = page();
    let stage_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["stages"])
        .overflow(gtk::Overflow::Hidden)
        .build();
    let picking = Rc::new(Cell::new(0));
    let (picker, palette, hex) = color_picker();
    let stages: Vec<_> = (0..DPI_SLOTS)
        .map(|i| stage_row(i, &picker, &hex, &picking))
        .collect();
    for s in &stages {
        stage_list.append(&s.row);
    }
    let add = gtk::Button::builder()
        .label("Add stage")
        .css_classes(["flat", "add"])
        .halign(Align::Start)
        .build();
    let dpi = gtk::Box::new(Vertical, 6);
    dpi.append(&stage_list);
    dpi.append(&add);
    scene.watch(&dpi, Focus::Dpi);
    section(&device, "DPI STAGES", Some("Saves automatically"), &dpi);

    let lift_off = adw::ComboRow::builder()
        .title("Lift-off distance")
        .model(&gtk::StringList::new(&["1 mm", "2 mm"]))
        .build();
    let polling_labels: Vec<String> = POLLING_RATES.iter().map(|hz| format!("{hz} Hz")).collect();
    let polling_labels: Vec<&str> = polling_labels.iter().map(String::as_str).collect();
    let polling = adw::ComboRow::builder()
        .title("Polling rate")
        .model(&gtk::StringList::new(&polling_labels))
        .build();
    let debounce = spin("Debounce (ms)", DEBOUNCE_MS_MIN, DEBOUNCE_MS_MAX, 2);
    let angle_snap = switch("Angle snapping", "Straighten small deviations");
    let ripple = switch("Ripple control", "Reduce jitter at high DPI");
    let motion_sync = switch("Motion sync", "Match sensor reads to USB polling");
    scene.watch(&debounce, Focus::Clicks);
    for row in [
        polling.upcast_ref::<gtk::Widget>(),
        lift_off.upcast_ref(),
        angle_snap.upcast_ref(),
        ripple.upcast_ref(),
        motion_sync.upcast_ref(),
    ] {
        scene.watch(row, Focus::Sensor);
    }
    let sensor = group(&[
        polling.upcast_ref(),
        debounce.upcast_ref(),
        lift_off.upcast_ref(),
        angle_snap.upcast_ref(),
        ripple.upcast_ref(),
        motion_sync.upcast_ref(),
    ]);
    section(&device, "SENSOR", None, &sensor);
    let sleep = spin("Sleep (min)", SLEEP_MIN_MINUTES, SLEEP_MAX_MINUTES, 1);
    let deep_sleep = spin("Deep sleep (min)", SLEEP_MIN_MINUTES, SLEEP_MAX_MINUTES, 1);
    let timers = group(&[sleep.upcast_ref(), deep_sleep.upcast_ref()]);
    scene.watch(&timers, Focus::Power);
    section(&device, "POWER", None, &timers);

    let apply = gtk::Button::with_label("Apply");
    apply.add_css_class("suggested-action");
    let discard = gtk::Button::with_label("Discard");
    let bar = gtk::Box::builder()
        .orientation(Horizontal)
        .spacing(8)
        .homogeneous(true)
        .css_classes(["bar"])
        .build();
    bar.append(&discard);
    bar.append(&apply);
    let dirty = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .child(&bar)
        .build();
    let device_page = gtk::Box::new(Vertical, 0);
    device_page.append(&scrolled(&device));
    device_page.append(&dirty);
    pages.add_named(&device_page, Some("device"));

    let settings = page();
    let swatch_row = gtk::Box::new(Horizontal, 10);
    let mut swatches = Vec::new();
    let mut first: Option<gtk::ToggleButton> = None;
    for (i, (accent, name, _)) in style::COLORS.iter().enumerate() {
        let b = gtk::ToggleButton::builder()
            .css_classes(["swatch", &format!("s{i}")])
            .tooltip_text(*name)
            .build();
        b.set_group(first.as_ref());
        swatch_row.append(&b);
        first.get_or_insert(b.clone());
        swatches.push((*accent, b));
    }
    section(&settings, "ACCENT", None, &swatch_row);
    let hover_pan = switch(
        "Move model on hover",
        "Turn toward the section under the pointer",
    );
    section(
        &settings,
        "PREVIEW",
        None,
        &group(&[hover_pan.upcast_ref()]),
    );
    let tray = switch("Tray icon", "Keep running when the window closes");
    let notify = switch("Low battery notification", "");
    let threshold = spin(
        "Notify below (%)",
        LOW_BATTERY_PERCENT_MIN,
        LOW_BATTERY_PERCENT_MAX,
        5,
    );
    section(
        &settings,
        "BACKGROUND",
        None,
        &group(&[
            tray.upcast_ref(),
            notify.upcast_ref(),
            threshold.upcast_ref(),
        ]),
    );
    let resend = adw::ButtonRow::builder()
        .title("Send all settings to mouse")
        .build();
    let resend_note = label(
        "Use this if another tool changed the mouse's settings.",
        "note",
    );
    resend_note.set_wrap(true);
    let mouse = gtk::Box::new(Vertical, 6);
    mouse.append(&group(&[resend.upcast_ref()]));
    mouse.append(&resend_note);
    section(&settings, "MOUSE", None, &mouse);
    pages.add_named(&scrolled(&settings), Some("app"));

    let s = scene.clone();
    gear.connect_toggled(move |g| {
        let app = g.is_active();
        pages.set_visible_child_name(if app { "app" } else { "device" });
        heading.set_label(if app { "App settings" } else { "Mouse" });
        s.update(Camera::settle);
    });

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&overlay));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("X3")
        .default_width(960)
        .default_height(680)
        .width_request(720)
        .height_request(560)
        .content(&toasts)
        .css_classes(["studio"])
        .build();
    Ui {
        window,
        toasts,
        status,
        connection,
        battery,
        battery_icon,
        battery_level,
        stage_list,
        stages,
        add,
        alert,
        picking,
        picker,
        palette,
        hex,
        lift_off,
        polling,
        debounce,
        angle_snap,
        ripple,
        motion_sync,
        sleep,
        deep_sleep,
        apply,
        discard,
        dirty,
        tray,
        notify,
        threshold,
        hover_pan,
        resend,
        swatches,
        scene,
        provider,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_snap_and_battery_colors_follow_charge() {
        assert_eq!(parse_dpi("1234"), Some(1250));
        assert_eq!(parse_dpi("26,000"), Some(26_000));
        assert_eq!(parse_dpi("99999"), Some(DPI_MAX));
        assert_eq!(parse_dpi("0"), Some(DPI_MIN));
        assert_eq!(parse_dpi("fast"), None);
        assert_eq!(parse_hex("#48dfff"), Some(0x48dfff));
        assert_eq!(parse_hex("48DFFF"), Some(0x48dfff));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("+abcde"), None);
        assert_eq!(charge_class(80, 15), "good");
        assert_eq!(charge_class(50, 15), "mid");
        assert_eq!(charge_class(21, 15), "mid");
        assert_eq!(charge_class(20, 15), "low");
        assert_eq!(charge_class(30, 35), "low");
    }
}
