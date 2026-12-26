//! Settings for the mouse-transparent in-game display. Its device selection,
//! coordinates and appearance are independent of the taskbar and tray.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GameOverlay {
    pub enabled: bool,
    pub edge: bool,
    pub edge_length: u16,
    pub edge_thickness: u16,
    pub mode: String,
    pub style: String,
    pub vertical: bool,
    pub light: bool,
    pub opacity: u8,
    pub scale: u16,
    /// Empty follows the foreground monitor. Other values are display IDs.
    pub monitor: String,
    /// Relative to the available travel, not the centre of the window.
    pub x: u16,
    pub y: u16,
    /// None follows all visible devices. An empty list explicitly selects none.
    pub devices: Option<Vec<String>>,
    pub shortcut: Option<String>,
    pub seconds: u8,
}

impl Default for GameOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: true,
            edge_length: 72,
            edge_thickness: 4,
            mode: "always".into(),
            style: "compact".into(),
            vertical: false,
            light: false,
            opacity: 92,
            scale: 100,
            monitor: String::new(),
            x: 9850,
            y: 200,
            devices: None,
            shortcut: None,
            seconds: 6,
        }
    }
}

impl GameOverlay {
    pub fn valid(&self) -> bool {
        matches!(self.mode.as_str(), "always" | "shortcut")
            && (24..=240).contains(&self.edge_length)
            && (2..=12).contains(&self.edge_thickness)
            && matches!(self.style.as_str(), "compact" | "name" | "dock")
            && (20..=100).contains(&self.opacity)
            && (60..=200).contains(&self.scale)
            && (2..=30).contains(&self.seconds)
            && self.x <= 10000
            && self.y <= 10000
            && self.monitor.len() <= 512
            && !self.monitor.contains('\0')
            && (self.mode != "shortcut" || self.shortcut.is_some())
            && self
                .shortcut
                .as_deref()
                .is_none_or(|s| parse_shortcut(s).is_some())
            && self.devices.as_ref().is_none_or(|keys| {
                let mut seen = std::collections::HashSet::new();
                keys.len() <= 1024
                    && keys.iter().all(|key| {
                        !key.is_empty()
                            && key.len() <= 2048
                            && !key.contains('\0')
                            && seen.insert(key)
                    })
            })
    }

    pub fn includes(&self, key: &str) -> bool {
        self.devices
            .as_ref()
            .is_none_or(|v| v.iter().any(|id| id == key))
    }
}

/// Standard Win32 modifier and virtual key values. Reserve F12 for Windows.
/// Require two modifiers so ordinary game keys are never intercepted.
pub fn parse_shortcut(s: &str) -> Option<(u32, u32)> {
    let (chord, key) = s.rsplit_once('+')?;
    let modifiers = match chord {
        "Ctrl+Alt" => 3,
        "Ctrl+Shift" => 6,
        "Alt+Shift" => 5,
        "Ctrl+Alt+Shift" => 7,
        _ => return None,
    };
    let key = match key.as_bytes() {
        [k @ (b'A'..=b'Z' | b'0'..=b'9')] => u32::from(*k),
        [b'F', n @ b'1'..=b'9'] => 0x70 + u32::from(*n - b'1'),
        [b'F', b'1', b'0'] => 0x79,
        [b'F', b'1', b'1'] => 0x7a,
        _ => return None,
    };
    Some((modifiers, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_shortcuts_without_capturing_plain_keys() {
        assert_eq!(parse_shortcut("Ctrl+Alt+B"), Some((3, 66)));
        assert_eq!(parse_shortcut("Ctrl+Shift+F11"), Some((6, 0x7a)));
        assert_eq!(parse_shortcut("Ctrl+Alt+Shift+0"), Some((7, 48)));
        for bad in [
            "",
            "F",
            "Ctrl+V",
            "Win+G",
            "Ctrl+Alt+F12",
            "Alt+Shift+F00",
            "Ctrl+Alt+AA",
        ] {
            assert_eq!(parse_shortcut(bad), None);
        }
    }

    #[test]
    fn all_devices_and_no_devices_are_distinct_across_restarts() {
        let mut overlay = GameOverlay::default();
        assert!(overlay.valid() && overlay.includes("mouse") && !overlay.enabled);
        overlay.devices = Some(Vec::new());
        let saved = serde_json::to_string(&overlay).unwrap();
        let restored: GameOverlay = serde_json::from_str(&saved).unwrap();
        assert!(!restored.includes("mouse"));
        overlay.devices = Some(vec!["mouse".into(), "mouse".into()]);
        assert!(!overlay.valid());
        overlay.devices = Some(vec!["mic".into()]);
        overlay.mode = "shortcut".into();
        assert!(!overlay.valid());
        overlay.shortcut = Some("Alt+Shift+F9".into());
        assert!(overlay.valid() && overlay.includes("mic") && !overlay.includes("mouse"));
    }
}
