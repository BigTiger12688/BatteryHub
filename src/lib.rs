use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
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
    pub connected: bool,
    pub millivolts: i32,
    pub grace_sec: u32,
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
            connected: true,
            millivolts: 0,
            grace_sec: 0,
        }
    }
}
pub mod alerts;
#[cfg(windows)]
pub mod hid;
pub mod history;
#[cfg(windows)]
pub mod windows_devices;

#[cfg(target_os = "linux")]
mod linux;
pub mod monitor;

impl Device {
    pub fn live(&self) -> bool {
        self.connected && !self.asleep && (0..=100).contains(&self.percent)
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
        if self.asleep {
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
        ..Default::default()
    })
    .collect()
}

pub fn scan() -> Vec<Device> {
    #[cfg(windows)]
    {
        let hid = std::thread::spawn(hid::scan);
        let mut devices = windows_devices::scan();
        devices.extend(hid.join().unwrap_or_default());
        headset::append(&mut devices);
        monitor::normalize(devices)
    }
    #[cfg(target_os = "linux")]
    {
        monitor::normalize(linux::scan())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        vec![]
    }
}

pub fn diagnostics() -> String {
    #[cfg(windows)]
    {
        format!(
            "BatteryHub {}\n{}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            hid::dump(),
            windows_devices::dump()
        )
    }
    #[cfg(not(windows))]
    {
        format!("{:#?}", scan())
    }
}

#[cfg(windows)]
pub mod audio;

#[cfg(windows)]
pub mod headset;
#[cfg(windows)]
pub mod idle;
#[cfg(windows)]
pub mod legacy;
#[cfg(windows)]
pub mod localize;
