use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub percent: i32,
    pub charging: bool,
    pub full: bool,
    pub online: bool,
    pub muted: bool,
}

impl Default for Component {
    fn default() -> Self {
        Self {
            name: String::new(),
            percent: 0,
            charging: false,
            full: false,
            online: true,
            muted: false,
        }
    }
}
fn zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub key: String,
    pub name: String,
    pub via: String,
    pub kind: String,
    pub percent: i32,
    pub level: String,
    pub detail: String,
    pub charging: bool,
    pub asleep: bool,
    /// Unix seconds of a reused reading. A radio link can be active even if
    /// the device has not sent a new battery sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_at: Option<i64>,
    pub connected: bool,
    pub millivolts: i32,
    pub grace_sec: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batteries: Vec<Component>,
    #[serde(default, skip_serializing_if = "zero")]
    pub design_mwh: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub full_mwh: u32,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            key: String::new(),
            name: String::new(),
            via: String::new(),
            kind: "other".into(),
            percent: -1,
            level: String::new(),
            detail: String::new(),
            charging: false,
            asleep: false,
            cached_at: None,
            connected: true,
            millivolts: 0,
            grace_sec: 0,
            batteries: Vec::new(),
            design_mwh: 0,
            full_mwh: 0,
        }
    }
}
pub mod ai;
pub mod alerts;
pub mod assist;
pub mod hid;
pub mod history;
pub mod update;
pub mod windows_devices;

pub mod monitor;

impl Device {
    pub fn live(&self) -> bool {
        self.connected
            && !self.asleep
            && self.cached_at.is_none()
            && (0..=100).contains(&self.percent)
    }

    /// Reported full charge capacity relative to design, not an estimate from discharge speed.
    pub fn health(&self) -> Option<u32> {
        (self.design_mwh > 0 && self.full_mwh > 0).then(|| {
            let design = u64::from(self.design_mwh);
            ((u64::from(self.full_mwh) * 100) / design).min(150) as u32
        })
    }

    pub fn display_level(&self) -> String {
        if !self.connected {
            return "×".into();
        }
        let value = if !self.level.is_empty() {
            self.level.clone()
        } else if (0..=100).contains(&self.percent) {
            format!("{}%", self.percent)
        } else {
            "—".into()
        };
        if self.asleep || self.cached_at.is_some() {
            format!("~{value}")
        } else if self.charging && self.percent == 100 {
            format!("✓ {value}")
        } else if self.charging {
            format!("⚡ {value}")
        } else {
            value
        }
    }

    pub fn glyph(&self) -> &'static str {
        match self.kind.as_str() {
            "mouse" => "🖱",
            "keyboard" => "⌨",
            "headset" => "🎧",
            "gamepad" => "🎮",
            "phone" => "📱",
            "speaker" => "🔊",
            "microphone" => "🎙",
            _ => "🔋",
        }
    }
}

pub fn demo() -> Vec<Device> {
    [
        ("mouse", "VGN F2 Master", "2.4 GHz", 86, false),
        ("headset", "Studio Wireless", "Bluetooth", 58, true),
        ("keyboard", "Keychron K8 Max", "Bluetooth LE", 18, false),
        ("gamepad", "DualSense", "USB", 100, true),
    ]
    .into_iter()
    .map(|(kind, name, via, percent, charging)| Device {
        key: format!("demo:{kind}"),
        name: name.into(),
        kind: kind.into(),
        via: via.into(),
        percent,
        charging,
        batteries: if kind == "headset" {
            [("L", 58, true), ("R", 69, true), ("Case", 94, false)]
                .into_iter()
                .map(|(name, percent, charging)| Component {
                    name: name.into(),
                    percent,
                    charging,
                    full: false,
                    ..Default::default()
                })
                .collect()
        } else {
            vec![]
        },
        design_mwh: if kind == "mouse" { 1800 } else { 0 },
        full_mwh: if kind == "mouse" { 1692 } else { 0 },
        ..Default::default()
    })
    .collect()
}

static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
static TRY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
pub fn set_options(trace: bool, experimental: bool) {
    let _ = TRACE.set(trace);
    let _ = TRY.set(experimental);
}
pub fn trace(line: &str) {
    if TRACE.get() != Some(&true) {
        return;
    }
    use std::io::Write;
    let dir = monitor::data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("trace.log");
    let rotate = std::fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!rotate)
        .truncate(rotate)
        .open(path)
    {
        let _ = writeln!(f, "{} {line}", chrono::Utc::now().to_rfc3339());
    }
}
/// One-shot CLI scan, including devices with independent desktop timers.
pub fn scan() -> Vec<Device> {
    scan_impl(true)
}

/// Desktop slow worker. Dedicated HID workers provide the fast readings.
pub fn scan_slow() -> Vec<Device> {
    scan_impl(false)
}

fn scan_impl(all: bool) -> Vec<Device> {
    let start = std::time::Instant::now();
    let devices = collect(all);
    trace(&format!(
        "poll elapsed_ms={} devices={} fresh={} offline={}",
        start.elapsed().as_millis(),
        devices.len(),
        devices.iter().filter(|d| d.live()).count(),
        devices.iter().filter(|d| !d.connected).count()
    ));
    devices
}
fn collect(all: bool) -> Vec<Device> {
    let hid = std::thread::spawn(hid::scan);
    let mut devices = windows_devices::scan();
    if all {
        devices.extend(crate::hid::poll_lark());
        devices.extend(crate::hid::custom::poll());
    }
    devices.extend(hid.join().unwrap_or_default());
    headset::append(&mut devices);
    monitor::normalize(devices)
}

pub fn diagnostics() -> String {
    format!(
        "BatteryHub {}\n{}\n{}\n",
        env!("CARGO_PKG_VERSION"),
        hid::dump(),
        windows_devices::dump()
    )
}

pub mod headset;
pub mod idle;
pub mod localize;
