//! A view over monitored readings. These preferences never affect the
//! device scheduler, visibility in other views, or notification settings.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BatteryIsland {
    pub enabled: bool,
    /// A stable Windows monitor interface or an empty string for primary.
    pub monitor: String,
    pub edge: String,
    /// Percentage along the selected edge, relative to available space.
    pub offset: u8,
    pub inset: u8,
    /// Distance from the edge for the open pill and alerts in edge mode.
    /// The resting tab and all notch layouts stay flush.
    pub edge_inset: u8,
    pub shape: String,
    pub visibility: String,
    pub scale: u16,
    pub opacity: u8,
    pub appearance: String,
    pub interaction: String,
    pub hover_ms: u16,
    pub duration_sec: u8,
    pub on_connect: bool,
    pub on_sleep: bool,
    pub on_charge: bool,
    pub on_low: bool,
    pub show_offline: bool,
    /// None selects the lowest live reading. Never show an old value as live
    /// if the preferred device disappears.
    pub focus: Option<String>,
    /// None follows all visible devices. An empty selection remains empty.
    pub devices: Option<Vec<String>>,
}

impl Default for BatteryIsland {
    fn default() -> Self {
        Self {
            enabled: false,
            monitor: String::new(),
            edge: "top".into(),
            offset: 50,
            inset: 8,
            edge_inset: 0,
            shape: "pill".into(),
            visibility: "always".into(),
            scale: 100,
            opacity: 100,
            appearance: "dark".into(),
            interaction: "hover".into(),
            hover_ms: 140,
            duration_sec: 4,
            on_connect: true,
            on_sleep: true,
            on_charge: true,
            on_low: true,
            show_offline: true,
            focus: None,
            devices: None,
        }
    }
}

impl BatteryIsland {
    // A bad optional surface must not discard unrelated preferences or
    // history. IPC updates are checked strictly before reaching this path.
    pub(super) fn restore<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut value = serde_json::Value::deserialize(d)?;
        // Existing users who disabled connection events should not get
        // a new stream of sleep/wake notices on upgrade.
        if value.get("on_sleep").is_none() && value["on_connect"] == false {
            value["on_sleep"] = false.into();
        }
        Ok(serde_json::from_value(value)
            .ok()
            .filter(Self::valid)
            .unwrap_or_default())
    }

    pub fn valid(&self) -> bool {
        let key = |s: &str| !s.trim().is_empty() && s.len() <= 2048 && !s.contains('\0');
        self.monitor.len() <= 512
            && !self.monitor.contains('\0')
            && matches!(self.edge.as_str(), "top" | "bottom" | "left" | "right")
            && self.offset <= 100
            && self.inset <= 64
            && self.edge_inset <= 64
            && matches!(self.shape.as_str(), "pill" | "notch")
            && matches!(
                self.visibility.as_str(),
                "always" | "edge" | "events" | "low" | "charging"
            )
            && (self.visibility != "events"
                || self.on_charge
                || self.on_low
                || self.on_connect
                || self.on_sleep)
            && !(self.visibility == "edge" && self.interaction == "through")
            && self.hover_ms <= 1000
            && (2..=12).contains(&self.duration_sec)
            && (80..=175).contains(&self.scale)
            && (50..=100).contains(&self.opacity)
            && matches!(self.appearance.as_str(), "theme" | "dark" | "light")
            && matches!(self.interaction.as_str(), "hover" | "click" | "through")
            && self
                .focus
                .as_deref()
                .is_none_or(|s| key(s) && self.includes(s))
            && self.devices.as_ref().is_none_or(|v| {
                let mut seen = std::collections::HashSet::new();
                v.len() <= 1024 && v.iter().all(|s| key(s) && seen.insert(s))
            })
    }

    pub fn includes(&self, key: &str) -> bool {
        self.devices
            .as_ref()
            .is_none_or(|v| v.iter().any(|id| id == key))
    }

    pub(super) fn forget(&mut self, key: &str) -> bool {
        let mut changed = false;
        if self.focus.as_deref() == Some(key) {
            self.focus = None;
            changed = true;
        }
        if let Some(keys) = &mut self.devices {
            let prev = keys.len();
            keys.retain(|id| id != key);
            changed |= prev != keys.len();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opt_in_and_selection_do_not_change_existing_surfaces() {
        let old: super::super::Settings =
            serde_json::from_value(json!({"dock_enabled":true,"tray_mode":"device"})).unwrap();
        assert!(old.dock_enabled);
        assert_eq!(old.tray_mode, "device");
        assert_eq!(old.island, BatteryIsland::default());
        assert!(!old.island.enabled);
        let quiet: super::super::Settings = serde_json::from_value(json!({
            "island":{"enabled":true,"on_connect":false}
        }))
        .unwrap();
        assert!(!quiet.island.on_sleep && quiet.island.enabled);
        let sleep_only: super::super::Settings = serde_json::from_value(json!({
            "island":{"enabled":true,"visibility":"events","on_connect":false,
                       "on_sleep":true,"on_charge":false,"on_low":false}
        }))
        .unwrap();
        assert!(sleep_only.island.on_sleep && sleep_only.island.enabled);
        assert!(old.island.includes("new") && old.island.valid());
        let damaged: super::super::Settings = serde_json::from_value(json!({
            "tray_mode":"device", "island":{"enabled":true,"scale":"NaN"}
        }))
        .unwrap();
        assert_eq!(damaged.tray_mode, "device");
        assert!(!damaged.island.enabled);

        let mut c = BatteryIsland {
            enabled: true,
            devices: Some(vec!["a".into()]),
            focus: Some("a".into()),
            ..Default::default()
        };
        assert!(c.valid() && !c.forget("other"));
        assert!(c.forget("a"));
        assert!(c.valid() && !c.includes("new") && c.focus.is_none());
        assert_eq!(
            c,
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap()
        );
    }

    #[test]
    fn old_edge_settings_keep_the_tab_flush_and_preserve_the_normal_inset() {
        let old: super::super::Settings = serde_json::from_value(json!({
            "island":{"enabled":true,"visibility":"edge","inset":37}
        }))
        .unwrap();
        let mut island = old.island;
        assert!(island.enabled);
        assert_eq!((island.inset, island.edge_inset), (37, 0));
        island.edge_inset = 64;
        assert!(island.valid());
        let saved = serde_json::to_value(&island).unwrap();
        assert_eq!(saved["edge_inset"], 64);
        assert_eq!(
            serde_json::from_value::<BatteryIsland>(saved).unwrap(),
            island
        );
    }

    #[test]
    fn malformed_geometry_and_ambiguous_selections_are_not_applied() {
        for v in [
            json!({"edge":"corner"}),
            json!({"offset":101}),
            json!({"inset":65}),
            json!({"edge_inset":65}),
            json!({"shape":"none"}),
            json!({"visibility":"edge","interaction":"through"}),
            json!({"visibility":"events","on_connect":false,"on_sleep":false,"on_charge":false,"on_low":false}),
            json!({"duration_sec":1}),
            json!({"duration_sec":13}),
            json!({"hover_ms":1001}),
            json!({"scale":0}),
            json!({"opacity":49}),
            json!({"interaction":"always"}),
            json!({"appearance":"custom"}),
            json!({"monitor":"bad\u{0}path"}),
            json!({"focus":"a","devices":["b"]}),
            json!({"devices":["a","a"]}),
            json!({"devices":[" "]}),
        ] {
            assert!(!serde_json::from_value::<BatteryIsland>(v).unwrap().valid());
        }
    }
}
