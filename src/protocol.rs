//! Wire format of the Attack Shark X3 configuration protocol.
//!
//! Every setting is a HID feature report, sent right after [`PREAMBLE`]. The mouse
//! cannot report its settings back, so whatever was last written is the truth.
//! Layouts follow asctl (github.com/yourchocomate/attacksharkx3) and x3ctl
//! (github.com/Elektrik1/x3ctl), both MIT; the acknowledgement status byte was
//! established on hardware for this project.

use serde::{Deserialize, Serialize};

pub const VENDOR_ID: u16 = 0x1d57;
pub const PID_RECEIVER: u16 = 0xfa60;
pub const PID_CABLE: u16 = 0xfa61;

pub const PREAMBLE: [u8; 10] = [0x0c, 0x0a, 0x01, 0xfe, 0x01, 0xfe, 0, 0, 0, 0];
pub const REPORT_PREAMBLE: u8 = 0x0c;
pub const REPORT_DPI: u8 = 0x04;
pub const REPORT_POWER: u8 = 0x05;
pub const REPORT_POLLING: u8 = 0x06;
pub const REPORT_BUTTONS: u8 = 0x08;

pub const DPI_STEP: u16 = 50;
pub const DPI_MIN: u16 = 50;
pub const DPI_MAX: u16 = 26_000;
pub const DPI_SLOTS: usize = 8;

pub const DEBOUNCE_MS_MIN: u8 = 4;
pub const DEBOUNCE_MS_MAX: u8 = 50;
pub const SLEEP_MIN_MINUTES: u8 = 1;
pub const SLEEP_MAX_MINUTES: u8 = 60;
pub const POLLING_RATES: [u16; 4] = [125, 250, 500, 1000];

/// Per-slot colours from the mouse's stock table. The X3 has no light to show
/// them, but the report carries them, so they stay fixed.
const SLOT_COLOURS: [[u8; 3]; DPI_SLOTS] = [
    [0, 0, 255],
    [0, 255, 255],
    [0, 255, 0],
    [255, 255, 0],
    [255, 0, 0],
    [128, 0, 128],
    [255, 165, 0],
    [255, 255, 255],
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dpi {
    /// Enabled stages in cycling order, 1..=8 of them.
    pub stages: Vec<u16>,
    /// Index into `stages` the mouse starts on.
    pub active: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sensor {
    pub lift_off_2mm: bool,
    pub ripple_control: bool,
    pub angle_snap: bool,
    pub motion_sync: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Power {
    /// Effective debounce; the wire counts 2 ms units, so only even values exist.
    pub debounce_ms: u8,
    pub sleep_minutes: u8,
    pub deep_sleep_minutes: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Polling {
    /// Reports per second, one of [`POLLING_RATES`].
    pub hz: u16,
}

/// What a button does. The discriminant is the wire code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Action {
    Left = 0x02,
    Right = 0x03,
    Middle = 0x04,
    Back = 0x05,
    Forward = 0x06,
    DoubleClick = 0x07,
    DpiCycle = 0x0d,
    DpiUp = 0x0e,
    DpiDown = 0x0f,
    PlayPause = 0x18,
    PreviousTrack = 0x16,
    NextTrack = 0x17,
    Mute = 0x1a,
    VolumeUp = 0x1b,
    VolumeDown = 0x1c,
    Disabled = 0x01,
}

impl Action {
    pub const ALL: [Self; 16] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::DoubleClick,
        Self::DpiCycle,
        Self::DpiUp,
        Self::DpiDown,
        Self::PlayPause,
        Self::PreviousTrack,
        Self::NextTrack,
        Self::Mute,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Disabled,
    ];
}

/// The report's entry each physical button drives, in [`Buttons::actions`]
/// order. The mode key (entry 4) and entries no button triggers keep the
/// vendor's values.
pub const BUTTON_ENTRIES: [usize; 6] = [0, 1, 2, 3, 6, 7];

/// The vendor's reset table: one action code per report entry.
const FACTORY_BUTTONS: [u8; 18] = [
    0x02, 0x03, 0x04, 0x0d, 0x3c, 0x0f, 0x06, 0x05, 0x3c, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
    0x0a, 0x09,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Buttons {
    pub left: Action,
    pub right: Action,
    pub middle: Action,
    pub dpi: Action,
    pub forward: Action,
    pub back: Action,
}

impl Default for Buttons {
    fn default() -> Self {
        Self {
            left: Action::Left,
            right: Action::Right,
            middle: Action::Middle,
            dpi: Action::DpiCycle,
            forward: Action::Forward,
            back: Action::Back,
        }
    }
}

impl Buttons {
    pub fn actions(&self) -> [Action; 6] {
        [
            self.left,
            self.right,
            self.middle,
            self.dpi,
            self.forward,
            self.back,
        ]
    }

    pub fn from_actions([left, right, middle, dpi, forward, back]: [Action; 6]) -> Self {
        Self {
            left,
            right,
            middle,
            dpi,
            forward,
            back,
        }
    }

    /// Without a left click there is no way to click back to a working mapping.
    pub fn has_left_click(&self) -> bool {
        self.actions().contains(&Action::Left)
    }
}

impl Default for Polling {
    fn default() -> Self {
        Self { hz: 1000 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidSetting {
    StageCount(usize),
    ActiveStage(usize),
    StageDpi(u16),
    Debounce(u8),
    Sleep(u8),
    PollingRate(u16),
    NoLeftClick,
}

impl std::fmt::Display for InvalidSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StageCount(n) => write!(f, "{n} DPI stages (allowed 1 to {DPI_SLOTS})"),
            Self::ActiveStage(i) => write!(f, "starting stage {} does not exist", i + 1),
            Self::StageDpi(d) => write!(
                f,
                "{d} DPI (allowed {DPI_MIN} to {DPI_MAX} in steps of {DPI_STEP})"
            ),
            Self::Debounce(ms) => write!(
                f,
                "{ms} ms debounce (allowed {DEBOUNCE_MS_MIN} to {DEBOUNCE_MS_MAX}, even values)"
            ),
            Self::Sleep(m) => write!(
                f,
                "{m} min sleep timer (allowed {SLEEP_MIN_MINUTES} to {SLEEP_MAX_MINUTES})"
            ),
            Self::PollingRate(hz) => write!(f, "{hz} Hz polling (allowed {POLLING_RATES:?})"),
            Self::NoLeftClick => write!(f, "keep at least one button on left click"),
        }
    }
}

impl std::error::Error for InvalidSetting {}

fn put_checksum(report: &mut [u8], start: usize, end: usize) {
    let sum = report[start..end]
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(b.into()));
    report[end..end + 2].copy_from_slice(&sum.to_be_bytes());
}

/// Report 0x04: the DPI table plus the sensor switches, always written together.
pub fn dpi_report(dpi: &Dpi, sensor: &Sensor) -> Result<[u8; 56], InvalidSetting> {
    if dpi.stages.is_empty() || dpi.stages.len() > DPI_SLOTS {
        return Err(InvalidSetting::StageCount(dpi.stages.len()));
    }
    if dpi.active >= dpi.stages.len() {
        return Err(InvalidSetting::ActiveStage(dpi.active));
    }
    if let Some(&bad) = dpi
        .stages
        .iter()
        .find(|&&d| !(DPI_MIN..=DPI_MAX).contains(&d) || d % DPI_STEP != 0)
    {
        return Err(InvalidSetting::StageDpi(bad));
    }

    let mut r = [0u8; 56];
    r[0] = REPORT_DPI;
    r[1] = 56;
    r[2] = 0x01; // profile; the vendor app always writes 1
    r[3] = sensor.lift_off_2mm.into();
    r[4] = sensor.ripple_control.into();
    r[6] = sensor.angle_snap.into();
    r[7] = sensor.motion_sync.into();
    for (i, &d) in dpi.stages.iter().enumerate() {
        let [lo, hi] = (d / DPI_STEP - 1).to_le_bytes();
        r[5] |= 1 << i;
        r[8 + i] = lo;
        r[16 + i] = hi;
    }
    r[24] = dpi.active as u8 + 1;
    for (i, c) in SLOT_COLOURS.iter().enumerate() {
        r[25 + i * 3..28 + i * 3].copy_from_slice(c);
    }
    r[49] = 0x01;
    put_checksum(&mut r, 3, 50);
    Ok(r)
}

/// Report 0x05: debounce and sleep timers, plus lighting fields the X3 ignores.
pub fn power_report(p: &Power) -> Result<[u8; 15], InvalidSetting> {
    if !(DEBOUNCE_MS_MIN..=DEBOUNCE_MS_MAX).contains(&p.debounce_ms)
        || !p.debounce_ms.is_multiple_of(2)
    {
        return Err(InvalidSetting::Debounce(p.debounce_ms));
    }
    for m in [p.sleep_minutes, p.deep_sleep_minutes] {
        if !(SLEEP_MIN_MINUTES..=SLEEP_MAX_MINUTES).contains(&m) {
            return Err(InvalidSetting::Sleep(m));
        }
    }
    const LIGHT_SPEED: u8 = 4;
    const LIGHT_BRIGHTNESS: u8 = 8;
    let deep = p.deep_sleep_minutes;

    let mut r = [0u8; 15];
    r[0] = REPORT_POWER;
    r[1] = 15;
    r[2] = 0x01;
    r[3] = 0; // lighting mode off
    // The deep-sleep minutes are split across two nibbles shared with lighting.
    r[4] = (deep & 0xf0) | (9 - LIGHT_SPEED);
    r[5] = ((deep & 0x0f) << 4) | LIGHT_BRIGHTNESS;
    r[6..9].copy_from_slice(&[255, 0, 0]);
    r[9] = p.sleep_minutes;
    r[10] = p.debounce_ms / 2;
    put_checksum(&mut r, 3, 11);
    Ok(r)
}

/// Report 0x06: the polling rate as a divider of 1000 Hz, followed by its
/// one's complement in place of a checksum.
pub fn polling_report(p: &Polling) -> Result<[u8; 9], InvalidSetting> {
    if !POLLING_RATES.contains(&p.hz) {
        return Err(InvalidSetting::PollingRate(p.hz));
    }
    let divider = (1000 / p.hz) as u8;
    Ok([REPORT_POLLING, 9, 0x01, divider, !divider, 0, 0, 0, 0])
}

/// Report 0x08: 18 entries of (action, modifier, key) and a checksum.
pub fn buttons_report(b: &Buttons) -> Result<[u8; 59], InvalidSetting> {
    if !b.has_left_click() {
        return Err(InvalidSetting::NoLeftClick);
    }
    let mut r = [0u8; 59];
    r[0] = REPORT_BUTTONS;
    r[1] = 59;
    r[2] = 0x01;
    for (i, code) in FACTORY_BUTTONS.into_iter().enumerate() {
        r[3 + i * 3] = code;
    }
    for (entry, action) in BUTTON_ENTRIES.into_iter().zip(b.actions()) {
        r[3 + entry * 3] = action as u8;
    }
    put_checksum(&mut r, 3, 57);
    Ok(r)
}

/// Whether `report` is a complete report as this module builds them, with a
/// valid checksum. Guards replaying bytes read back from disk.
pub fn is_well_formed(report: &[u8]) -> bool {
    let (len, end) = match report.first() {
        Some(&REPORT_DPI) => (56, 50),
        Some(&REPORT_POWER) => (15, 11),
        Some(&REPORT_BUTTONS) => (59, 57),
        Some(&REPORT_POLLING) => {
            return report.len() == 9
                && report[..3] == [REPORT_POLLING, 9, 0x01]
                && POLLING_RATES
                    .iter()
                    .any(|&hz| (1000 / hz) as u8 == report[3])
                && report[4] == !report[3]
                && report[5..].iter().all(|&b| b == 0);
        }
        _ => return false,
    };
    if report.len() != len {
        return false;
    }
    let sum = report[3..end]
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(b.into()));
    report[end..end + 2] == sum.to_be_bytes()
}

/// The settings one report carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settings {
    Dpi(Dpi, Sensor),
    Power(Power),
    Polling(Polling),
    Buttons(Buttons),
}

/// Reads back the settings in a report this module built. Anything that would
/// not encode to exactly the same bytes is refused.
pub fn decode(r: &[u8]) -> Option<Settings> {
    if !is_well_formed(r) {
        return None;
    }
    let settings = match r[0] {
        REPORT_DPI => {
            let stages = (0..DPI_SLOTS)
                .filter(|i| r[5] & (1 << i) != 0)
                .map(|i| {
                    u16::from_le_bytes([r[8 + i], r[16 + i]])
                        .checked_add(1)?
                        .checked_mul(DPI_STEP)
                })
                .collect::<Option<Vec<u16>>>()?;
            let dpi = Dpi {
                stages,
                active: usize::from(r[24].checked_sub(1)?),
            };
            let sensor = Sensor {
                lift_off_2mm: r[3] != 0,
                ripple_control: r[4] != 0,
                angle_snap: r[6] != 0,
                motion_sync: r[7] != 0,
            };
            let same = dpi_report(&dpi, &sensor).ok()?[..] == *r;
            same.then_some(Settings::Dpi(dpi, sensor))?
        }
        REPORT_POWER => {
            let power = Power {
                debounce_ms: r[10].checked_mul(2)?,
                sleep_minutes: r[9],
                deep_sleep_minutes: (r[4] & 0xf0) | (r[5] >> 4),
            };
            let same = power_report(&power).ok()?[..] == *r;
            same.then_some(Settings::Power(power))?
        }
        REPORT_POLLING => Settings::Polling(Polling {
            hz: 1000 / u16::from(r[3]),
        }),
        REPORT_BUTTONS => {
            let mut actions = [Action::Disabled; 6];
            for (a, entry) in actions.iter_mut().zip(BUTTON_ENTRIES) {
                let code = r[3 + entry * 3];
                *a = Action::ALL.into_iter().find(|&a| a as u8 == code)?;
            }
            let buttons = Buttons::from_actions(actions);
            let same = buttons_report(&buttons).ok()?[..] == *r;
            same.then_some(Settings::Buttons(buttons))?
        }
        _ => return None,
    };
    Some(settings)
}

/// Unsolicited input report 0x03 from the config interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The mouse accepted (`status == 0`) or rejected a feature report.
    Ack {
        report: u8,
        status: u8,
    },
    /// 1-based DPI stage the mouse switched to.
    DpiStage(u8),
    Battery {
        percent: u8,
        awake: bool,
    },
    Other {
        code: u16,
        value: u16,
    },
}

pub fn parse_event(data: &[u8]) -> Option<Event> {
    if data.len() < 5 || data[0] != 0x03 {
        return None;
    }
    let code = u16::from_le_bytes([data[1], data[2]]);
    let value = u16::from_le_bytes([data[3], data[4]]);
    let battery = |level: u8, awake| {
        (1..=10).contains(&level).then_some(Event::Battery {
            percent: level * 10,
            awake,
        })
    };
    let event = match code {
        0x5010 => Event::Ack {
            report: data[4],
            status: data[3],
        },
        0x1000 => Event::DpiStage(data[3]),
        // The low byte is zero while the mouse sleeps.
        0x4010 => battery(data[4], data[3] != 0).unwrap_or(Event::Other { code, value }),
        0x6000 => battery(data[3], true).unwrap_or(Event::Other { code, value }),
        _ => Event::Other { code, value },
    };
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MY_DPI: [u8; 56] = [
        0x04, 0x38, 0x01, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x07, 0x0f, 0x17, 0x1f, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0xff, 0x00, 0xff,
        0xff, 0x00, 0xff, 0x00, 0xff, 0xff, 0x00, 0xff, 0x00, 0x00, 0x80, 0x00, 0x80, 0xff, 0xa5,
        0x00, 0xff, 0xff, 0xff, 0x01, 0x0c, 0xf8, 0x00, 0x00, 0x00, 0x00,
    ];
    const MY_POWER: [u8; 15] = [
        0x05, 0x0f, 0x01, 0x00, 0x05, 0xa8, 0xff, 0x00, 0x00, 0x0a, 0x02, 0x01, 0xb8, 0x00, 0x00,
    ];

    /// x3ctl's `build_button_report` for its factory table, and for that table
    /// with right and middle swapped, DPI up, play/pause forward, volume down back.
    const X3CTL_FACTORY_BUTTONS: [u8; 59] = [
        0x08, 0x3b, 0x01, 0x02, 0x00, 0x00, 0x03, 0x00, 0x00, 0x04, 0x00, 0x00, 0x0d, 0x00, 0x00,
        0x3c, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x06, 0x00, 0x00, 0x05, 0x00, 0x00, 0x3c, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x0a, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0xc2,
    ];
    const X3CTL_REMAPPED_BUTTONS: [u8; 59] = [
        0x08, 0x3b, 0x01, 0x02, 0x00, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0x00, 0x0e, 0x00, 0x00,
        0x3c, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x18, 0x00, 0x00, 0x1c, 0x00, 0x00, 0x3c, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x0a, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0xec,
    ];

    fn remapped() -> Buttons {
        Buttons {
            right: Action::Middle,
            middle: Action::Right,
            dpi: Action::DpiUp,
            forward: Action::PlayPause,
            back: Action::VolumeDown,
            ..Buttons::default()
        }
    }

    fn checksum_ok(r: &[u8], start: usize, end: usize) -> bool {
        let sum: u16 = r[start..end].iter().map(|&b| u16::from(b)).sum();
        r[end..end + 2] == sum.to_be_bytes()
    }

    fn wire(r: &[u8; 56], i: usize) -> u16 {
        u16::from_le_bytes([r[8 + i], r[16 + i]])
    }

    #[test]
    fn dpi_report_matches_bytes_the_mouse_accepted() {
        let dpi = Dpi {
            stages: vec![400, 800, 1200, 1600],
            active: 1,
        };
        assert_eq!(dpi_report(&dpi, &Sensor::default()).unwrap(), MY_DPI);
    }

    #[test]
    fn power_report_matches_bytes_the_mouse_accepted() {
        let p = Power {
            debounce_ms: 4,
            sleep_minutes: 10,
            deep_sleep_minutes: 10,
        };
        assert_eq!(power_report(&p).unwrap(), MY_POWER);
    }

    #[test]
    fn buttons_report_matches_x3ctl_layout() {
        assert_eq!(
            buttons_report(&Buttons::default()).unwrap(),
            X3CTL_FACTORY_BUTTONS
        );
        assert_eq!(buttons_report(&remapped()).unwrap(), X3CTL_REMAPPED_BUTTONS);
    }

    #[test]
    fn dpi_encoding_matches_vendor_reset_table() {
        let dpi = Dpi {
            stages: vec![800, 1600, 2400, 3200, 5000, 26_000],
            active: 1,
        };
        let r = dpi_report(&dpi, &Sensor::default()).unwrap();
        let wires: Vec<u16> = (0..8).map(|i| wire(&r, i)).collect();
        assert_eq!(wires, [15, 31, 47, 63, 99, 519, 0, 0]);
        assert_eq!(r[5], 0b11_1111);
        assert_eq!(r[24], 2);
        assert!(checksum_ok(&r, 3, 50));
    }

    #[test]
    fn eight_stages_at_the_dpi_limits_fill_every_slot() {
        let dpi = Dpi {
            stages: vec![50, 26_000, 50, 26_000, 50, 26_000, 50, 26_000],
            active: 7,
        };
        let r = dpi_report(&dpi, &Sensor::default()).unwrap();
        assert_eq!(r[5], 0xff);
        assert_eq!((wire(&r, 0), wire(&r, 7)), (0, 519));
        assert_eq!(r[24], 8);
        assert!(checksum_ok(&r, 3, 50));
    }

    #[test]
    fn sensor_switches_land_in_their_bytes() {
        let dpi = Dpi {
            stages: vec![800],
            active: 0,
        };
        let s = Sensor {
            lift_off_2mm: true,
            ripple_control: false,
            angle_snap: true,
            motion_sync: true,
        };
        let r = dpi_report(&dpi, &s).unwrap();
        assert_eq!((r[3], r[4], r[6], r[7]), (1, 0, 1, 1));
        assert!(checksum_ok(&r, 3, 50));
    }

    #[test]
    fn deep_sleep_round_trips_through_split_nibbles() {
        for deep in [1, 10, 15, 16, 60] {
            let r = power_report(&Power {
                debounce_ms: 50,
                sleep_minutes: 60,
                deep_sleep_minutes: deep,
            })
            .unwrap();
            assert_eq!((r[4] & 0xf0) | (r[5] >> 4), deep);
            assert_eq!(r[10], 25);
            assert!(checksum_ok(&r, 3, 11));
        }
    }

    #[test]
    fn reports_decode_to_the_settings_they_carry() {
        let dpi = Dpi {
            stages: vec![DPI_MIN, 800, 12_350, DPI_MAX],
            active: 2,
        };
        let sensor = Sensor {
            lift_off_2mm: true,
            ripple_control: false,
            angle_snap: true,
            motion_sync: true,
        };
        let power = Power {
            debounce_ms: 12,
            sleep_minutes: 3,
            deep_sleep_minutes: 47,
        };
        let r = dpi_report(&dpi, &sensor).unwrap();
        assert_eq!(decode(&r), Some(Settings::Dpi(dpi, sensor)));
        let r = power_report(&power).unwrap();
        assert_eq!(decode(&r), Some(Settings::Power(power)));
        for hz in POLLING_RATES {
            let r = polling_report(&Polling { hz }).unwrap();
            assert_eq!(decode(&r), Some(Settings::Polling(Polling { hz })));
        }
        for a in Action::ALL.into_iter().filter(|&a| a != Action::Left) {
            let b = Buttons {
                right: Action::Left,
                left: a,
                back: a,
                ..remapped()
            };
            let r = buttons_report(&b).unwrap();
            assert_eq!(decode(&r), Some(Settings::Buttons(b)));
        }

        // Valid checksums, but a mode key moved off its vendor action and an unknown code.
        for (entry, code) in [(4, 0x02), (6, 0x11)] {
            let mut r = X3CTL_REMAPPED_BUTTONS;
            r[3 + entry * 3] = code;
            put_checksum(&mut r, 3, 57);
            assert!(is_well_formed(&r));
            assert_eq!(decode(&r), None);
        }

        // A checksum-valid report no settings encode to, here starting on a missing stage.
        let mut r = dpi_report(&Dpi::default(), &Sensor::default()).unwrap();
        r[24] = 8;
        put_checksum(&mut r, 3, 50);
        assert!(is_well_formed(&r));
        assert_eq!(decode(&r), None);
    }

    #[test]
    fn only_complete_reports_with_valid_checksums_are_well_formed() {
        assert!(is_well_formed(&MY_DPI));
        assert!(is_well_formed(&MY_POWER));
        assert!(is_well_formed(&X3CTL_REMAPPED_BUTTONS));
        assert!(!is_well_formed(&X3CTL_REMAPPED_BUTTONS[..57]));
        assert!(!is_well_formed(&[]));
        assert!(!is_well_formed(&MY_DPI[..52]));
        let mut bad = MY_POWER;
        bad[12] ^= 1;
        assert!(!is_well_formed(&bad));
        assert!(!is_well_formed(&PREAMBLE));

        for hz in POLLING_RATES {
            assert!(is_well_formed(&polling_report(&Polling { hz }).unwrap()));
        }
        let mut bad = polling_report(&Polling::default()).unwrap();
        bad[4] = 0;
        assert!(!is_well_formed(&bad));
        assert!(!is_well_formed(&[REPORT_POLLING, 9, 1, 3, !3, 0, 0, 0, 0]));
    }

    #[test]
    fn out_of_range_settings_are_refused() {
        let s = Sensor::default();
        let dpi = |stages: Vec<u16>, active| dpi_report(&Dpi { stages, active }, &s);
        assert_eq!(dpi(vec![], 0), Err(InvalidSetting::StageCount(0)));
        assert_eq!(dpi(vec![800; 9], 0), Err(InvalidSetting::StageCount(9)));
        assert_eq!(dpi(vec![800], 1), Err(InvalidSetting::ActiveStage(1)));
        assert_eq!(dpi(vec![825], 0), Err(InvalidSetting::StageDpi(825)));
        assert_eq!(dpi(vec![0], 0), Err(InvalidSetting::StageDpi(0)));
        assert_eq!(dpi(vec![26_050], 0), Err(InvalidSetting::StageDpi(26_050)));

        let power = |debounce_ms, sleep_minutes| {
            power_report(&Power {
                debounce_ms,
                sleep_minutes,
                deep_sleep_minutes: 10,
            })
        };
        assert_eq!(power(2, 10), Err(InvalidSetting::Debounce(2)));
        assert_eq!(power(5, 10), Err(InvalidSetting::Debounce(5)));
        assert_eq!(power(52, 10), Err(InvalidSetting::Debounce(52)));
        assert_eq!(power(4, 0), Err(InvalidSetting::Sleep(0)));
        assert_eq!(power(4, 61), Err(InvalidSetting::Sleep(61)));

        for hz in [0, 100, 2000] {
            assert_eq!(
                polling_report(&Polling { hz }),
                Err(InvalidSetting::PollingRate(hz))
            );
        }

        let no_left = Buttons {
            left: Action::Right,
            ..remapped()
        };
        assert_eq!(buttons_report(&no_left), Err(InvalidSetting::NoLeftClick));
    }

    #[test]
    fn polling_report_carries_the_divider_and_its_complement() {
        let report = |hz| polling_report(&Polling { hz }).unwrap();
        assert_eq!(report(1000), [0x06, 0x09, 0x01, 0x01, 0xfe, 0, 0, 0, 0]);
        assert_eq!(report(500)[3..5], [0x02, 0xfd]);
        assert_eq!(report(250)[3..5], [0x04, 0xfb]);
        assert_eq!(report(125)[3..5], [0x08, 0xf7]);
    }

    #[test]
    fn events_parse_from_captured_frames() {
        assert_eq!(
            parse_event(&[0x03, 0x10, 0x50, 0x00, 0x04]),
            Some(Event::Ack {
                report: 4,
                status: 0
            })
        );
        assert_eq!(
            parse_event(&[0x03, 0x10, 0x50, 0x01, 0x05]),
            Some(Event::Ack {
                report: 5,
                status: 1
            })
        );
        assert_eq!(
            parse_event(&[0x03, 0x00, 0x10, 0x02, 0x00]),
            Some(Event::DpiStage(2))
        );
        assert_eq!(
            parse_event(&[0x03, 0x10, 0x40, 0x01, 0x05]),
            Some(Event::Battery {
                percent: 50,
                awake: true
            })
        );
        assert_eq!(
            parse_event(&[0x03, 0x10, 0x40, 0x00, 0x07]),
            Some(Event::Battery {
                percent: 70,
                awake: false
            })
        );
        assert_eq!(
            parse_event(&[0x03, 0x00, 0x60, 0x0a, 0x00]),
            Some(Event::Battery {
                percent: 100,
                awake: true
            })
        );
        assert_eq!(
            parse_event(&[0x03, 0x10, 0x40, 0x01, 0x0b]),
            Some(Event::Other {
                code: 0x4010,
                value: 0x0b01
            })
        );
        assert_eq!(parse_event(&[0x01, 0, 0, 0, 0]), None);
        assert_eq!(parse_event(&[0x03, 0x10]), None);
    }
}
