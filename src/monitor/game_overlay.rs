//! Settings for the mouse-transparent in-game display. Its device selection,
//! coordinates and appearance are independent of the taskbar and tray.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GameOverlay {
    pub enabled: bool,
    #[serde(deserialize_with = "read_backend")]
    pub backend: String,
    pub edge: bool,
    pub edge_backend: String,
    pub edge_length: u16,
    pub edge_thickness: u16,
    pub edge_side: String,
    /// Offset along the selected edge, from 0 to 10,000 of the available travel.
    pub edge_offset: u16,
    pub edge_colors: [String; 3],
    /// Selection for automatic signals, independent of the full overlay.
    pub edge_devices: Option<Vec<String>>,
    /// None inherits the HUD output. An empty list tracks all connected
    /// outputs, otherwise only the chosen persistent display IDs are used.
    pub edge_monitors: Option<Vec<String>>,
    pub mode: String,
    pub style: String,
    pub vertical: bool,
    pub appearance: String,
    pub background: String,
    pub foreground: String,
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

// Pre-release automatic profiles used the desktop overlay without an
// installed widget. Never opt existing users into a persistent pinned view.
fn read_backend<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = String::deserialize(d)?;
    Ok(if value == "auto" {
        "desktop".into()
    } else {
        value
    })
}

impl Default for GameOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: "desktop".into(),
            edge: true,
            edge_backend: "desktop".into(),
            edge_length: 72,
            edge_thickness: 4,
            edge_side: "top".into(),
            edge_offset: 5000,
            edge_colors: ["#FFD935", "#FF8C2D", "#FF4C5B"].map(String::from),
            edge_devices: None,
            edge_monitors: None,
            mode: "always".into(),
            style: "compact".into(),
            vertical: false,
            appearance: "theme".into(),
            background: "#1B1B1B".into(),
            foreground: "#FFFFFF".into(),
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
    // A saved legacy selection applied to both surfaces. Migrate it once.
    // An explicit null now means "all", regardless of the other selection.
    pub fn deserialize_setting<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut v = serde_json::Value::deserialize(d)?;
        if let Some(o) = v.as_object_mut() {
            // Existing installations used a shared output. Migrate once,
            // then let each surface retain its own choice.
            if !o.contains_key("edge_backend")
                && o.get("backend").and_then(|v| v.as_str()) == Some("gamebar")
            {
                o.insert("edge_backend".into(), "gamebar".into());
            }
            if let Some(old) = o.remove("light")
                && old.as_bool() == Some(true)
                && !o.contains_key("appearance")
            {
                o.insert("appearance".into(), "light".into());
            }
            if !o.contains_key("edge_devices")
                && let Some(keys) = o.get("devices").cloned()
            {
                o.insert("edge_devices".into(), keys);
            }
        }
        serde_json::from_value(v).map_err(serde::de::Error::custom)
    }

    pub fn watches_game_bar(&self) -> bool {
        (self.enabled && self.backend == "gamebar") || (self.edge && self.edge_backend == "gamebar")
    }

    pub fn valid(&self) -> bool {
        matches!(self.backend.as_str(), "desktop" | "gamebar")
            && matches!(self.edge_backend.as_str(), "desktop" | "gamebar")
            && matches!(self.mode.as_str(), "always" | "shortcut")
            && (24..=240).contains(&self.edge_length)
            && (2..=12).contains(&self.edge_thickness)
            && matches!(self.edge_side.as_str(), "top" | "bottom" | "left" | "right")
            && self.edge_offset <= 10000
            && self
                .edge_colors
                .iter()
                .all(|color| super::icon_layout::color(color))
            && matches!(
                self.appearance.as_str(),
                "theme" | "light" | "dark" | "custom"
            )
            && super::icon_layout::color(&self.background)
            && super::icon_layout::color(&self.foreground)
            && matches!(
                self.style.as_str(),
                "compact" | "name" | "dock" | "ring" | "bar" | "segments" | "minimal"
            )
            && (20..=100).contains(&self.opacity)
            && (60..=200).contains(&self.scale)
            && (2..=30).contains(&self.seconds)
            && self.x <= 10000
            && self.y <= 10000
            && self.monitor.len() <= 512
            && !self.monitor.contains('\0')
            && self.edge_monitors.as_ref().is_none_or(|ids| {
                let mut seen = std::collections::HashSet::new();
                ids.len() <= 64
                    && ids.iter().all(|id| {
                        !id.trim().is_empty()
                            && id.len() <= 512
                            && !id.contains('\0')
                            && seen.insert(id.to_ascii_lowercase())
                    })
            })
            && (self.mode != "shortcut" || self.shortcut.is_some())
            && self
                .shortcut
                .as_deref()
                .is_none_or(|s| parse_shortcut(s).is_some())
            && [&self.devices, &self.edge_devices]
                .into_iter()
                .flatten()
                .all(|keys| {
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

    pub fn edge_includes(&self, key: &str) -> bool {
        self.edge_devices
            .as_ref()
            .is_none_or(|v| v.iter().any(|id| id == key))
    }

    pub fn includes(&self, key: &str) -> bool {
        self.devices
            .as_ref()
            .is_none_or(|v| v.iter().any(|id| id == key))
    }
}

/// Standard Win32 modifier and virtual key values. Reserve F12 for Windows.
/// Require at least one modifier. Its position in the picker does not
/// change the Windows binding or the identity used for conflict checks.
pub fn parse_shortcut(s: &str) -> Option<(u32, u32)> {
    let (chord, key) = s.rsplit_once('+')?;
    let mut modifiers = 0;
    for part in chord.split('+') {
        let flag = match part {
            "Alt" => 1,
            "Ctrl" => 2,
            "Shift" => 4,
            _ => return None,
        };
        if modifiers & flag != 0 {
            return None;
        }
        modifiers |= flag;
    }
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
    fn outputs_migrate_once_then_stay_independent() {
        let mut c = GameOverlay::deserialize_setting(
            serde_json::json!({"backend":"gamebar","enabled":false}),
        )
        .unwrap();
        assert_eq!(c.edge_backend, "gamebar");
        assert!(c.watches_game_bar());
        c.edge_backend = "desktop".into();
        let mut saved =
            GameOverlay::deserialize_setting(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(saved, c);
        assert!(!saved.watches_game_bar());
        saved.edge_backend = "auto".into();
        assert!(!saved.valid());
    }
    #[test]
    fn game_appearance_and_signal_selection_are_validated_independently() {
        use serde_json::json;
        let legacy =
            GameOverlay::deserialize_setting(json!({"light": true, "devices": ["a"]})).unwrap();
        assert_eq!(legacy.appearance, "light");
        assert!(legacy.edge_includes("a") && !legacy.edge_includes("b"));
        let current =
            GameOverlay::deserialize_setting(json!({"devices": ["a"], "edge_devices": null}))
                .unwrap();
        assert_eq!(current.appearance, "theme");
        assert!(!current.includes("b") && current.edge_includes("b"));
        assert_eq!(
            GameOverlay::deserialize_setting(json!(current)).unwrap(),
            current
        );
        for v in [
            json!({"edge_side":"centre"}),
            json!({"edge_offset":10001}),
            json!({"edge_monitors":[""]}),
            json!({"edge_monitors":["abc","ABC"]}),
            json!({"edge_monitors":["x".repeat(513)]}),
            json!({"edge_devices":["k","k"]}),
            json!({"edge_devices":[""]}),
            json!({"edge_colors":["#123456", "#000", "#000000"]}),
            json!({"background":"#12345x"}),
            json!({"foreground":"white"}),
            json!({"appearance":"invisible"}),
        ] {
            assert!(!GameOverlay::deserialize_setting(v).unwrap().valid());
        }
    }

    #[test]
    fn validates_shortcuts_without_capturing_plain_keys() {
        assert_eq!(parse_shortcut("Ctrl+Q"), Some((2, 81)));
        assert_eq!(parse_shortcut("Alt+4"), Some((1, 52)));
        assert_eq!(parse_shortcut("Shift+F1"), Some((4, 0x70)));
        assert_eq!(parse_shortcut("Ctrl+Alt+B"), Some((3, 66)));
        assert_eq!(parse_shortcut("Alt+Ctrl+B"), Some((3, 66)));
        assert_eq!(parse_shortcut("Ctrl+Shift+F11"), Some((6, 0x7a)));
        assert_eq!(parse_shortcut("Ctrl+Alt+Shift+0"), Some((7, 48)));
        assert_eq!(parse_shortcut("Shift+Alt+Ctrl+0"), Some((7, 48)));
        for bad in [
            "",
            "F",
            "+Q",
            "Ctrl+",
            "Ctrl++Q",
            "Shift+Shift+Q",
            "Ctrl+Alt+Shift+Ctrl+Q",
            "Ctrl+F12",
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
