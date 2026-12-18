//! Settings the app last applied (the mouse cannot be read back), app preferences,
//! and remembered state such as the last battery reading.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::protocol::{
    self, Buttons, DEBOUNCE_MS_MAX, DEBOUNCE_MS_MIN, DPI_MAX, DPI_MIN, DPI_SLOTS, DPI_STEP, Dpi,
    POLLING_RATES, Polling, Power, REPORT_BUTTONS, REPORT_DPI, REPORT_POLLING, REPORT_POWER,
    SLEEP_MAX_MINUTES, SLEEP_MIN_MINUTES, Sensor, Settings,
};

/// Default color of each DPI stage, shown on the preview's sensor light.
pub const STAGE_COLORS: [u32; DPI_SLOTS] = [
    0x5385ff, 0x30e5ff, 0x53ea82, 0xffe95a, 0xff515e, 0xc666ff, 0xffa538, 0xffffff,
];

pub const LOW_BATTERY_PERCENT_MIN: u8 = 5;
pub const LOW_BATTERY_PERCENT_MAX: u8 = 95;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub dpi: Dpi,
    pub sensor: Sensor,
    pub power: Power,
    pub polling: Polling,
    pub buttons: Buttons,
    pub app: App,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    pub accent: Accent,
    pub tray: bool,
    pub low_battery_notify: bool,
    pub low_battery_percent: u8,
    /// The preview turns toward the section under the pointer.
    pub hover_pan: bool,
    /// `0xRRGGBB` per stage position; they stay in the app (the X3 has no light).
    pub stage_colors: [u32; DPI_SLOTS],
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub battery_percent: Option<u8>,
    /// Unix seconds of the last battery reading.
    pub battery_at: Option<u64>,
    /// Exact reports sent but not yet acknowledged by the mouse, replayed as-is
    /// on the next start.
    pub pending_dpi: Option<Vec<u8>>,
    pub pending_power: Option<Vec<u8>>,
    pub pending_polling: Option<Vec<u8>>,
    pub pending_buttons: Option<Vec<u8>>,
    /// The low-battery notification already fired for the current drop.
    pub low_alert_fired: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Purple,
    Cyan,
    Coral,
    Emerald,
    Amber,
    Ice,
}

impl Config {
    /// Copies from `from` the settings that report `report` carries (the DPI
    /// report also carries the sensor switches). Returns false for other ids.
    pub fn restore_section(&mut self, from: &Config, report: u8) -> bool {
        match report {
            REPORT_DPI => {
                self.dpi = from.dpi.clone();
                self.sensor = from.sensor;
            }
            REPORT_POWER => self.power = from.power,
            REPORT_POLLING => self.polling = from.polling,
            REPORT_BUTTONS => self.buttons = from.buttons,
            _ => return false,
        }
        true
    }

    /// Overwrites the settings `report` carries with its contents. Returns
    /// whether the report could be read.
    pub fn apply_report(&mut self, report: &[u8]) -> bool {
        match protocol::decode(report) {
            Some(Settings::Dpi(dpi, sensor)) => {
                self.dpi = dpi;
                self.sensor = sensor;
            }
            Some(Settings::Power(power)) => self.power = power,
            Some(Settings::Polling(polling)) => self.polling = polling,
            Some(Settings::Buttons(buttons)) => self.buttons = buttons,
            None => return false,
        }
        true
    }

    /// Brings a hand-edited or outdated file back within what the mouse and the
    /// UI accept, so every report built from it is valid. Returns whether the DPI
    /// stages were reordered, which leaves the mouse cycling the old order.
    pub fn sanitize(&mut self) -> bool {
        if self.dpi.stages.is_empty() || self.dpi.stages.len() > DPI_SLOTS {
            self.dpi = Dpi::default();
        }
        for d in &mut self.dpi.stages {
            let clamped = (*d).clamp(DPI_MIN, DPI_MAX);
            *d = (clamped + DPI_STEP / 2) / DPI_STEP * DPI_STEP;
        }
        self.dpi.active = self.dpi.active.min(self.dpi.stages.len() - 1);
        let reordered = self.dpi.sort();

        let p = &mut self.power;
        // The mouse stores debounce in 2 ms units; round down like the UI does.
        p.debounce_ms = p.debounce_ms.clamp(DEBOUNCE_MS_MIN, DEBOUNCE_MS_MAX) & !1;
        for m in [&mut p.sleep_minutes, &mut p.deep_sleep_minutes] {
            *m = (*m).clamp(SLEEP_MIN_MINUTES, SLEEP_MAX_MINUTES);
        }

        if !POLLING_RATES.contains(&self.polling.hz) {
            self.polling = Polling::default();
        }
        if !self.buttons.has_left_click() {
            self.buttons = Buttons::default();
        }

        let app = &mut self.app;
        app.low_battery_percent = app
            .low_battery_percent
            .clamp(LOW_BATTERY_PERCENT_MIN, LOW_BATTERY_PERCENT_MAX);
        for c in &mut app.stage_colors {
            *c &= 0xff_ffff;
        }
        reordered
    }
}

impl Dpi {
    /// Orders the stages from lowest to highest, keeping `active` on the same
    /// stage. Returns whether anything moved.
    pub fn sort(&mut self) -> bool {
        if self.stages.is_sorted() {
            return false;
        }
        let mut order: Vec<usize> = (0..self.stages.len()).collect();
        order.sort_by_key(|&i| self.stages[i]);
        self.active = order.iter().position(|&i| i == self.active).unwrap_or(0);
        self.stages = order.iter().map(|&i| self.stages[i]).collect();
        true
    }
}

impl Default for App {
    fn default() -> Self {
        Self {
            accent: Accent::default(),
            tray: false,
            low_battery_notify: true,
            low_battery_percent: 15,
            hover_pan: true,
            stage_colors: STAGE_COLORS,
        }
    }
}

impl Default for Dpi {
    fn default() -> Self {
        Self {
            stages: vec![400, 800, 1000, 1200, 1600],
            active: 1,
        }
    }
}

impl Default for Power {
    fn default() -> Self {
        Self {
            debounce_ms: 4,
            sleep_minutes: 10,
            deep_sleep_minutes: 10,
        }
    }
}

fn base_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback)
        })
        .join("x3")
}

pub fn config_path() -> PathBuf {
    base_dir("XDG_CONFIG_HOME", ".config").join("config.toml")
}

pub fn state_path() -> PathBuf {
    base_dir("XDG_STATE_HOME", ".local/state").join("state.toml")
}

/// A missing file gives the defaults; an unreadable one is an error so it is
/// never silently replaced.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {e}", path.display()),
            )
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    use std::io::Write as _;

    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    // Without these syncs a power loss can leave an empty file, which would load as defaults.
    file.sync_all()?;
    fs::rename(tmp, path)?;
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_config_loads_back_identically() {
        let path = std::env::temp_dir().join(format!("x3-config-{}.toml", std::process::id()));
        let mut c = Config::default();
        c.dpi.stages = vec![800, 26_000];
        c.sensor.motion_sync = true;
        c.power.debounce_ms = 12;
        c.polling.hz = 500;
        c.app.tray = true;
        c.app.accent = Accent::Cyan;
        c.app.hover_pan = false;
        c.app.stage_colors[2] = 0x123456;
        c.buttons.forward = protocol::Action::VolumeUp;
        save(&path, &c).unwrap();
        let back: Config = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn pending_reports_survive_a_restart_byte_for_byte() {
        let path = std::env::temp_dir().join(format!("x3-state-{}.toml", std::process::id()));
        let st = State {
            battery_percent: Some(70),
            battery_at: Some(1_797_000_000),
            pending_dpi: Some(vec![0x04, 0x38, 0x01, 0xff]),
            pending_power: None,
            pending_polling: Some(vec![0x06, 0x09, 0x01, 0x02, 0xfd, 0, 0, 0, 0]),
            pending_buttons: Some(vec![0x08, 0x3b, 0x01, 0x02]),
            low_alert_fired: true,
        };
        save(&path, &st).unwrap();
        let back: State = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(back, st);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let c: Config = toml::from_str("[power]\ndebounce_ms = 8\n").unwrap();
        assert_eq!(c.power.debounce_ms, 8);
        assert_eq!(c.power.sleep_minutes, 10);
        assert_eq!(c.dpi, Dpi::default());
        assert_eq!(c.polling.hz, 1000);
        assert_eq!(c.app, App::default());
        assert_eq!(c.buttons, Buttons::default());
        // Files from before the stage editor still carry the fine-tune step.
        let old: Config = toml::from_str("[app]\ntray = true\ndpi_step = 100").unwrap();
        assert!(old.app.tray);
        assert_eq!(old.app.accent, Accent::Purple);
        assert!(old.app.hover_pan);
        assert_eq!(old.app.stage_colors, STAGE_COLORS);
    }

    #[test]
    fn sanitize_keeps_valid_values_and_repairs_the_rest() {
        let edge = toml::from_str::<Config>(
            "[dpi]\nstages = [50, 50, 50, 50, 26000, 26000, 26000, 26000]\nactive = 7\n\
             [power]\ndebounce_ms = 50\nsleep_minutes = 1\ndeep_sleep_minutes = 60\n\
             [polling]\nhz = 125\n[app]\nlow_battery_percent = 95\n\
             [buttons]\nleft = \"disabled\"\nback = \"left\"\n",
        )
        .unwrap();
        let cases: &[(&str, Option<&str>)] = &[
            ("", None),
            (
                "[app]\nlow_battery_percent = 5\nstage_colors = [0, 1, 2, 3, 4, 5, 6, 0xffffff]",
                None,
            ),
            (
                "[dpi]\nstages = [825, 0, 26049, 65535]\nactive = 3",
                Some("[dpi]\nstages = [50, 850, 26000, 26000]\nactive = 3"),
            ),
            (
                "[dpi]\nstages = [400, 1200, 800, 1000]\nactive = 2",
                Some("[dpi]\nstages = [400, 800, 1000, 1200]\nactive = 1"),
            ),
            (
                "[dpi]\nstages = [800, 400, 800]\nactive = 2",
                Some("[dpi]\nstages = [400, 800, 800]\nactive = 2"),
            ),
            ("[dpi]\nstages = []\nactive = 4", Some("")),
            (
                "[dpi]\nstages = [800, 800, 800, 800, 800, 800, 800, 800, 800]",
                Some(""),
            ),
            (
                "[dpi]\nstages = [800]\nactive = 9",
                Some("[dpi]\nstages = [800]\nactive = 0"),
            ),
            (
                "[power]\ndebounce_ms = 5\nsleep_minutes = 0\ndeep_sleep_minutes = 61",
                Some("[power]\ndebounce_ms = 4\nsleep_minutes = 1\ndeep_sleep_minutes = 60"),
            ),
            ("[power]\ndebounce_ms = 0", Some("")),
            (
                "[power]\ndebounce_ms = 255\nsleep_minutes = 255",
                Some("[power]\ndebounce_ms = 50\nsleep_minutes = 60"),
            ),
            (
                "[power]\ndebounce_ms = 13",
                Some("[power]\ndebounce_ms = 12"),
            ),
            ("[polling]\nhz = 333", Some("")),
            (
                "[app]\nlow_battery_percent = 200",
                Some("[app]\nlow_battery_percent = 95"),
            ),
            (
                "[app]\nlow_battery_percent = 0",
                Some("[app]\nlow_battery_percent = 5"),
            ),
            (
                "[app]\nstage_colors = [0xff123456, 0, 0, 0, 0, 0, 0, 0]",
                Some("[app]\nstage_colors = [0x123456, 0, 0, 0, 0, 0, 0, 0]"),
            ),
            (
                "[buttons]\nleft = \"right\"\nright = \"double_click\"",
                Some(""),
            ),
        ];
        let parse = |s: &str| toml::from_str::<Config>(s).unwrap();
        let mut configs: Vec<(Config, Config)> = cases
            .iter()
            .map(|&(input, want)| (parse(input), parse(want.unwrap_or(input))))
            .collect();
        configs.push((edge.clone(), edge));
        for (input, want) in configs {
            let mut c = input.clone();
            let reordered = c.sanitize();
            assert_eq!(c, want, "from {input:?}");
            assert!(!c.sanitize(), "sorted twice from {input:?}");
            assert_eq!(
                reordered,
                input.dpi.stages.len() == want.dpi.stages.len() && !input.dpi.stages.is_sorted(),
                "from {input:?}"
            );
            crate::protocol::dpi_report(&c.dpi, &c.sensor).unwrap();
            crate::protocol::power_report(&c.power).unwrap();
            crate::protocol::polling_report(&c.polling).unwrap();
            crate::protocol::buttons_report(&c.buttons).unwrap();
        }
    }

    #[test]
    fn restore_section_copies_only_that_reports_settings() {
        let mut accepted = Config::default();
        accepted.dpi.stages = vec![800];
        accepted.sensor.angle_snap = true;
        accepted.power.debounce_ms = 8;
        accepted.polling.hz = 500;
        accepted.buttons.back = protocol::Action::Mute;
        accepted.app.tray = true;
        let current = Config::default();
        let cases = [
            (
                REPORT_DPI,
                Some(Config {
                    dpi: accepted.dpi.clone(),
                    sensor: accepted.sensor,
                    ..current.clone()
                }),
            ),
            (
                REPORT_POWER,
                Some(Config {
                    power: accepted.power,
                    ..current.clone()
                }),
            ),
            (
                REPORT_POLLING,
                Some(Config {
                    polling: accepted.polling,
                    ..current.clone()
                }),
            ),
            (
                REPORT_BUTTONS,
                Some(Config {
                    buttons: accepted.buttons,
                    ..current.clone()
                }),
            ),
            (0x07, None),
        ];
        for (report, want) in cases {
            let mut c = current.clone();
            assert_eq!(c.restore_section(&accepted, report), want.is_some());
            assert_eq!(
                c,
                want.unwrap_or_else(|| current.clone()),
                "report {report:#04x}"
            );
        }
    }

    #[test]
    fn corrupt_file_is_an_error_not_defaults() {
        let path = std::env::temp_dir().join(format!("x3-bad-{}.toml", std::process::id()));
        fs::write(&path, "[dpi\nstages = ").unwrap();
        let r: io::Result<Config> = load(&path);
        fs::remove_file(&path).unwrap();
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
