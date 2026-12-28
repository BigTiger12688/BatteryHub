//! Optional global Windows shortcuts. Game HUD bindings retain their own
//! lifetime and configuration in GameOverlay.
use super::parse_shortcut;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    pub quick: Option<String>,
    pub overview: Option<String>,
    pub history: Option<String>,
    pub settings: Option<String>,
    pub island: Option<String>,
    pub toggle: Option<String>,
    pub lowest: Option<String>,
    pub refresh: Option<String>,
    pub pin: Option<String>,
    pub game_page: Option<String>,
    pub island_page: Option<String>,
    pub profiles: Option<String>,
    pub library: Option<String>,
    pub capture: Option<String>,
    pub help: Option<String>,
    pub support: Option<String>,
}

impl Shortcuts {
    pub const COUNT: usize = 16;

    pub fn entries(&self) -> [(&'static str, Option<&str>); Self::COUNT] {
        [
            ("quick", self.quick.as_deref()),
            ("overview", self.overview.as_deref()),
            ("history", self.history.as_deref()),
            ("settings", self.settings.as_deref()),
            ("island", self.island.as_deref()),
            ("toggle", self.toggle.as_deref()),
            ("lowest", self.lowest.as_deref()),
            ("refresh", self.refresh.as_deref()),
            ("pin", self.pin.as_deref()),
            ("game_page", self.game_page.as_deref()),
            ("island_page", self.island_page.as_deref()),
            ("profiles", self.profiles.as_deref()),
            ("library", self.library.as_deref()),
            ("capture", self.capture.as_deref()),
            ("help", self.help.as_deref()),
            ("support", self.support.as_deref()),
        ]
    }

    pub fn valid(&self, game: Option<&str>) -> bool {
        let mut used = Vec::new();
        for chord in self
            .entries()
            .into_iter()
            .filter_map(|(_, c)| c)
            .chain(game)
        {
            let Some(key) = parse_shortcut(chord) else {
                return false;
            };
            if used.contains(&key) {
                return false;
            }
            used.push(key);
        }
        true
    }

    pub fn configured(&self) -> bool {
        self.entries().iter().any(|(_, s)| s.is_some())
    }

    pub(super) fn restore<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(serde_json::from_value(serde_json::Value::deserialize(d)?)
            .ok()
            .filter(|s: &Self| s.valid(None))
            .unwrap_or_default())
    }
}

/// Placement of the momentary battery list, independent of the tray and
/// island. Positions describe fractions of usable travel, not pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuickView {
    pub monitor: String,
    pub x: u8,
    pub y: u8,
    pub scale: u16,
    pub show_offline: bool,
}

impl Default for QuickView {
    fn default() -> Self {
        Self {
            monitor: String::new(),
            x: 50,
            y: 50,
            scale: 100,
            show_offline: true,
        }
    }
}

impl QuickView {
    pub fn valid(&self) -> bool {
        self.monitor.len() <= 512
            && !self.monitor.contains('\0')
            && self.x <= 100
            && self.y <= 100
            && (80..=175).contains(&self.scale)
    }

    pub(super) fn restore<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(serde_json::from_value(serde_json::Value::deserialize(d)?)
            .ok()
            .filter(Self::valid)
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn validate_distinct_explicit_chords_and_isolate_damaged_files() {
        let mut s = Shortcuts::default();
        assert!(s.valid(None) && !s.configured());
        for chord in [
            "F3",
            "Ctrl+Ctrl+S",
            "Ctrl+Alt+F12",
            "Ctrl+Alt+Tab",
            "Win+Alt+Y",
            "Ctrl+Alt+X\0",
        ] {
            s.overview = Some(chord.into());
            assert!(!s.valid(None))
        }
        s.overview = Some("Ctrl+Alt+O".into());
        s.island = Some("Ctrl+Alt+I".into());
        assert!(s.configured() && s.valid(Some("Ctrl+Alt+B")));
        assert!(!s.valid(Some("Ctrl+Alt+I")));
        assert!(!s.valid(Some("Alt+Ctrl+I")));
        s.history = Some("Alt+Ctrl+I".into());
        assert!(!s.valid(None));
        let saved: super::super::Settings =
            serde_json::from_value(json!({"shortcuts":{"history":3},"interval":33})).unwrap();
        assert!(!saved.shortcuts.configured());
        assert_eq!(saved.interval, 33);
    }

    #[test]
    fn single_modifiers_round_trip_and_conflict_only_with_the_same_binding() {
        let saved: super::super::Settings = serde_json::from_value(json!({
            "shortcuts": { "quick": "Ctrl+Q", "history": "Ctrl+Alt+Q" },
            "game_overlay": { "shortcut": "Alt+Q" }
        }))
        .unwrap();
        let restored: super::super::Settings =
            serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
        assert_eq!(restored.shortcuts.quick.as_deref(), Some("Ctrl+Q"));
        assert_eq!(restored.shortcuts.history.as_deref(), Some("Ctrl+Alt+Q"));
        let game = restored.game_overlay.shortcut.as_deref();
        assert_eq!(game, Some("Alt+Q"));
        assert!(restored.shortcuts.valid(game));
        assert!(!restored.shortcuts.valid(Some("Ctrl+Q")));
    }
}
