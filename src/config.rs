//! Settings the app last applied (the mouse cannot be read back), app preferences,
//! and remembered state such as the last battery reading.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::protocol::{DPI_SLOTS, Dpi, Polling, Power, Sensor};

/// Default color of each DPI stage, shown on the preview's sensor light.
pub const STAGE_COLORS: [u32; DPI_SLOTS] = [
    0x5385ff, 0x30e5ff, 0x53ea82, 0xffe95a, 0xff515e, 0xc666ff, 0xffa538, 0xffffff,
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub dpi: Dpi,
    pub sensor: Sensor,
    pub power: Power,
    pub polling: Polling,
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
    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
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
        // Files from before the stage editor still carry the fine-tune step.
        let old: Config = toml::from_str("[app]\ntray = true\ndpi_step = 100").unwrap();
        assert!(old.app.tray);
        assert_eq!(old.app.accent, Accent::Purple);
        assert!(old.app.hover_pan);
        assert_eq!(old.app.stage_colors, STAGE_COLORS);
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
