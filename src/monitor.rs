//! Poll reconciliation and disk formats are independent of the Windows UI.
use super::{
    Device,
    alerts::{Alert, Alerts, DEFAULT_LEVELS, Severity, validate_levels},
    history::History,
};
use chrono::Utc;
pub mod battery_rules;
mod game_overlay;
pub mod sounds;
pub use game_overlay::{GameOverlay, parse_shortcut};
mod icon_layout;
pub use icon_layout::{
    ChartStyle, GaugeStyle, Geometry, IconLayer, IconLayout, IconRule, ShapeSpec, shapes,
    valid_icon_image,
};
mod hover_defaults;
mod initial;
mod island;
mod new_year;
mod pairing;
pub use island::BatteryIsland;
mod shortcuts;
pub use shortcuts::{QuickView, Shortcuts};
mod links;
pub use links::LinkSchedule;
#[cfg(test)]
mod lifecycle;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

// Normalize only connection labels, never product names or HID lookup strings.
fn connection_label(via: &str) -> &str {
    match via {
        "2.4 GHz receiver"
        | "2.4 GHz 接收器"
        | "2.4GHz"
        | "2.4 GHz receiver (battery over Bluetooth LE)"
        | "Razer receiver"
        | "Corsair receiver"
        | "Logitech receiver"
        | "ROG Omni Receiver" => crate::hid::WIRELESS,
        "2.4 GHz receiver / USB" | "USB / receiver" => crate::hid::WIRELESS_OR_USB,
        "NearLink receiver" => "NearLink",
        "Jabra Link dongle" => "Jabra Link",
        _ => via,
    }
}

fn global_levels<'de, D: serde::Deserializer<'de>>(de: D) -> Result<[i32; 3], D::Error> {
    let levels = <[i32; 3]>::deserialize(de)?;
    validate_levels(levels).map_err(serde::de::Error::custom)?;
    Ok(levels)
}

fn device_levels<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<[i32; 3]>, D::Error> {
    let levels = Option::<[i32; 3]>::deserialize(de)?;
    if let Some(values) = levels
        && values != [0; 3]
    {
        validate_levels(values).map_err(serde::de::Error::custom)?;
    }
    Ok(levels)
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayLocation {
    #[default]
    Default,
    Tray,
    Taskbar,
    Both,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    pub alias: String,
    pub normal_sound: Option<String>,
    pub game_sound: Option<String>,
    // Missing event entries inherit the device's mode default, then the
    // global profile. Keep empty maps visible for partial desktop updates.
    pub normal_event_tones: BTreeMap<String, String>,
    pub game_event_tones: BTreeMap<String, String>,
    /// Presentation only. Leave the hardware classification and driver intact.
    pub display_icon: Option<crate::DeviceIcon>,
    pub display_location: DisplayLocation,
    /// None inherits the corresponding global icon visibility setting.
    pub show_offline_icons: Option<bool>,
    pub show_sleeping_icons: Option<bool>,
    pub tray_style: Option<String>,
    pub tray_symbol_color: Option<String>,
    pub tray_digit_color: Option<String>,
    pub tray_color: Option<String>,
    pub tray_icon: Option<crate::DeviceIcon>,
    /// Hex-encoded 64x64 RGBA pixels only. Never persist an original file
    /// path, decoder metadata or a remote URL in the settings.
    pub tray_image: Option<std::sync::Arc<str>>,
    #[serde(deserialize_with = "icon_layout::tray")]
    pub tray_layout: Option<std::sync::Arc<IconLayout>>,
    pub dock_style: Option<String>,
    pub dock_symbol_color: Option<String>,
    pub dock_digit_color: Option<String>,
    pub dock_color: Option<String>,
    pub dock_icon: Option<crate::DeviceIcon>,
    pub dock_image: Option<std::sync::Arc<str>>,
    #[serde(deserialize_with = "icon_layout::dock")]
    pub dock_layout: Option<std::sync::Arc<IconLayout>>,
    pub dock_size: Option<String>,
    pub dock_label: Option<String>,
    /// Device identity, like the alias. Never included in shared style files.
    pub dock_tag: Option<String>,
    pub dock_position: Option<DockPosition>,
    pub dock_floating: bool,
    pub dock_auto: Option<bool>,
    pub hidden: bool,
    pub keep_connected: bool,
    pub query_mode: crate::energy::Interaction,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub query_routes: Vec<String>,
    #[serde(deserialize_with = "device_levels")]
    pub levels: Option<[i32; 3]>,
    #[serde(deserialize_with = "device_levels")]
    pub previous_levels: Option<[i32; 3]>,
    pub charge_limit: i32,
    pub order: i32,
}

fn valid_icon_style(style: &str) -> bool {
    matches!(
        style,
        "classic" | "battery" | "ring" | "number" | "device" | "halo" | "glyph"
    )
}

fn valid_dock_style(style: &str) -> bool {
    style == "inline" || valid_icon_style(style)
}

pub fn valid_taskbar_tag(tag: &str) -> bool {
    (1..=3).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Preference {
    pub fn has_tray_design(&self) -> bool {
        self.tray_style.is_some()
            || self.tray_icon.is_some()
            || self.tray_symbol_color.is_some()
            || self.tray_digit_color.is_some()
            || self.tray_color.is_some()
            || self.tray_image.is_some()
            || self.tray_layout.is_some()
    }

    pub fn valid_appearance(&self) -> bool {
        use icon_layout::color;
        self.valid_sounds()
            && self.tray_image.as_deref().is_none_or(valid_icon_image)
            && self.dock_image.as_deref().is_none_or(valid_icon_image)
            && self.tray_layout.as_ref().is_none_or(|layout| {
                layout.valid(false) && (!layout.needs_image() || self.tray_image.is_some())
            })
            && self.dock_layout.as_ref().is_none_or(|layout| {
                layout.valid(true) && (!layout.needs_image() || self.dock_image.is_some())
            })
            && self.tray_style.as_deref().is_none_or(valid_icon_style)
            && self.dock_style.as_deref().is_none_or(valid_dock_style)
            && self
                .tray_symbol_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .tray_digit_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .dock_symbol_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .dock_digit_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self.tray_color.as_deref().is_none_or(color)
            && self.dock_color.as_deref().is_none_or(color)
            && self
                .dock_size
                .as_deref()
                .is_none_or(|s| matches!(s, "compact" | "normal" | "large"))
            && self
                .dock_label
                .as_deref()
                .is_none_or(|s| matches!(s, "value" | "icon" | "name"))
            && self.dock_tag.as_deref().is_none_or(valid_taskbar_tag)
            && self
                .dock_position
                .as_ref()
                .is_none_or(|p| p.x <= 10000 && p.y <= 10000 && p.monitor.len() <= 256)
    }

    // Muting must not discard a user's three custom thresholds.
    pub fn remember_levels(&mut self, before: &Self) {
        self.previous_levels = if self.levels == Some([0; 3]) {
            if before.levels == Some([0; 3]) {
                before.previous_levels
            } else {
                before.levels
            }
        } else {
            None
        };
    }
}

/// Coordinates in ten-thousandths of the available travel on the selected
/// display, including the taskbar. Independent of resolution and scaling.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockPosition {
    pub monitor: String,
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub playstation_full_reports: bool,
    pub interval: u64,
    pub adaptive_poll: bool,
    #[serde(deserialize_with = "global_levels")]
    pub levels: [i32; 3],
    pub low_alerts: bool,
    pub system_notifications: bool,
    pub full: bool,
    pub record: bool,
    pub dark: Option<bool>,
    pub theme_dark: String,
    pub theme_light: String,
    pub motion: String,
    pub card_layouts: String,
    pub tray_mode: String,
    /// Request visibility for our own Explorer tray group in device mode.
    pub tray_auto_show: bool,
    /// The original fields belong to the single, combined slot.
    pub tray_style: String,
    pub tray_symbol_color: Option<String>,
    pub tray_digit_color: Option<String>,
    pub tray_color: String,
    pub tray_focus: Option<String>,
    #[serde(deserialize_with = "icon_layout::tray")]
    pub single_tray_layout: Option<std::sync::Arc<IconLayout>>,
    pub single_tray_image: Option<std::sync::Arc<str>>,
    /// Missing on disk means the old version used one appearance in both
    /// modes. Materialize a separate copy once in read_from.
    #[serde(default)]
    pub device_tray_style: String,
    #[serde(default)]
    pub device_tray_symbol_color: Option<String>,
    pub device_tray_digit_color: Option<String>,
    #[serde(default)]
    pub device_tray_color: String,
    #[serde(deserialize_with = "icon_layout::tray")]
    pub device_tray_layout: Option<std::sync::Arc<IconLayout>>,
    pub device_tray_image: Option<std::sync::Arc<str>>,
    pub show_offline_icons: bool,
    pub show_sleeping_icons: bool,
    pub dock_enabled: bool,
    pub dock_size: String,
    pub dock_auto: bool,
    pub dock_gap: u8,
    pub dock_icon_size: u8,
    pub dock_halo: bool,
    pub dock_distinguish: bool,
    // None preserves the legacy ring toggle and theme-specific pixel glyphs.
    pub dock_default_style: Option<String>,
    pub dock_default_symbol_color: Option<String>,
    pub dock_default_digit_color: Option<String>,
    pub dock_default_color: Option<String>,
    pub dock_default_label: Option<String>,
    pub tray_ring_width: u8,
    pub tray_rounded_icons: bool,
    pub dock_rounded_icons: bool,
    pub tray_symbol_weight: u8,
    pub dock_symbol_weight: u8,
    pub dock_ring_weight: u8,
    pub dock_ring_width: Option<u8>,
    pub dock_ring_symbol: u8,
    pub dock_ring_track: u8,
    pub dock_position: Option<DockPosition>,
    pub game_mode: String,
    pub game_performance: crate::idle::GamePerformance,
    pub game_hide: bool,
    #[serde(default, deserialize_with = "GameOverlay::deserialize_setting")]
    pub game_overlay: GameOverlay,
    #[serde(default, deserialize_with = "BatteryIsland::restore")]
    pub island: BatteryIsland,
    #[serde(default, deserialize_with = "Shortcuts::restore")]
    pub shortcuts: Shortcuts,
    pub shortcuts_enabled: bool,
    pub game_keys_only: bool,
    #[serde(default, deserialize_with = "QuickView::restore")]
    pub quick_view: QuickView,
    pub normal_sound: sounds::SoundProfile,
    pub game_sound: sounds::SoundProfile,
    pub hover: bool,
    pub pinned: bool,
    pub hover_locked: bool,
    pub dock_locked: bool,
    pub standard_portable: bool,
    pub welcome: bool,
    pub tray_tip: bool,
    pub hover_percent: bool,
    pub card_runtime: bool,
    pub hover_runtime: bool,
    pub experimental: bool,
    pub probe_exclusions: Vec<String>,
    pub ignored: Vec<(u16, u16)>,
    pub warn_today: bool,
    pub auto_update: bool,
    pub auto_library: bool,
    pub auto_apply_library: bool,
    pub download_update: bool,
    pub check_hours: u64,
    pub preview_updates: bool,
    pub idle_minutes: u32,
    pub language: Option<String>,
    pub devices: BTreeMap<String, Preference>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            playstation_full_reports: false,
            interval: 60,
            adaptive_poll: true,
            levels: DEFAULT_LEVELS,
            low_alerts: true,
            system_notifications: false,
            full: true,
            record: true,
            dark: Some(false),
            theme_dark: "onyx".into(),
            theme_light: "snow".into(),
            motion: "auto".into(),
            card_layouts: String::new(),
            tray_mode: "single".into(),
            tray_auto_show: true,
            tray_style: "classic".into(),
            tray_symbol_color: None,
            tray_digit_color: None,
            tray_color: "#22c55e".into(),
            tray_focus: None,
            single_tray_layout: None,
            single_tray_image: None,
            device_tray_style: "halo".into(),
            device_tray_symbol_color: None,
            device_tray_digit_color: None,
            device_tray_color: "#58a6ff".into(),
            device_tray_layout: None,
            device_tray_image: None,
            show_offline_icons: true,
            show_sleeping_icons: true,
            dock_enabled: false,
            dock_size: "normal".into(),
            dock_auto: false,
            dock_gap: 4,
            dock_icon_size: 0,
            dock_halo: false,
            dock_distinguish: true,
            dock_default_style: None,
            dock_default_symbol_color: None,
            dock_default_digit_color: None,
            dock_default_color: None,
            dock_default_label: None,
            tray_ring_width: 4,
            tray_rounded_icons: true,
            dock_rounded_icons: true,
            tray_symbol_weight: 100,
            dock_symbol_weight: 100,
            dock_ring_weight: 100,
            dock_ring_width: None,
            dock_ring_symbol: 100,
            dock_ring_track: 25,
            dock_position: None,
            game_mode: "off".into(),
            game_performance: crate::idle::GamePerformance::default(),
            game_hide: true,
            game_overlay: GameOverlay::default(),
            island: BatteryIsland::default(),
            shortcuts: Shortcuts::default(),
            shortcuts_enabled: true,
            game_keys_only: false,
            quick_view: QuickView::default(),
            normal_sound: sounds::SoundProfile::default(),
            game_sound: sounds::SoundProfile::game(),
            hover: true,
            pinned: false,
            hover_locked: false,
            dock_locked: false,
            standard_portable: false,
            welcome: false,
            tray_tip: false,
            hover_percent: true,
            card_runtime: true,
            hover_runtime: true,
            experimental: false,
            probe_exclusions: vec![],
            ignored: vec![],
            warn_today: false,
            auto_update: true,
            auto_library: true,
            auto_apply_library: true,
            download_update: false,
            check_hours: 24,
            preview_updates: false,
            idle_minutes: 0,
            language: None,
            devices: Default::default(),
        }
    }
}
impl Settings {
    fn location(&self, d: &Device) -> DisplayLocation {
        self.devices
            .get(&d.key)
            .map(|p| p.display_location)
            .unwrap_or_default()
    }

    /// Shell presentation only. Keep monitoring, alerts, history and the
    /// overview independent of temporary connection or sleep transitions.
    pub fn icons_visible(&self, d: &Device) -> bool {
        let pref = self.devices.get(&d.key);
        if pref.is_some_and(|p| p.hidden) {
            return false;
        }
        // A disconnected receiver may also mark the device asleep. A brief
        // sleep hold still appears connected, matching the UI snapshot.
        if !d.connected {
            pref.and_then(|p| p.show_offline_icons)
                .unwrap_or(self.show_offline_icons)
        } else if d.sleeping_for_display() && !d.holding() {
            pref.and_then(|p| p.show_sleeping_icons)
                .unwrap_or(self.show_sleeping_icons)
        } else {
            true
        }
    }

    pub fn in_tray(&self, d: &Device) -> bool {
        self.icons_visible(d) && self.location(d) != DisplayLocation::Taskbar
    }

    /// Placement decides membership. Only the selected mode decides the
    /// number of icons, regardless of any saved per-device artwork.
    pub fn shares_tray_icon(&self, d: &Device) -> bool {
        self.tray_mode != "device" && self.in_tray(d)
    }

    pub fn valid_tray_defaults(&self) -> bool {
        let design = |layout: Option<&IconLayout>, image: Option<&str>| {
            image.is_none_or(valid_icon_image)
                && layout.is_none_or(|l| l.valid(false))
                && layout.is_some_and(IconLayout::needs_image) == image.is_some()
        };
        matches!(self.tray_mode.as_str(), "single" | "device")
            && valid_icon_style(&self.tray_style)
            && valid_icon_style(&self.device_tray_style)
            && self
                .dock_default_style
                .as_deref()
                .is_none_or(valid_dock_style)
            && self
                .dock_default_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && matches!(
                self.dock_default_label.as_deref(),
                None | Some("icon" | "value" | "name")
            )
            && self
                .tray_symbol_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .tray_digit_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .device_tray_symbol_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .device_tray_digit_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .dock_default_symbol_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && self
                .dock_default_digit_color
                .as_deref()
                .is_none_or(icon_layout::color)
            && icon_layout::color(&self.tray_color)
            && icon_layout::color(&self.device_tray_color)
            && self.tray_focus.as_deref().is_none_or(|k| {
                !k.trim().is_empty() && k.len() <= 4096 && !k.chars().any(char::is_control)
            })
            && design(
                self.single_tray_layout.as_deref(),
                self.single_tray_image.as_deref(),
            )
            && design(
                self.device_tray_layout.as_deref(),
                self.device_tray_image.as_deref(),
            )
    }

    pub fn on_taskbar(&self, d: &Device) -> bool {
        self.icons_visible(d)
            && match self.location(d) {
                DisplayLocation::Default => self.dock_enabled,
                DisplayLocation::Tray => false,
                DisplayLocation::Taskbar | DisplayLocation::Both => true,
            }
    }

    /// A device-specific mute affects notifications only. The meter still
    /// uses the user's global levels for a muted device.
    pub fn display_levels(&self, key: &str) -> [i32; 3] {
        self.devices
            .get(key)
            .and_then(|p| p.levels)
            .filter(|levels| *levels != [0; 3])
            .unwrap_or(self.levels)
    }

    /// Serde defaults intentionally retain the behaviour of older partial files.
    /// The interactive installer may have written just the selected language.
    pub fn first_run() -> Self {
        let mut s = Self {
            standard_portable: true,
            welcome: true,
            tray_tip: true,
            game_mode: "auto".into(),
            show_offline_icons: false,
            ..Self::default()
        };
        s.normal_sound.soften = true;
        s.game_overlay.edge = false;
        s.island.enabled = true;
        s.island.visibility = "events".into();
        s.island.hover_ms = 250;
        s.island.show_offline = false;
        for event in ["low", "full", "likely_full"] {
            s.normal_sound
                .event_tones
                .insert(event.into(), "mute".into());
        }
        s
    }

    fn read_from(dir: &Path) -> io::Result<Self> {
        Self::load_preferences(dir).map(|(settings, _)| settings)
    }

    pub fn valid_dock_metrics(&self) -> bool {
        matches!(self.dock_icon_size, 0 | 16..=40)
            && self.dock_gap <= 32
            && self.dock_ring_width.is_none_or(|w| (3..=10).contains(&w))
            && (45..=150).contains(&self.dock_ring_weight)
            && (3..=10).contains(&self.tray_ring_width)
            && (70..=150).contains(&self.tray_symbol_weight)
            && (70..=150).contains(&self.dock_symbol_weight)
            && (75..=110).contains(&self.dock_ring_symbol)
            && (10..=75).contains(&self.dock_ring_track)
    }

    fn load_preferences(dir: &Path) -> io::Result<(Self, bool)> {
        let mut initialize = false;
        let path = dir.join("settings.json");
        let mut s: Self = match fs::read(&path) {
            Ok(bytes) => {
                if bytes.len() < 512
                    && let Ok(map) =
                        serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&bytes)
                    && map.keys().all(|key| key == "language")
                    && !dir.join("history.json").exists()
                    && !dir.join("status.json").exists()
                {
                    initialize = true;
                    let mut fresh = Self::first_run();
                    fresh.language = serde_json::from_slice::<Self>(&bytes)
                        .map_err(io::Error::other)?
                        .language;
                    fresh
                } else {
                    serde_json::from_slice(&bytes).map_err(io::Error::other)?
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if dir.join("history.json").exists() || dir.join("status.json").exists() {
                    Self::default()
                } else {
                    initialize = true;
                    Self::first_run()
                }
            }
            Err(e) => return Err(e),
        };
        s.dock_ring_width = s.dock_ring_width.filter(|w| (3..=10).contains(w));
        if !(3..=10).contains(&s.tray_ring_width) {
            s.tray_ring_width = 4;
        }
        for weight in [&mut s.tray_symbol_weight, &mut s.dock_symbol_weight] {
            if !(70..=150).contains(weight) {
                *weight = 100;
            }
        }
        s.dock_default_style = s.dock_default_style.filter(|style| valid_dock_style(style));
        s.dock_default_color = s
            .dock_default_color
            .filter(|color| icon_layout::color(color));
        s.dock_default_label = s
            .dock_default_label
            .filter(|label| matches!(label.as_str(), "icon" | "value" | "name"));
        if !s.valid_dock_metrics() {
            let defaults = Self::default();
            s.dock_icon_size = defaults.dock_icon_size;
            s.dock_gap = defaults.dock_gap;
            s.dock_ring_weight = defaults.dock_ring_weight;
            s.dock_ring_symbol = defaults.dock_ring_symbol;
            s.dock_ring_track = defaults.dock_ring_track;
        }
        if !s.normal_sound.valid() {
            s.normal_sound = Default::default();
        }
        if !s.game_sound.valid_game() {
            s.game_sound = sounds::SoundProfile::game();
        }
        for pref in s.devices.values_mut() {
            icon_layout::restore_artwork(&mut pref.tray_layout, &mut pref.tray_image, true);
            icon_layout::restore_artwork(&mut pref.dock_layout, &mut pref.dock_image, true);
            pref.restore_sounds();
        }
        if !s.game_overlay.valid() {
            s.game_overlay = GameOverlay::default();
        }
        if !s.shortcuts.valid(s.game_overlay.shortcut.as_deref()) {
            s.shortcuts = Shortcuts::default();
        }
        let defaults = Self::default();
        if !valid_icon_style(&s.tray_style) {
            s.tray_style = defaults.tray_style.clone();
        }
        for ink in [
            &mut s.tray_symbol_color,
            &mut s.tray_digit_color,
            &mut s.device_tray_symbol_color,
            &mut s.device_tray_digit_color,
            &mut s.dock_default_symbol_color,
            &mut s.dock_default_digit_color,
        ] {
            if ink.as_deref().is_some_and(|v| !icon_layout::color(v)) {
                *ink = None;
            }
        }
        if !icon_layout::color(&s.tray_color) {
            s.tray_color = defaults.tray_color.clone();
        }
        if !matches!(s.motion.as_str(), "auto" | "full" | "reduced" | "off") {
            s.motion = defaults.motion.clone();
        }
        let migrate = s.tray_mode == "device"
            || s.tray_style != defaults.tray_style
            || s.tray_color != defaults.tray_color;
        if !valid_icon_style(&s.device_tray_style) {
            s.device_tray_style = if migrate {
                s.tray_style.clone()
            } else {
                defaults.device_tray_style
            };
        }
        if !icon_layout::color(&s.device_tray_color) {
            s.device_tray_color = if migrate {
                s.tray_color.clone()
            } else {
                defaults.device_tray_color
            };
        }
        for (layout, image) in [
            (&mut s.single_tray_layout, &mut s.single_tray_image),
            (&mut s.device_tray_layout, &mut s.device_tray_image),
        ] {
            icon_layout::restore_artwork(layout, image, false);
        }
        initialize |= hover_defaults::upgrade(&mut s.card_layouts, s.hover_percent);
        Ok((s, initialize))
    }
    pub fn load_current() -> Self {
        Self::read_from(&data_dir()).unwrap_or_default()
    }
    /// The installer runs after the monitor has stopped. Merge just the
    /// selected language into the latest file, including unknown settings.
    pub fn save_language(dir: &Path, language: Option<&str>) -> io::Result<()> {
        let path = dir.join("settings.json");
        let mut fields: serde_json::Map<String, serde_json::Value> = load(&path)?;
        let next = serde_json::json!(language);
        if fields.get("language").unwrap_or(&serde_json::Value::Null) == &next {
            return Ok(());
        }
        fields.insert("language".into(), next);
        save(&path, &fields)
    }

    pub fn configure_drivers(&self) {
        {
            crate::hid::traffic::configure(self);
            crate::hid::playstation::enable(self.playstation_full_reports);
            crate::hid::ignore(&self.ignored);
            crate::hid::access::configure(&self.probe_exclusions);
            crate::hid::set_experimental(self.experimental || crate::TRY.get() == Some(&true));
        }
    }

    pub fn pref(&self, key: &str) -> Preference {
        self.devices.get(key).cloned().unwrap_or_default()
    }
    pub fn edit(&mut self, key: &str) -> &mut Preference {
        self.devices.entry(key.to_owned()).or_default()
    }
    pub fn name<'a>(&'a self, device: &'a Device) -> &'a str {
        self.devices
            .get(&device.key)
            .map(|p| p.alias.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if device.key == crate::windows_devices::host::KEY {
                    static DEFAULT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
                    let locale = self
                        .language
                        .as_deref()
                        .unwrap_or_else(|| DEFAULT.get_or_init(crate::localize::system));
                    return crate::localize::translate(locale, "本机电池", "System battery");
                }
                &device.name
            })
    }
    pub fn visible(&self, d: &Device) -> bool {
        crate::hid::custom::native::visible(d)
            && !self.devices.get(&d.key).is_some_and(|p| p.hidden)
    }
}

/// Any live, discharging cell with an independent low flag. Cached readings
/// must not turn an old flag into a warning on wake.
pub fn hardware_warning(d: &Device) -> bool {
    d.current_batteries().any(|reading| reading.hardware_low)
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("BatteryHub-Rust")
}

fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e),
    }
}

pub(crate) fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?
    }
    use std::{
        io::Write,
        sync::atomic::{AtomicU64, Ordering},
    };
    static SEQ: AtomicU64 = AtomicU64::new(0);
    // Each writer owns its temporary file, including when two saves overlap.
    let (tmp, mut file) = loop {
        let nonce = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}.{nonce}.tmp", std::process::id()));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = file.write_all(&data);
    drop(file);
    let result = result.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

const STUDY: &str = "battery-study.json";
pub(crate) fn read_study(dir: &Path) -> crate::battery::Study {
    let path = dir.join(STUDY);
    if !path.metadata().is_ok_and(|m| m.len() <= 8 * 1024 * 1024) {
        return Default::default();
    }
    let mut study: crate::battery::Study = load(&path).unwrap_or_default();
    study.prune(Utc::now().timestamp());
    study
}
/// CLI --watch owns a private sequence of complete inventories. Use the
/// same zero gate as the desktop without writing settings, history or alerts.
#[derive(Default)]
pub(crate) struct ScanGauges(BTreeMap<String, (Device, initial::Pending, i64)>);
impl ScanGauges {
    pub(crate) fn deferred_inventory(&self, source: crate::InventorySource) -> Vec<Device> {
        self.0
            .values()
            .filter(|(d, ..)| source.owns(d))
            .map(|(d, ..)| {
                let mut stale = d.clone();
                stale.replayed = true;
                stale.poll_deferred = true;
                stale
            })
            .collect()
    }
    pub(crate) fn apply(
        &mut self,
        devices: &mut [Device],
        now: i64,
        tracker: &mut crate::battery::Tracker,
    ) {
        let mut next = BTreeMap::new();
        for d in devices {
            let mut old = self.0.remove(&d.key).filter(|(before, ..)| {
                (d.poll_deferred
                    && d.library_id.is_none()
                    && d.usb_id.is_none()
                    && d.input_id.is_none()
                    && d.battery_identity.is_none())
                    || same_route(before, d)
            });
            if let Some((before, pending, ..)) = &old
                && before.poll_deferred
                && !d.replayed
                && !initial::confirms_low(d, Some(pending))
                && let (Some(prev), Some(new)) = (&before.reception, &d.reception)
            {
                if new.no_new_gauge(&prev.samples) {
                    d.replayed = true;
                } else if d.live() && d.batteries.len() > 1 {
                    d.merge_interrupted_parts(prev, false);
                }
            }
            if !d.replayed
                && let Some((before, ..)) = old.as_mut()
                && duplicate_report(d, before)
            {
                before.reception.clone_from(&d.reception);
                d.replayed = true;
            }
            if d.replayed {
                // A replay can still carry the raw, unscreened first zero.
                // Never confirm it or count it as a new observation.
                if let Some(mut state) = old {
                    let deferred = d.poll_deferred;
                    if deferred && !state.0.poll_deferred {
                        tracker.interrupt(&state.0);
                        if state.0.live() {
                            state.0.cached_at = Some(state.2);
                        }
                        clear_deferred_telemetry(&mut state.0);
                        state.0.poll_deferred = true;
                    }
                    d.clone_from(&state.0);
                    d.poll_deferred = deferred;
                    d.replayed = true;
                    if d.live() {
                        d.cached_at = Some(state.2);
                    }
                    next.insert(d.key.clone(), state);
                } else {
                    d.percent = -1;
                    d.level.clear();
                    d.detail.clear();
                    clear_telemetry(d);
                }
                continue;
            }
            let (old, pending, at) = match old {
                Some((before, pending, at)) => (Some(before), pending, Some(at)),
                _ => (None, initial::Pending::new(), None),
            };
            let waiting = initial::screen(d, old.as_ref(), pending, now);
            adjust_scan(tracker, d, now);
            if d.live() || d.current_battery_report() || !waiting.is_empty() {
                let measured = gauge_time(
                    d,
                    now,
                    at.filter(|_| old.as_ref().is_some_and(|o| same_single_gauge(o, d))),
                )
                .unwrap_or(now);
                next.insert(d.key.clone(), (d.clone(), waiting, measured));
            }
        }
        self.0 = next;
    }
}

// Both desktop and --watch can see the same stamped packet in multiple
// inventories. Preserve status changes without counting another gauge.
fn duplicate_report(d: &mut Device, old: &Device) -> bool {
    if old.connected != d.connected
        || old.asleep != d.asleep
        || old.cached_at.is_some()
        || !same_route(old, d)
        || d.reception
            .as_ref()
            .is_none_or(|new| new.samples.is_empty())
    {
        return false;
    }
    let Some(previous) = &old.reception else {
        return false;
    };
    if !d.merge_power_patch(old) {
        d.replayed = true;
        return false;
    }
    d.reception
        .as_mut()
        .is_some_and(|new| new.mark_repeats(previous))
        && old.charging == d.charging
        && old.full == d.full
        && old.full_signal == d.full_signal
        && old.low_signal == d.low_signal
        && old.batteries.len() == d.batteries.len()
        && old.batteries.iter().zip(&d.batteries).all(|(a, b)| {
            a.name == b.name
                && a.charging == b.charging
                && a.online == b.online
                && a.full == b.full
                && a.full_signal == b.full_signal
                && a.low_signal == b.low_signal
                && a.status == b.status
                && a.muted == b.muted
        })
}

fn same_route(a: &Device, b: &Device) -> bool {
    a.usb_id == b.usb_id
        && a.input_id == b.input_id
        && a.library_id == b.library_id
        && !crate::hid::distinct_identity(a, b)
}

/// Cold scans share measurement evidence with the desktop, but never write
/// to the desktop's files or backfill devices absent from the USB inventory.
pub(crate) fn scan_tracker(devices: &[Device], now: i64) -> crate::battery::Tracker {
    let mut tracker = crate::battery::Tracker::default();
    if Settings::load_current().record {
        tracker.study = read_study(&data_dir());
        tracker.study.retain_scan_matches(devices, now);
    }
    tracker
}
pub(crate) fn adjust_scan(tracker: &mut crate::battery::Tracker, d: &mut Device, now: i64) {
    if (d.radio_silent || (d.connected && d.asleep))
        && let Some((percent, time)) = tracker.study.last_verified(d, now)
    {
        LastReading {
            percent,
            level: String::new(),
            time: Some(time),
        }
        .restore_quiet(d, now);
    }
    if !d.connected && !d.radio_silent && !d.replayed {
        tracker.forget(&d.key);
    } else {
        tracker.adjust(d, now);
    }
}
pub fn battery_study() -> serde_json::Value {
    read_study(&data_dir()).report()
}

/// A failed response is never a fresh reading. Keep stale levels only until the
/// relevant driver's grace interval expires, even across multiple missed polls.
#[derive(Default)]
pub struct Cache(BTreeMap<String, (i64, Device, i64)>);

pub fn normalize(devices: Vec<Device>) -> Vec<Device> {
    normalize_rows(devices, false)
}

fn normalize_rows(devices: Vec<Device>, from_disk: bool) -> Vec<Device> {
    let mut seen = BTreeMap::<String, usize>::new();
    let mut out = Vec::<Device>::new();
    for mut d in devices {
        crate::hid::custom::native::apply(&mut d);
        if d.key.is_empty() || !crate::hid::custom::native::visible(&d) {
            continue;
        }
        if !(0..=100).contains(&d.percent) {
            if d.percent != -1 {
                d.charging = false
            }
            d.percent = -1
        }
        // Drivers can report residual cell bytes together with sleep or
        // disconnect. Scrub before ranking and caching, even on a cold start
        // or after the last cache entry has expired.
        if d.asleep || !d.connected || d.radio_silent || d.no_response {
            // Old saved rows may contain a legitimate last percentage without
            // a timestamp. An unavailable hardware packet has no such proof.
            if !from_disk && !d.cached_property && d.cached_at.is_none() {
                d.percent = -1;
                d.level.clear();
            }
            clear_telemetry(&mut d);
        }
        if d.name.trim().is_empty() {
            d.name = d.kind.clone()
        }
        let via = connection_label(&d.via);
        if via != d.via {
            d.via = via.into();
        }
        if let Some(&i) = seen.get(&d.key) {
            let rank = |row: &Device| {
                (
                    !row.receiver_only,
                    !row.replayed,
                    row.current_battery_report(),
                    row.live(),
                    row.fresh_charge_only(),
                    row.connected,
                    !row.asleep,
                )
            };
            let prior = &out[i];
            // Arrival order is not observation order. Break ties only for
            // comparable endpoints, never across different rules or clocks.
            let fresher = || {
                if d.library_id != prior.library_id
                    || d.input_id != prior.input_id
                    || d.usb_id != prior.usb_id
                    || d.battery_identity != prior.battery_identity
                {
                    return false;
                }
                if d.current_battery_report() {
                    return matches!((&prior.reception, &d.reception), (Some(a), Some(b))
                        if b.dominates(a));
                }
                let dated = |row: &Device| row.cached_at.filter(|_| row.percent >= 0);
                dated(&d).is_some() && prior.cached_at.is_some() && dated(&d) > dated(prior)
            };
            if rank(&d) > rank(prior)
                || (rank(&d) == rank(prior)
                    && (fresher()
                        || (d.current_battery_report()
                            && !d.replayed
                            && same_route(&d, prior)
                            && d.battery_identity == prior.battery_identity
                            && d.join_crossed_clocks(prior))))
            {
                out[i] = d;
            }
        } else {
            seen.insert(d.key.clone(), out.len());
            out.push(d);
        }
    }
    out
}

// Keep small inventories allocation-free. Large batches used to search all
// rows again for every callback, replay, and retained profile.
struct Positions(Option<std::collections::HashMap<String, usize>>);
impl Positions {
    fn new(rows: &[Device]) -> Self {
        Self((rows.len() > 8).then(|| {
            rows.iter()
                .enumerate()
                .map(|(i, d)| (d.key.clone(), i))
                .collect()
        }))
    }
    fn find(&self, rows: &[Device], key: &str) -> Option<usize> {
        match &self.0 {
            Some(index) => index.get(key).copied(),
            None => rows.iter().position(|d| d.key == key),
        }
    }
}

fn same_single_gauge(old: &Device, d: &Device) -> bool {
    old.percent == d.percent
        && old.level == d.level
        && match (&old.batteries[..], &d.batteries[..]) {
            ([], []) => true,
            ([a], [b]) => a.name == b.name,
            _ => false,
        }
}

// A multi-cell packet can refresh a different battery while retaining
// the displayed minimum. Only a newly observed contributor renews its age.
// When selection switches to a retained cell, use that cell's own timestamp.
fn gauge_time(d: &Device, now: i64, previous: Option<i64>) -> Option<i64> {
    let Some(r) = &d.reception else {
        return Some(now);
    };
    if d.status_only() && (d.batteries.is_empty() || previous.is_some()) {
        return previous;
    }
    if d.batteries.is_empty() {
        return Some(now);
    }
    let case_only = d.battery_summary == crate::BatterySummary::DischargingBuds
        && !d.batteries.iter().any(|c| d.contributes(c));
    let mut retained = None;
    for cell in d.batteries.iter().filter(|c| {
        (d.contributes(c) || (case_only && c.reporting() && c.name == "Case"))
            && c.percent == d.percent
            && c.charging == d.charging
            && c.level == d.level
    }) {
        let Some(s) = r.samples.iter().find(|s| s.name == cell.name) else {
            return Some(now);
        };
        if !s.repeated {
            return Some(now);
        }
        retained = retained.max(Some(s.at.min(now)));
    }
    retained.or(if d.status_only() { previous } else { Some(now) })
}

#[test]
fn paused_monitor_keeps_only_remaining_grace_without_redating_a_reading() {
    let mut cache = Cache::default();
    let d = Device {
        key: "battery".into(),
        grace_sec: 60,
        ..Default::default()
    };
    cache.0.insert(d.key.clone(), (100, d, 10));
    cache.retain_with_grace(3760, 3610);
    assert_eq!(cache.0["battery"].0, 100);
    cache.retain_with_grace(3761, 3610);
    assert!(cache.0.is_empty());
}

impl Cache {
    fn retain_with_grace(&mut self, now: i64, paused: i64) {
        self.0.retain(|_, (at, d, baseline)| {
            let credit = if d.key == crate::windows_devices::host::KEY {
                0
            } else {
                paused.saturating_sub(*baseline).max(0)
            };
            now >= *at
                && now.saturating_sub(*at).saturating_sub(credit)
                    <= i64::from(d.grace_sec.min(86400))
        });
    }
    pub fn update(&mut self, devices: Vec<Device>, now: i64) -> Vec<Device> {
        self.update_normalized(normalize(devices), now)
    }
    fn update_normalized(&mut self, mut out: Vec<Device>, now: i64) -> Vec<Device> {
        self.retain_with_grace(now, crate::screen::paused_seconds());
        for d in &mut out {
            if d.live() && d.grace_sec > 0 {
                let measured = gauge_time(
                    d,
                    now,
                    self.0
                        .get(&d.key)
                        .filter(|(_, old, _)| same_single_gauge(old, d))
                        .map(|(at, ..)| *at),
                );
                if let Some(at) = measured.filter(|&at| {
                    (0..=i64::from(d.grace_sec.min(86400))).contains(&now.saturating_sub(at))
                }) {
                    self.0.insert(
                        d.key.clone(),
                        (at, d.clone(), crate::screen::paused_seconds()),
                    );
                } else {
                    self.0.remove(&d.key);
                }
            } else if !d.connected
                || d.live()
                || d.current_battery_report()
                || self
                    .0
                    .get(&d.key)
                    .is_some_and(|(_, old, _)| crate::hid::distinct_identity(old, d))
            {
                // A summary can exclude the only responding part. A previous
                // aggregate must never overwrite or disconnect that live cell.
                self.0.remove(&d.key);
            } else if let Some((time, old, _)) = self.0.get(&d.key) {
                // Preserve the driver's link state. In particular, a Keychron
                // B2 online reply is authoritative even when A4 times out.
                // A fresh power-source report can carry its own dated level.
                // Keep that timestamp and charge bit, never the old telemetry.
                let reported = d.cached_at.is_some()
                    && d.usb_id.is_some()
                    && !d.asleep
                    && !d.replayed
                    && d.percent >= 0;
                let charge_only = d.fresh_charge_only();
                let charging = reported && d.charging || charge_only;
                if !reported {
                    d.percent = old.percent;
                    d.level.clone_from(&old.level);
                    d.cached_at = Some(*time);
                }
                clear_telemetry(d);
                d.charging = charging;
                d.charge_with_retained_level = charge_only;
            }
        }
        let present: HashSet<_> = out.iter().map(|d| d.key.as_str()).collect();
        let mut absent = Vec::new();
        for (key, (time, old, _)) in &self.0 {
            if !present.contains(key.as_str()) {
                let mut stale = old.clone();
                stale.cached_at = Some(*time);
                stale.asleep = true;
                stale.no_response = true;
                stale.detail.clear();
                clear_telemetry(&mut stale);
                absent.push(stale);
            }
        }
        out.extend(absent);
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Standard,
    Scheduled,
    Custom,
    SystemPower,
}
impl Feed {
    pub fn of(key: &str) -> Self {
        if key == crate::windows_devices::host::KEY {
            Self::SystemPower
        } else if crate::hid::scheduled_key(key) {
            Self::Scheduled
        } else if key.starts_with("custom:") {
            Self::Custom
        } else {
            Self::Standard
        }
    }
}
const SLEEP_HOLD_SEC: i64 = 60;

impl Device {
    // Keep one immutable frame across consecutive skips. The observation
    // itself must still be retired for alerts, learning, history and exports.
    fn retain_display(&mut self) {
        if self.retained_display.is_none()
            && self.live()
            && self.current_battery_report()
            && !self.holding()
            && !self.receiver_only
            && self.pending_until.is_none()
        {
            self.retained_display = Some(std::sync::Arc::new(self.clone()));
        }
    }

    /// Display only. Consumers deciding whether to poll, notify or log
    /// must always use the original device and its actual observation time.
    pub fn presentation(&self) -> &Self {
        if let Some(previous) = self.retained_display.as_deref()
            && self.poll_deferred
            && self.connected
            && !self.asleep
            && !self.radio_silent
            && !self.no_response
            && !self.inventory_incomplete
            && !self.receiver_only
            && !self.cached_property
            && self.pending_until.is_none()
            && self.cached_at.is_some_and(|at| at > 0)
            && previous.key == self.key
            && previous.percent == self.percent
            && previous.level == self.level
            && previous.live()
            && previous.current_battery_report()
            && same_route(previous, self)
        {
            previous
        } else {
            self
        }
    }

    /// We deliberately stopped polling an established link. A passive power
    /// event may still update its status, never the age of the retained level.
    pub fn idle_retained(&self) -> bool {
        self.idle_guarded
            && self.poll_deferred
            && self.connected
            && !self.asleep
            && !self.radio_silent
            && !self.no_response
            && !self.inventory_incomplete
            && self.cached_at.is_some()
    }
}

fn disconnect(mut d: Device) -> Device {
    d.retained_display = None;
    d.idle_guarded = false;
    d.sleep_hold_until = None;
    d.pending_until = None;
    d.connected = false;
    d.asleep = false;
    clear_telemetry(&mut d);
    d
}

fn clear_deferred_telemetry(d: &mut Device) {
    d.batteries.clear();
    d.detail.clear();
    clear_telemetry(d);
}

fn clear_telemetry(d: &mut Device) {
    d.charge_with_retained_level = false;
    if !d.connected
        && let Some(r) = &mut d.reception
    {
        r.state = "disconnected".into();
    }
    d.millivolts = 0;
    d.full_signal = false;
    d.low_signal = false;
    d.full = false;
    d.inferred_full = false;
    d.charging = false;
    d.system_power = None;
    for cell in &mut d.batteries {
        cell.online = false;
        cell.charging = false;
        cell.muted = false;
        cell.full = false;
        cell.inferred_full = false;
        cell.millivolts = 0;
        cell.full_signal = false;
        cell.low_signal = false;
        cell.status.clear();
    }
}

// Independent of the short poll grace period. Only the aggregate reading
// survives a power-off, never the previous radio or charging state.
struct LastReading {
    percent: i32,
    level: String,
    time: Option<i64>,
}

impl LastReading {
    // The USB endpoint answered; it cannot distinguish idle radio from
    // power-off. Never treat this as a new sample or prolong the grace period.
    fn restore_quiet(&self, d: &mut Device, now: i64) {
        let quiet = (d.radio_silent && !d.connected) || (d.connected && d.asleep && d.percent < 0);
        let grace = match d.grace_sec {
            0 => 1800,
            seconds => i64::from(seconds.min(1800)),
        };
        if !quiet
            || d.replayed
            || d.input_id.or(d.usb_id).is_none()
            || !(0..=100).contains(&self.percent)
            || !self
                .time
                .is_some_and(|t| (0..grace).contains(&now.saturating_sub(t)))
        {
            return;
        }
        self.restore(d);
        // An open listener says nothing about the radio link or sleep.
        if d.receiver_only {
            return;
        }
        d.connected = true;
        d.asleep = true;
        d.charging = false;
        d.full = false;
        d.inferred_full = false;
        d.full_signal = false;
        d.low_signal = false;
        d.detail.clear();
        d.millivolts = 0;
        d.batteries.clear();
    }

    fn restore(&self, d: &mut Device) {
        d.charge_with_retained_level = self.time.is_some() && d.fresh_charge_only();
        d.percent = self.percent;
        d.level.clone_from(&self.level);
        d.cached_at = self.time;
    }
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconChannel {
    Tray,
    Taskbar,
}

impl IconChannel {
    fn customized(self, p: &Preference) -> bool {
        match self {
            Self::Tray => p.has_tray_design(),
            Self::Taskbar => {
                p.dock_style.is_some()
                    || p.dock_symbol_color.is_some()
                    || p.dock_digit_color.is_some()
                    || p.dock_color.is_some()
                    || p.dock_icon.is_some()
                    || p.dock_image.is_some()
                    || p.dock_layout.is_some()
                    || p.dock_size.is_some()
                    || p.dock_label.is_some()
            }
        }
    }

    pub fn count(self, settings: &Settings) -> usize {
        settings
            .devices
            .values()
            .filter(|p| self.customized(p))
            .count()
    }

    fn reset(self, p: &mut Preference) {
        match self {
            Self::Tray => {
                p.tray_style = None;
                p.tray_symbol_color = None;
                p.tray_digit_color = None;
                p.tray_color = None;
                p.tray_icon = None;
                p.tray_image = None;
                p.tray_layout = None;
            }
            Self::Taskbar => {
                p.dock_style = None;
                p.dock_symbol_color = None;
                p.dock_digit_color = None;
                p.dock_color = None;
                p.dock_icon = None;
                p.dock_image = None;
                p.dock_layout = None;
                p.dock_size = None;
                p.dock_label = None;
            }
        }
    }
}

#[derive(Default)]
struct CustomWake {
    retry_at: Option<Instant>,
    retries: usize,
}

#[derive(Default)]
pub struct Monitor {
    pairings: pairing::Links,
    last: BTreeMap<String, LastReading>,
    initial_zeros: BTreeMap<String, initial::Pending>,
    // Only retain a comparison marker across interruptions, never copy the
    // entire device on each poll. This also covers unconfirmed initial zeros.
    interrupted: BTreeMap<String, crate::windows_devices::Reception>,
    // Keep this bounded cutoff after one part returns. Another may still
    // deliver a callback from before Forget.
    retired_at: BTreeMap<String, i64>,
    pub settings: Settings,
    pub devices: Vec<Device>,
    pub history: History,
    history_epoch: Option<u64>,
    pub updated: i64,
    pub demo: bool,
    pub error: Option<String>,
    dir: Option<PathBuf>,
    cache: [Cache; 4],
    charge: crate::battery::Tracker,
    study_saved: i64,
    // Per poller and device. A different poller or a cached response must
    // never count as confirmation that a previously active device went away.
    checking: [BTreeMap<String, i64>; 4],
    observed_inputs: HashSet<String>,
    // Only a real online reply without a gauge can arm an input follow-up.
    // A cached level restored for display is not evidence of recovery.
    level_wakes: BTreeMap<String, links::LevelWake>,
    // Fast retries are only warranted after conflicting activity and link
    // reports, not for every keyboard that sends battery levels infrequently.
    link_retries: HashSet<String>,
    // A custom poll or a passive patch can see Raw Input before the standard
    // poller does. Latch the first wake separately from ongoing link retries.
    link_wakes: HashSet<String>,
    // Custom rules run on a separate worker. Keep their input requests out
    // of LinkSchedule, which only plans standard inventory follow-ups.
    custom_wakes: BTreeMap<String, CustomWake>,
    settings_dirty: bool,
    purge_learning: bool,
    catalog_dirty: bool,
    reading_revision: u64,
    alerts: Alerts,
    dirty: bool,
    warned: BTreeMap<String, i64>,
}
impl Monitor {
    pub fn open(demo: bool) -> Self {
        if demo {
            let mut m = Self {
                demo: true,
                ..Default::default()
            };
            m.devices = crate::demo();
            for d in &mut m.devices {
                if d.kind == "gamepad" {
                    d.connected = false;
                    d.charging = false;
                }
            }
            m.devices.push(Device {
                key: "lark:a2:demo".into(),
                kind: "microphone".into(),
                name: "Hollyland LARK A2".into(),
                via: crate::hid::WIRELESS.into(),
                percent: 63,
                batteries: vec![
                    crate::Component {
                        name: "TX1".into(),
                        percent: 96,
                        ..Default::default()
                    },
                    crate::Component {
                        name: "TX2".into(),
                        percent: 63,
                        muted: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            m.devices.push(Device {
                key: "demo:keyboard2".into(),
                kind: "keyboard".into(),
                name: "Keychron Q10 Max".into(),
                via: crate::hid::WIRELESS.into(),
                percent: 75,
                asleep: true,
                ..Default::default()
            });
            m.persist(false);
            m.updated = Utc::now().timestamp();
            m.history = History::demo(&m.devices, m.updated);
            return m;
        }
        let dir = data_dir();
        match Self::from_dir(dir) {
            Ok(m) => m,
            Err(e) => Self {
                error: Some(format!("Read-only · {e}")),
                ..Default::default()
            },
        }
    }

    fn from_dir(dir: PathBuf) -> io::Result<Self> {
        let (mut settings, settings_dirty) = Settings::load_preferences(&dir)?;
        settings.interval = settings.interval.clamp(5, 3600);
        let mut history: History = load(&dir.join("history.json"))?;
        let model_path = dir.join("runtime-learning.json");
        // A damaged derived model must not make the history chart unreadable.
        let models = settings.record.then(|| load(&model_path).ok()).flatten();
        let migrate = settings.record && (!model_path.exists() || models.is_none());
        if let Some(data) = models {
            history.restore_models(data);
        }
        let mut dirty = history.prune(Utc::now().timestamp()) || migrate;
        if !settings.record {
            dirty |= history.pause_all();
        }
        let (saved, pairings) = pairing::Links::read(&dir);
        let mut last = BTreeMap::new();
        let mut charge = crate::battery::Tracker::default();
        if settings.record {
            charge.study = read_study(&dir);
        }
        let mut devices = vec![];
        for saved_row in normalize_rows(saved, true).into_iter().take(512) {
            // A portable copy may be started on a different PC. Require the
            // local OS to confirm a battery before showing a saved host row.
            if saved_row.key == crate::windows_devices::host::KEY {
                continue;
            }
            let restore_single = saved_row.connected && saved_row.batteries.is_empty();
            let mut d = disconnect(saved_row);
            // Recover an empty saved row only for the same known device.
            if d.level.is_empty()
                && let Some(point) = history.last_sample(&d.key)
                && (d.percent < 0 || d.percent == point.percent)
            {
                d.percent = point.percent;
                d.cached_at.get_or_insert(point.time);
            }
            if d.percent >= 0 {
                if restore_single
                    && d.level.is_empty()
                    && let Some(t) = d.cached_at
                {
                    charge.restore(&d.key, d.percent, t);
                }
                last.insert(
                    d.key.clone(),
                    LastReading {
                        percent: d.percent,
                        level: d.level.clone(),
                        time: d.cached_at,
                    },
                );
            }
            if Feed::of(&d.key) != Feed::Custom {
                devices.push(d);
            }
        }
        let mut monitor = Self {
            pairings,
            last,
            purge_learning: !settings.record,
            settings_dirty,
            settings,
            devices,
            history,
            dir: Some(dir),
            charge,
            dirty,
            ..Default::default()
        };
        monitor.resume_pairing();
        Ok(monitor)
    }

    /// Compare before and after receive while holding the monitor lock.
    /// Avoid a second deep clone of every device just for presentation.
    pub fn reading_revision(&self) -> u64 {
        self.reading_revision
    }
    pub fn accept(&mut self, input: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        self.receive(Feed::Standard, input, now)
    }

    /// Patch only observed devices. Missing rows are not evidence of link loss.
    pub fn receive_power(&mut self, mut rows: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        let known = Positions::new(&self.devices);
        rows.retain(|row| {
            if (!row.current_battery_report() && !row.fresh_charge_only())
                || Feed::of(&row.key) != Feed::Standard
            {
                return false;
            }
            if let Some(cutoff) = self.retired_at.get(&row.key)
                && let Some(new) = &row.reception
                && !new.samples.is_empty()
                && new.samples.iter().all(|s| s.at <= *cutoff)
            {
                return false;
            }
            let Some(old) = known
                .find(&self.devices, &row.key)
                .map(|i| &self.devices[i])
            else {
                return !row.fresh_charge_only()
                    && row.input_id.is_none()
                    && row.library_id.is_some()
                    && row
                        .reception
                        .as_ref()
                        .is_some_and(|r| !r.samples.is_empty());
            };
            // A charge flag alone can update an established active route.
            // Reconnection and pairing still require an actual gauge or scan.
            if row.fresh_charge_only()
                && !(old.live() || old.fresh_charge_only() || old.idle_retained())
            {
                return false;
            }
            if !old.current_battery_report()
                && let Some(new) = &row.reception
                && !initial::confirms_low(row, self.initial_zeros.get(&row.key))
                && old
                    .reception
                    .iter()
                    .chain(self.interrupted.get(&row.key))
                    .any(|previous| new.no_new_gauge(&previous.samples))
            {
                return false;
            }
            // Only a full scan may rebind an identity, interface or rule.
            old.input_id == row.input_id
                && old.usb_id == row.usb_id
                && old.battery_identity == row.battery_identity
                && old.library_id == row.library_id
        });
        if rows.is_empty() {
            return vec![];
        }
        let observed: HashSet<_> = rows.iter().map(|row| row.key.as_str()).collect();
        let missing: Vec<_> = self
            .devices
            .iter()
            .filter(|d| Feed::of(&d.key) == Feed::Standard && !observed.contains(d.key.as_str()))
            .collect();
        rows.extend(missing.into_iter().map(|d| Device {
            key: d.key.clone(),
            replayed: true,
            ..Device::default()
        }));
        self.receive(Feed::Standard, rows, now)
    }

    fn include_detached(
        &self,
        input: &mut Vec<Device>,
        absence: impl Fn(&Device) -> crate::hid::Absence,
    ) {
        use crate::hid::Absence;
        for d in &self.devices {
            if (d.connected || d.radio_silent)
                && Feed::of(&d.key) == Feed::Standard
                // Non-input HID devices have no activity ID. Prefer the
                // physical transport over a routed child or input identity.
                && d.usb_id.or(d.input_id).is_some()
                && !input.iter().any(|row| row.key == d.key && (!row.poll_deferred || row.inventory_incomplete))
            {
                match absence(d) {
                    Absence::Unconfirmed => continue,
                    Absence::Unavailable => {
                        if let Some(row) = input.iter_mut().find(|row| row.key == d.key) {
                            row.inventory_incomplete = true;
                        } else {
                            input.push(Device::unavailable(d.key.clone()));
                        }
                        continue;
                    }
                    Absence::Removed => (),
                }
                let mut gone = disconnect(d.clone());
                gone.radio_silent = false;
                gone.receiver_only = false;
                gone.detail.clear();
                gone.millivolts = 0;
                input.push(gone);
            }
        }
    }

    /// Each poller owns its own cache and history clock. A microphone heartbeat
    /// must never renew the grace period of a sleeping keyboard or gamepad.
    pub fn receive(&mut self, feed: Feed, input: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        self.receive_with_activity(
            feed,
            input,
            now,
            crate::activity::active,
            crate::hid::traffic::idle_guarded,
        )
    }

    // All accessory workers use the same screen gate. Cut their histories once,
    // before the first reading on resume, including for a short lock/suspend.
    // The host battery continues to receive independent system power events.
    fn history_session(&mut self, epoch: u64) {
        if self
            .history_epoch
            .replace(epoch)
            .is_some_and(|old| old != epoch)
            && self.settings.record
        {
            for d in &self.devices {
                if d.connected && Feed::of(&d.key) != Feed::SystemPower {
                    self.dirty |= self
                        .history
                        .pause_device_for(&d.key, crate::history::GapReason::SystemPause);
                }
            }
        }
    }

    fn receive_with_activity(
        &mut self,
        feed: Feed,
        mut input: Vec<Device>,
        now: i64,
        active: fn(&[Device]) -> HashSet<String>,
        idle_guarded: fn(&str) -> bool,
    ) -> Vec<(Device, Alert)> {
        if self.demo {
            return vec![];
        }
        if feed != Feed::SystemPower && !crate::screen::paused() {
            self.history_session(crate::screen::epoch());
        }
        if feed == Feed::Standard {
            self.observe_pairings(&mut input);
            self.include_detached(&mut input, crate::hid::absence);
        }
        let before = self.devices.clone();
        let known = Positions::new(&before);
        let mut replayed = HashSet::new();
        let mut deferred = HashSet::new();
        let mut unavailable = HashSet::new();
        let mut simultaneous = HashSet::new();
        input.retain_mut(|d| {
            // A stale worker finishing after a rule handoff cannot become
            // a second owner or deliver events into another feed's cache.
            if Feed::of(&d.key) != feed {
                return false;
            }
            // Inventory workers can finish after the link was lost or forgotten.
            // A recent scan completion is not proof of a recent measurement.
            if feed == Feed::Standard
                && d.current_battery_report()
                && let Some(new) = &d.reception
                && !new.samples.is_empty()
            {
                let old = known.find(&self.devices, &d.key).map(|i| &self.devices[i]);
                if self
                    .retired_at
                    .get(&d.key)
                    .is_some_and(|cutoff| new.samples.iter().all(|s| s.at <= *cutoff))
                {
                    if old.is_some() {
                        replayed.insert(d.key.clone());
                    }
                    return false;
                }
                if let Some(old) = old
                    && !old.current_battery_report()
                    && same_route(old, d)
                    && !initial::confirms_low(d, self.initial_zeros.get(&d.key))
                    && old
                        .reception
                        .iter()
                        .chain(self.interrupted.get(&d.key))
                        .any(|r| {
                            new.replays_interrupted(
                                r,
                                now,
                                old.poll_deferred && !d.low_signal && !d.full_signal,
                            )
                        })
                {
                    d.replayed = true;
                }
            }
            // Connection and diagnostics may change independently of the
            // sample. Do not learn, notify or lengthen grace from cached data.
            if let Some(old) = known
                .find(&self.devices, &d.key)
                .map(|i| &mut self.devices[i])
                && duplicate_report(d, old)
            {
                // A fresh duplicate is not another sample, but a deferral
                // in the same batch cannot demote it either.
                if !d.replayed
                    && old.current_battery_report()
                    && d.reception
                        .as_ref()
                        .is_some_and(|new| new.samples.iter().any(|s| s.at == now))
                {
                    simultaneous.insert(d.key.clone());
                }
                old.reception.clone_from(&d.reception);
                d.replayed = true;
            }
            if !d.replayed {
                return true;
            }
            if let Some(index) = known.find(&self.devices, &d.key) {
                let old = &mut self.devices[index];
                if feed == Feed::Standard
                    && d.recheck_at.is_some()
                    && self.checking[feed as usize].contains_key(&d.key)
                    && !old.live()
                    && old.usb_id == d.usb_id
                    && !crate::hid::distinct_identity(old, d)
                {
                    old.recheck_at = d.recheck_at;
                }
                if d.poll_deferred {
                    deferred.insert(d.key.clone());
                    if d.inventory_incomplete || d.no_response || d.radio_silent || d.asleep {
                        unavailable.insert(d.key.clone());
                    }
                }
                // Bare scheduler placeholders and absent siblings of a partial
                // event are not actual reads from the measurement cache.
                if !d.name.is_empty() {
                    crate::energy::observe(&d.key, crate::energy::Event::Cached);
                }
                replayed.insert(d.key.clone());
            }
            false
        });
        let observed: HashSet<_> = input.iter().map(|row| row.key.as_str()).collect();
        // A declined request is not evidence of disconnection. Keep only
        // the timestamped previous observation, never an invented live sample.
        for old in self.devices.iter_mut().filter(|d| Feed::of(&d.key) == feed) {
            let absent = !simultaneous.contains(&old.key) && !observed.contains(old.key.as_str());
            // A custom worker explicitly replays retained profiles. Silence
            // alone there means the rule was removed, even during a guard.
            if absent && feed == Feed::Custom && !replayed.contains(&old.key) {
                crate::hid::traffic::cancel_rest(&old.key);
                crate::hid::traffic::skipped(&old.key);
                continue;
            }
            let guarded =
                absent && matches!(feed, Feed::Standard | Feed::Custom) && idle_guarded(&old.key);
            // A single cadence adjustment leaves the sample as it was. An
            // open-ended wait must retire it, including on subsequent scans
            // where the scheduler never attempted a transaction.
            if absent
                && feed == Feed::Standard
                && crate::hid::traffic::rested(&old.key)
                && !guarded
                && !deferred.contains(&old.key)
            {
                replayed.insert(old.key.clone());
                continue;
            }
            if (deferred.contains(&old.key)
                || ((feed != Feed::Standard || !replayed.contains(&old.key))
                    && crate::hid::traffic::skipped(&old.key))
                || guarded)
                && absent
            {
                replayed.insert(old.key.clone());
                if unavailable.contains(&old.key) {
                    old.retained_display = None;
                } else {
                    old.retain_display();
                }
                old.idle_guarded = guarded;
                if old.live() || old.current_battery_report() || old.fresh_charge_only() {
                    // This query supplied no gauge. Do not use the unobserved
                    // interval to estimate charge rate or invent an unplug.
                    self.history.interrupt_charge_rate(&old.key);
                    self.charge.interrupt(old);
                    // A component-only frame (for example, the case while
                    // both buds are absent) supersedes the previous summary.
                    // A skip must not resurrect a different part's level.
                    if !old.live() && old.current_battery_report() {
                        old.percent = -1;
                        old.level.clear();
                        old.cached_at = None;
                    } else if let Some(last) = self.last.get(&old.key) {
                        last.restore(old);
                    } else {
                        old.percent = -1;
                        old.level.clear();
                    }
                    old.poll_deferred = true;
                    clear_deferred_telemetry(old);
                }
            }
        }
        // A scheduler placeholder can coexist with a real report from
        // another interface. It is only a fallback for an absent device.
        for d in &mut input {
            replayed.remove(&d.key);
            d.retained_display = None;
            d.idle_guarded = false;
            if matches!(feed, Feed::Standard | Feed::Custom) {
                crate::hid::traffic::cancel_rest(&d.key);
            }
        }
        let mut first_quiet = HashSet::new();
        if feed == Feed::Standard {
            for d in &input {
                if matches!(d.kind.as_str(), "keyboard" | "mouse")
                    && self.observed_inputs.insert(d.key.clone())
                    && (d.radio_silent || d.asleep || d.no_response)
                    && !self.link_retries.contains(&d.key)
                {
                    first_quiet.insert(d.key.clone());
                }
            }
        }
        let mut input = normalize(input);
        self.charge.prune(now);
        let mut same_clock = HashSet::new();
        let mut sleep_reports = HashSet::new();
        let mut pending = HashSet::new();
        for d in &mut input {
            // Join complementary packets before removing their stale halves.
            if feed == Feed::Standard
                && d.current_battery_report()
                && let Some(&cutoff) = self.retired_at.get(&d.key)
            {
                d.discard_retired_parts(cutoff);
            }
            // A worker failure may leave only the aggregate and reception
            // clocks. A new sibling does not remeasure the other cells.
            if d.current_battery_report()
                && d.batteries.len() > 1
                && let Some(old) = known.find(&self.devices, &d.key).map(|i| &self.devices[i])
                && !old.current_battery_report()
                && same_route(old, d)
            {
                for previous in old.reception.iter().chain(self.interrupted.get(&d.key)) {
                    if d.reception
                        .as_ref()
                        .is_some_and(|next| !next.no_new_gauge(&previous.samples))
                    {
                        d.merge_interrupted_parts(previous, !old.connected);
                    }
                }
            }
            d.sleep_hold_until = None;
            d.pending_until = None;
            if d.awaiting_level() {
                pending.insert(d.key.clone());
            }
            // An offline replacement may be the first thing we see. Invalidate
            // holds before interpreting radio silence, not just at the first
            // valid percentage. Keep the user's history and preferences intact.
            let old = known.find(&self.devices, &d.key).map(|i| &self.devices[i]);
            let replaced = old.is_some_and(|old| crate::hid::distinct_identity(old, d));
            if replaced {
                self.interrupted.remove(&d.key);
                self.initial_zeros.remove(&d.key);
                crate::hid::traffic::clear_stats(Some(&d.key));
                crate::energy::forget(Some(&d.key));
                self.last.remove(&d.key);
                self.charge.forget(&d.key);
                self.charge.study.clear(Some(&d.key));
                self.study_saved = 0;
                self.dirty |= self.history.replace_device(&d.key, now);
                self.warned.remove(&d.key);
                self.alerts.forget(&d.key);
            }
            // Observe a real power transition before grace can attach an old gauge.
            self.alerts.observe_power(d);
            // An online flag can precede the first populated gauge. Resolve
            // this before energy accounting, calibration, history and alerts.
            let same_route = old.filter(|o| same_route(o, d));
            // The short grace cache may have expired hours ago. A passive
            // charge bit on the same guarded route leaves the gauge dated.
            if d.fresh_charge_only()
                && d.cached_at.is_none()
                && let Some(last) = self.last.get(&d.key)
                && last.time.is_some_and(|at| at <= now)
                && same_route.is_some_and(|old| {
                    old.idle_retained() || (old.fresh_charge_only() && old.cached_at == last.time)
                })
            {
                last.restore(d);
            }
            let previous = self
                .initial_zeros
                .remove(&d.key)
                .filter(|_| same_route.is_some())
                .unwrap_or_default();
            let waiting = initial::screen(d, same_route, previous, now);
            if !waiting.is_empty() {
                self.initial_zeros.insert(d.key.clone(), waiting);
                if !d.live()
                    && !d.current_battery_report()
                    && let Some(last) = self.last.get(&d.key)
                    && last.time.is_some_and(|t| t <= now)
                {
                    last.restore(d);
                }
            }
            crate::energy::sample(d, now);
            if (d.radio_silent || (d.connected && d.asleep && d.batteries.is_empty()))
                && let Some(last) = self.last.get(&d.key)
            {
                last.restore_quiet(d, now);
            }
            if d.connected && d.asleep {
                sleep_reports.insert(d.key.clone());
            }
            self.charge.adjust(d, now);
            if d.status_only() && same_route.is_some_and(|old| same_single_gauge(old, d)) {
                same_clock.insert(d.key.clone());
            }
        }
        let cache = &mut self.cache[feed as usize];
        if matches!(feed, Feed::Custom | Feed::SystemPower) && !cache.0.is_empty() {
            // The custom scheduler emits a row or a replay marker for every
            // retained profile. A removed profile must not return from grace.
            let present: HashSet<_> = input.iter().map(|d| d.key.as_str()).collect();
            cache
                .0
                .retain(|k, _| replayed.contains(k) || present.contains(k.as_str()));
        }
        let mut incoming = cache.update_normalized(input, now);
        let mut retain = vec![];
        let checking = &mut self.checking[feed as usize];
        incoming.retain(|d| !replayed.contains(&d.key));
        let received = Positions::new(&incoming);
        for old in self.devices.drain(..) {
            if Feed::of(&old.key) != feed || replayed.contains(&old.key) {
                retain.push(old);
                continue;
            }
            let prior = checking.remove(&old.key);
            let current = if let Some(i) = received.find(&incoming, &old.key) {
                &mut incoming[i]
            } else if matches!(feed, Feed::Custom | Feed::SystemPower) {
                self.initial_zeros.remove(&old.key);
                self.last.remove(&old.key);
                // Removed profiles and detached system batteries disappear immediately.
                self.dirty |= self.history.pause_device(&old.key);
                self.charge.forget(&old.key);
                self.alerts.forget(&old.key);
                self.warned.remove(&old.key);
                self.charge.study.clear(Some(&old.key));
                self.study_saved = 0;
                continue;
            } else {
                self.initial_zeros.remove(&old.key);
                let mut missing = disconnect(old.clone());
                missing.receiver_only = false;
                // The previous radio verdict belonged to a present receiver.
                if missing.radio_silent {
                    missing.radio_silent = false;
                    missing.detail.clear();
                }
                incoming.push(missing);
                incoming.last_mut().unwrap()
            };
            if crate::hid::distinct_identity(&old, current) {
                continue;
            }
            if feed == Feed::Standard
                && !current.live()
                && !current.current_battery_report()
                && let Some(r) = old.reception.as_ref().filter(|r| !r.samples.is_empty())
                && self
                    .interrupted
                    .get(&old.key)
                    .is_none_or(|p| !r.no_new_gauge(&p.samples))
            {
                self.interrupted.insert(old.key.clone(), r.clone());
            }
            if pending.contains(&old.key)
                && current.connected
                && !current.live()
                && !current.asleep
                && let Some(last) = self.last.get(&old.key)
                && let Some(time) = last.time
                && (0..=i64::from(current.grace_sec)).contains(&now.saturating_sub(time))
                && current.grace_sec > 0
                && let Some(until) = old
                    .pending_until
                    .or_else(|| old.live().then_some(now.saturating_add(SLEEP_HOLD_SEC)))
            {
                last.restore(current);
                current.pending_until =
                    Some(until.min(time.saturating_add(current.grace_sec.into())));
            }
            // Only a transition from a real reading may arm this grace period.
            // Repeated sleep reports, partial feeds and input won't restart it.
            let deadline = if current.connected && current.asleep {
                old.sleep_hold_until.or_else(|| {
                    (old.live() && (sleep_reports.contains(&old.key) || current.input_id.is_some()))
                        .then_some(now.saturating_add(SLEEP_HOLD_SEC))
                })
            } else {
                None
            };
            if old.connected
                && !old.asleep
                && !current.receiver_only
                && (!current.connected || current.asleep)
                && prior.is_none_or(|since| now >= since && now - since < 2)
            {
                // Suppress a single transition, never manufacture a fresh
                // level. Drop stale charging, component and driver messages.
                checking.insert(old.key.clone(), prior.unwrap_or(now));
                let mut pending = disconnect(old);
                pending.connected = true;
                pending.recheck_at = current.recheck_at;
                // A receiver can explicitly report a missing radio link.
                // Preserve that evidence through the confirmation window.
                pending.no_response = current.no_response;
                pending.radio_silent = current.radio_silent;
                pending.poll_deferred = current.poll_deferred;
                pending.detail.clear();
                pending.millivolts = 0;
                pending.percent = -1;
                pending.level.clear();
                if let Some(last) = self.last.get(&pending.key)
                    && last.time.is_some()
                {
                    last.restore(&mut pending);
                }
                *current = pending;
            }
            if let Some(until) =
                deadline.filter(|t| *t > now && *t <= now.saturating_add(SLEEP_HOLD_SEC))
                && let Some(last) = self.last.get(&current.key)
                && last.time.is_some_and(|t| t <= now)
            {
                last.restore(current);
                current.charging = false;
                current.millivolts = 0;
                current.batteries.clear();
                current.sleep_hold_until = Some(until);
            }
        }
        for d in incoming {
            // An explicit reader deadline also applies to a returning device
            // whose previous row was offline or absent. The link scheduler
            // will check only this route when it is ready.
            if feed == Feed::Standard
                && d.recheck_at.is_some()
                && d.connected
                && !d.asleep
                && !d.live()
                && pending.contains(&d.key)
            {
                checking.insert(d.key.clone(), now);
            }
            if d.live() {
                let measured = gauge_time(
                    &d,
                    now,
                    self.last
                        .get(&d.key)
                        .filter(|_| same_clock.contains(&d.key))
                        .and_then(|l| l.time),
                );
                if d.status_only() && d.batteries.is_empty() {
                    // Still deliver the status to the UI and alerts below.
                    retain.push(d);
                    continue;
                }
                self.interrupted.remove(&d.key);
                self.last.insert(
                    d.key.clone(),
                    LastReading {
                        percent: d.percent,
                        level: d.level.clone(),
                        time: measured,
                    },
                );
                retain.push(d);
            } else if d.connected
                && d.bluetooth_sources.is_some()
                && d.percent < 0
                && d.batteries.is_empty()
            {
                // Only reuse an actual timestamped observation, never the
                // other transport's property or the current scan time.
                let mut waiting = d;
                if let Some(last) = self.last.get(&waiting.key)
                    && last.time.is_some_and(|t| t <= now)
                {
                    last.restore(&mut waiting);
                }
                retain.push(waiting);
            } else if !d.connected {
                if !d.radio_silent {
                    self.charge.forget(&d.key);
                }
                // A receiver can keep sending explicit offline reports indefinitely.
                let mut offline = disconnect(d);
                if let Some(last) = self.last.get(&offline.key) {
                    last.restore(&mut offline);
                }
                retain.push(offline);
            } else {
                retain.push(d);
            }
        }
        self.devices = retain;
        if feed == Feed::Standard {
            self.link_retries.retain(|key| replayed.contains(key));
            self.track_level_wakes(&pending, &replayed, &before);
        } else if feed == Feed::Custom {
            // A real report or a removed rule supersedes an input wake.
            self.custom_wakes
                .retain(|key, _| replayed.contains(key) && !simultaneous.contains(key));
        }
        if matches!(feed, Feed::Standard | Feed::Custom) {
            let matched = active(&self.devices);
            self.apply_activity(&matched);
            // Also catch an input that raced the actual decision to defer.
            if !self.demo && self.settings.adaptive_poll {
                self.resume_idle_readings();
            }
            if feed == Feed::Standard {
                // Input during discovery can only be attributed after the first
                // scan. Keep that wake once; the same recent input must not
                // accelerate every subsequent negative reply.
                self.link_wakes.retain(|key| {
                    replayed.contains(key)
                        || (first_quiet.contains(key) && matched.contains(key))
                        || self.level_wakes.contains_key(key)
                });
            }
        }
        self.clear_expired_holds(now);
        self.sort();
        let changed = before != self.devices;
        if changed {
            self.reading_revision = self.reading_revision.wrapping_add(1);
        }
        if !changed
            && feed != Feed::Standard
            && !self
                .devices
                .iter()
                .any(|d| Feed::of(&d.key) == feed && d.live())
        {
            return vec![];
        }
        if feed == Feed::Standard || changed {
            self.updated = now;
        }
        self.catalog_dirty |= changed;
        let mut alerts = vec![];
        for d in self
            .devices
            .iter()
            .filter(|d| Feed::of(&d.key) == feed && !replayed.contains(&d.key))
        {
            let p = self.settings.pref(&d.key);
            let levels = self.settings.display_levels(&d.key);
            let low_alerts = self.settings.low_alerts && p.levels != Some([0; 3]);
            if let Some(notice) = self.alerts.evaluate_notice(
                d,
                levels,
                low_alerts,
                self.settings.full,
                p.charge_limit,
                p.hidden,
            ) {
                alerts.push(notice);
            }
            if self.settings.record {
                self.dirty |= self.history.observe(d, now, &self.charge.study);
                if d.live()
                    && d.level.is_empty()
                    && self.settings.warn_today
                    && !p.hidden
                    && !d.charging
                    && !d.discharge_unconfirmed()
                    && d.percent > levels[0]
                    && !d.inferred_full
                    && d.reported_full() != Some(true)
                    && d.low_severity(levels) == Severity::Normal
                    && low_alerts
                    && self
                        .warned
                        .get(&d.key)
                        .is_none_or(|last| now - last >= 86400)
                    && self
                        .history
                        .forecast(d, now)
                        .hours
                        .is_some_and(|h| h <= 8.0)
                    && !alerts.iter().any(|(x, _)| x.key == d.key)
                {
                    self.warned.insert(d.key.clone(), now);
                    alerts.push((d.clone(), Alert::Today));
                }
            }
        }
        if feed == Feed::Standard {
            self.dirty |= self.history.prune(now);
        }
        if changed || self.dirty || feed == Feed::Standard {
            self.persist(false);
        }
        alerts
    }

    // An input confirms a link only. A previously cached percentage must
    // never contribute to history, alerts or the tray minimum as a result.
    fn apply_activity(&mut self, active: &HashSet<String>) -> bool {
        self.wake_pending_levels(active);
        let mut changed = false;
        for d in &mut self.devices {
            if !active.contains(&d.key) || d.live() {
                continue;
            }
            if d.connected && !d.asleep {
                // A matching local input can arrive during the first two
                // seconds of confirmation. The recheck is already scheduled.
                // Clear the radio verdict without polling or reviving a gauge.
                if d.radio_silent {
                    d.radio_silent = false;
                    d.sleep_hold_until = None;
                    changed = true;
                }
                continue;
            }
            // Input can confirm activity but re-polling an already armed
            // listener cannot produce a report. Handle its next event directly.
            if !d.receiver_only
                && Feed::of(&d.key) == Feed::Standard
                && self.link_retries.insert(d.key.clone())
            {
                self.link_wakes.insert(d.key.clone());
            }
            d.connected = true;
            d.asleep = false;
            d.no_response = false;
            // Input ends a sleep hold, but cannot validate the held battery
            // for tray ranking or carry old radio/charge flags into a wake.
            d.sleep_hold_until = None;
            d.pending_until = None;
            d.radio_silent = false;
            d.full_signal = false;
            d.full = false;
            d.inferred_full = false;
            d.low_signal = false;
            d.detail.clear();
            d.charging = false;
            d.millivolts = 0;
            d.batteries.clear();
            if d.cached_at.is_none() {
                d.percent = -1;
                d.level.clear();
            }
            changed = true;
        }
        changed
    }

    pub(crate) fn resume_idle_session(&mut self, stamp: Option<u32>) -> bool {
        let mut held = Vec::new();
        for (key, pair) in crate::hid::traffic::take_due_reads(std::time::Instant::now(), &mut held)
        {
            if let Some(d) = self.devices.iter_mut().find(|d| d.key == key)
                && d.input_id.is_none_or(|p| p == pair)
                && d.usb_id.is_none_or(|p| p == pair)
            {
                // Routing metadata only. A previous observation cannot
                // establish that the wireless device is currently online.
                d.input_id.get_or_insert(pair);
                self.queue_input_wake(key);
            }
        }
        for key in crate::hid::traffic::take_session_wakes(&self.devices, stamp) {
            self.queue_input_wake(key);
        }
        self.retire_idle(&held)
    }

    // A shifted timer can expire between full inventories. Retire the
    // observation now, without marking other devices disconnected.
    fn retire_idle(&mut self, held: &[String]) -> bool {
        if held.is_empty() {
            return false;
        }
        let mut changed = false;
        for d in &mut self.devices {
            if !held.contains(&d.key) || !d.live() || d.charging || d.low_signal {
                continue;
            }
            d.retain_display();
            self.history.interrupt_charge_rate(&d.key);
            self.charge.interrupt(d);
            if let Some(last) = self.last.get(&d.key) {
                last.restore(d);
            } else {
                d.percent = -1;
                d.level.clear();
            }
            d.idle_guarded = true;
            d.poll_deferred = true;
            clear_deferred_telemetry(d);
            changed = true;
        }
        if changed {
            self.reading_revision = self.reading_revision.wrapping_add(1);
            self.catalog_dirty = true;
            self.sort();
        }
        changed
    }

    fn resume_idle_readings(&mut self) {
        for key in crate::hid::traffic::take_input_wakes(&self.devices) {
            self.queue_input_wake(key);
        }
    }

    fn queue_input_wake(&mut self, key: String) -> bool {
        // The device may have been hidden or switched to passive monitoring
        // since either the per-device or session-level wait was armed.
        if !self
            .devices
            .iter()
            .any(|d| d.key == key && self.settings.visible(d) && !self.passive_query(d))
        {
            self.link_retries.remove(&key);
            self.link_wakes.remove(&key);
            self.custom_wakes.remove(&key);
            return false;
        }
        match Feed::of(&key) {
            Feed::Standard => {
                self.link_retries.insert(key.clone());
                self.link_wakes.insert(key);
            }
            Feed::Custom => {
                self.custom_wakes.entry(key).or_default();
            }
            _ => return false,
        }
        true
    }

    fn passive_query(&self, d: &Device) -> bool {
        self.settings
            .devices
            .get(&d.key)
            .is_some_and(|p| p.query_mode == crate::energy::Interaction::Passive)
            || crate::hid::custom::power_policy(d).interaction
                == crate::energy::Interaction::Passive
    }

    /// A busy custom worker can replay its cache without reaching this
    /// receiver. Allow two targeted retries before returning to normal cadence.
    pub fn take_custom_input_wakes(&mut self) -> std::collections::BTreeSet<(u16, u16)> {
        self.custom_input_wakes_at(Instant::now())
    }

    fn custom_input_wakes_at(&mut self, now: Instant) -> std::collections::BTreeSet<(u16, u16)> {
        let mut pending = std::mem::take(&mut self.custom_wakes);
        if pending.is_empty() || self.demo || !self.settings.adaptive_poll {
            return Default::default();
        }
        let mut due = std::collections::BTreeSet::new();
        pending.retain(|key, wake| {
            let Some(d) = self.devices.iter().find(|d| d.key == *key) else {
                return false;
            };
            let Some(pair) = d.usb_id.or(d.input_id) else {
                return false;
            };
            if !d.connected
                || d.asleep
                || Feed::of(key) != Feed::Custom
                || !self.settings.visible(d)
                || self.passive_query(d)
            {
                return false;
            }
            if wake.retry_at.is_some_and(|at| now < at) {
                return true;
            }
            due.insert(pair);
            let Some(&delay) = [2, 5].get(wake.retries) else {
                return false;
            };
            // Schedule from this dispatch, never catch up missed deadlines
            // in a burst. A real result clears the entry in receive().
            wake.retry_at = Some(now + Duration::from_secs(delay));
            wake.retries += 1;
            true
        });
        self.custom_wakes = pending;
        due
    }

    pub fn reconcile_activity(&mut self) -> bool {
        if !self.demo && self.settings.adaptive_poll {
            self.resume_idle_readings();
        }
        if self.demo || !self.apply_activity(&crate::activity::active(&self.devices)) {
            return false;
        }
        self.sort();
        self.reading_revision = self.reading_revision.wrapping_add(1);
        self.catalog_dirty = true;
        self.persist(false);
        true
    }

    fn clear_expired_holds(&mut self, now: i64) -> bool {
        let mut expired = false;
        for d in &mut self.devices {
            if d.pending_until
                .is_some_and(|t| t <= now || t > now.saturating_add(SLEEP_HOLD_SEC))
            {
                d.pending_until = None;
                expired = true;
            }
            if d.sleep_hold_until
                .is_some_and(|t| t <= now || t > now.saturating_add(SLEEP_HOLD_SEC))
            {
                d.sleep_hold_until = None;
                expired = true;
            }
        }
        expired
    }

    /// Expire even if all receivers are quiet and the next scan is minutes away.
    pub fn expire_sleep_holds(&mut self, now: i64) -> bool {
        if !self.clear_expired_holds(now) {
            return false;
        }
        // Expiry changes both ordering and eligibility even without a poll.
        self.sort();
        self.reading_revision = self.reading_revision.wrapping_add(1);
        self.catalog_dirty = true;
        self.persist(false);
        true
    }

    pub(crate) fn confirming(&self, feed: Feed, key: &str) -> bool {
        self.checking[feed as usize].contains_key(key)
    }
    pub(crate) fn pending_gauge(&self, key: &str) -> bool {
        self.initial_zeros.contains_key(key)
    }

    /// Failed enumeration is not evidence of radio loss. Preserve
    /// only routes owned by this worker, and retire their live gauges.
    pub fn deferred_inventory(&self, source: crate::InventorySource) -> Vec<Device> {
        self.devices
            .iter()
            .filter(|d| source.owns(d))
            .map(|d| Device::unavailable(d.key.clone()))
            .collect()
    }

    /// Targets for an early link check. A regular scan, device arrival,
    /// preferences change or manual refresh always does full discovery.
    pub fn follow_up(&self, wake: bool) -> crate::FollowUp {
        self.follow_up_links(wake, &Default::default())
    }
    pub fn follow_up_links(
        &self,
        wake: bool,
        changes: &std::collections::BTreeSet<(u16, u16)>,
    ) -> crate::FollowUp {
        self.follow_up_events(wake, changes, false)
    }

    /// A generic broadcast can discover new Windows devices even when the
    /// HID inventory is unchanged. Preserve any independent radio deadlines.
    pub fn follow_up_events(
        &self,
        wake: bool,
        changes: &std::collections::BTreeSet<(u16, u16)>,
        discover_windows: bool,
    ) -> crate::FollowUp {
        let now = Instant::now();
        self.follow_up_matching(changes, discover_windows, |d| {
            self.confirming(Feed::Standard, &d.key)
                || (self.settings.visible(d)
                    && !self.passive_query(d)
                    && (self.link_retries.contains(&d.key)
                        || wake
                            && !d.idle_guarded
                            && !d.receiver_only
                            && !d.live()
                            && !self.recent_level_wake(&d.key, now)
                            && self.observed_inputs.contains(&d.key)))
        })
    }

    fn follow_up_matching(
        &self,
        changes: &std::collections::BTreeSet<(u16, u16)>,
        discover_windows: bool,
        due: impl Fn(&Device) -> bool,
    ) -> crate::FollowUp {
        let mut plan = crate::FollowUp {
            discover_windows,
            ..Default::default()
        };
        // A slot reporting for the first time may not have a Device row
        // yet. Retain its physical receiver without querying all siblings.
        plan.hid.pairs.extend(changes.iter().copied());
        for d in self
            .devices
            .iter()
            .filter(|d| Feed::of(&d.key) == Feed::Standard)
        {
            if (discover_windows && crate::InventorySource::Windows.owns(d))
                || d.usb_id
                    .or(d.input_id)
                    .is_some_and(|id| changes.contains(&id))
                || due(d)
            {
                if let Some(pair) = d.usb_id.or(d.input_id) {
                    plan.hid.pairs.insert(pair);
                    plan.hid_keys.push(d.key.clone());
                } else {
                    plan.windows.insert(d.key.clone(), d.library_id.clone());
                }
            } else {
                plan.hid.untouched.insert(d.key.clone());
            }
        }
        plan
    }

    pub fn needs_confirmation(&self, feed: Feed) -> bool {
        !self.checking[feed as usize].is_empty()
    }

    /// A timer can coincide with another receiver's confirmation. Only the
    /// outstanding keys require independent evidence from this inventory.
    pub fn inventory_rechecks(&self) -> HashSet<String> {
        self.checking[Feed::Standard as usize]
            .keys()
            .chain(&self.link_retries)
            .cloned()
            .collect()
    }

    /// Stored offline devices from previous sessions shouldn't cause extra
    /// scans. Only watch inputs seen by the standard poller this session.
    pub fn needs_wake_scan(&self) -> bool {
        // Keep sampling the session clock even during the one-shot cooldown.
        // A device present in HID inventory may never produce unique Raw Input.
        self.visible()
            .any(|d| !d.receiver_only && !d.live() && self.observed_inputs.contains(&d.key))
    }

    pub fn needs_link_retry(&self) -> bool {
        self.visible().any(|d| self.retrying_link(&d.key))
    }
    pub(crate) fn retrying_link(&self, key: &str) -> bool {
        self.link_retries.contains(key)
    }

    /// Only the standard poller consumes this hint. Replayed responses
    /// retain the retry deadline but cannot rearm the initial fast check.
    pub fn take_link_wake(&mut self) -> bool {
        if self.link_wakes.is_empty() {
            return false;
        }
        let wake = self.visible().any(|d| self.link_wakes.contains(&d.key));
        self.link_wakes.clear();
        wake
    }

    pub fn minimum(&self) -> Option<i32> {
        self.visible()
            .filter(|d| d.live() || d.holding())
            .map(|d| d.percent)
            .min()
    }

    /// A preferred source only participates in the combined slot. If its
    /// reading disappears, use the lowest available one until it returns.
    pub fn tray_source(&self) -> Option<(&Device, Severity)> {
        let preferred = if self.settings.tray_mode == "single" {
            self.settings.tray_focus.as_deref()
        } else {
            None
        };
        self.visible()
            .map(Device::presentation)
            .filter(|d| d.live() || d.holding())
            .filter(|d| self.settings.in_tray(d))
            .map(|d| {
                let levels = self.settings.display_levels(&d.key);
                (
                    d,
                    Severity::measured(&d.level, d.percent, levels, hardware_warning(d)),
                )
            })
            .min_by_key(|&(d, severity)| {
                (
                    preferred != Some(&d.key),
                    d.percent,
                    std::cmp::Reverse(severity),
                )
            })
    }

    pub fn tray_reading(&self) -> (Option<i32>, [i32; 3]) {
        self.tray_source()
            .map_or((None, self.settings.levels), |(d, _)| {
                (Some(d.percent), self.settings.display_levels(&d.key))
            })
    }

    pub fn tray_meter(&self) -> (Option<i32>, Severity) {
        self.tray_source()
            .map_or((None, Severity::Normal), |(d, severity)| {
                (Some(d.percent), severity)
            })
    }

    pub fn forget(&mut self, key: &str) -> bool {
        let Some(row) = self.devices.iter().find(|d| d.key == key && !d.connected) else {
            return false;
        };
        // On a cold start there is no in-memory disconnect transition. The
        // known row itself may be the only remaining sample watermark.
        let cutoff = row
            .reception
            .iter()
            .chain(self.interrupted.get(key))
            .flat_map(|r| r.samples.iter().map(|s| s.at))
            .max()
            .or(row.cached_at)
            .or_else(|| self.last.get(key).and_then(|last| last.time));
        self.interrupted.remove(key);
        self.pairings.forget(key);
        let feed = Feed::of(key) as usize;
        self.checking[feed].remove(key);
        self.cache[feed].0.remove(key);
        crate::hid::traffic::forget(Some(key));
        crate::energy::forget(Some(key));
        // These references live in settings.json, separate from the known
        // device list. Save changed selections even without another UI edit.
        if self.settings.tray_focus.as_deref() == Some(key) {
            self.settings.tray_focus = None;
            self.settings_dirty = true;
        }
        self.settings_dirty |= self.settings.island.forget(key);
        let hud = &mut self.settings.game_overlay;
        for keys in [&mut hud.devices, &mut hud.edge_devices]
            .into_iter()
            .flatten()
        {
            let previous = keys.len();
            keys.retain(|selected| selected != key);
            self.settings_dirty |= previous != keys.len();
        }
        self.devices.retain(|d| d.key != key);
        self.dirty |= self.history.pause_device(key);
        self.initial_zeros.remove(key);
        self.last.remove(key);
        // A queued callback may outlive Forget. Keep only a bounded time
        // cutoff, never the removed readings or profile.
        if let Some(at) = cutoff {
            if self.retired_at.len() >= 512
                && let Some((first, _)) = self.retired_at.iter().min_by_key(|(_, v)| **v)
            {
                self.retired_at.remove(&first.clone());
            }
            self.retired_at.insert(key.into(), at);
        }
        self.warned.remove(key);
        self.alerts.forget(key);
        self.charge.forget(key);
        self.charge.study.clear(Some(key));
        self.study_saved = 0;
        self.observed_inputs.remove(key);
        self.level_wakes.remove(key);
        self.link_retries.remove(key);
        self.link_wakes.remove(key);
        self.custom_wakes.remove(key);
        self.catalog_dirty = true;
        self.persist(false);
        true
    }
    fn sort(&mut self) {
        self.devices.sort_by(|a, b| {
            let rank = |d: &Device| {
                (
                    !d.connected,
                    d.asleep && !d.holding(),
                    !d.holding() && self.checking[Feed::of(&d.key) as usize].contains_key(&d.key),
                    self.settings.devices.get(&d.key).map_or(0, |p| p.order),
                )
            };
            rank(a).cmp(&rank(b)).then_with(|| a.key.cmp(&b.key))
        });
    }
    pub fn visible(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| self.settings.visible(d))
    }

    /// The taskbar can show the last observation for a sleeping device even
    /// after the receiver's short cache expires. Never extend that cache or
    /// feed the result back to polling, ranking, alerts or history.
    pub fn taskbar_source<'a>(&self, d: &'a Device) -> std::borrow::Cow<'a, Device> {
        use std::borrow::Cow;
        if d.sleeping_for_display()
            && !d.receiver_only
            && d.cached_at.is_none()
            && d.batteries.is_empty()
            && let Some(last) = self.last.get(&d.key)
            && last.time.is_some_and(|at| at > 0 && at <= self.updated)
            && (0..=100).contains(&last.percent)
        {
            let mut snapshot = d.clone();
            last.restore(&mut snapshot);
            return Cow::Owned(snapshot);
        }
        Cow::Borrowed(d)
    }

    /// Snapshot and public status share the same freshness and sample clock.
    pub fn describe_reading(&self, d: &Device, now: i64, row: &mut serde_json::Value) {
        d.describe_reading(
            now,
            self.last.get(&d.key).and_then(|l| l.time),
            self.confirming(Feed::of(&d.key), &d.key),
            row,
        );
    }

    pub fn low_reading(&self, d: &Device) -> bool {
        d.low_severity(self.settings.display_levels(&d.key)) != Severity::Normal
    }
    pub fn status(&self) -> serde_json::Value {
        let devices: Vec<_> = self
            .visible()
            .map(|d| {
                let mut item = d.external_reading();
                self.describe_reading(d, self.updated, &mut item);
                item["name"] = self.settings.name(d).into();
                item["live"] = d.live().into();
                item["holding"] = d.holding().into();
                item["healthPercent"] = d.health().into();
                let stats = self.forecast(d, self.updated);
                item["remainingHours"] = stats.hours.into();
                item["minutesToFull"] = stats.to_full.into();
                item["low"] = self.low_reading(d).into();
                item["levelText"] = d.level.clone().into();
                item
            })
            .collect();
        serde_json::json!({"version":1, "source":if self.demo{"demo"}else{"BatteryHub"},
            "updated":chrono::DateTime::from_timestamp(self.updated,0).map(|t|t.to_rfc3339()),
            "devices":devices})
    }

    /// Anchor the time window to the latest scan so different views of the
    /// same device agree and a repaint alone cannot move historical samples.
    pub fn chart(&self, key: &str, hours: u16) -> Vec<crate::history::ChartPoint> {
        self.chart_window(key, hours).1
    }

    pub fn chart_window(&self, key: &str, hours: u16) -> (i64, Vec<crate::history::ChartPoint>) {
        let end = if self.updated > 0 {
            self.updated
        } else {
            Utc::now().timestamp()
        };
        let points = if self.settings.record {
            self.history.chart(key, end, hours)
        } else {
            Vec::new()
        };
        (end, points)
    }

    pub fn forecast(&self, d: &Device, now: i64) -> crate::history::Forecast {
        if !self.settings.record {
            return Default::default();
        }
        self.history.forecast(d, now)
    }

    pub fn analysis(&self, key: &str) -> serde_json::Value {
        let mut report = self.charge.study.select(Some(key));
        if let Some(d) = self.devices.iter().find(|d| d.key == key)
            && let Some(r) = &d.reception
        {
            report["reception"] = serde_json::json!(r);
        }
        let now = if self.demo || self.dir.is_none() {
            self.updated
        } else {
            Utc::now().timestamp()
        };
        if self.settings.record
            && let Some(d) = self.devices.iter().find(|d| d.key == key)
        {
            // Learning observations may have been reset while history is intact.
            // Default to the same component as the history summary, even when
            // its name is not first in the learning map.
            let forecast = self.forecast(d, now);
            report["forecast"] = serde_json::json!(forecast);
            if let Some(parts) = report["batteries"].as_array_mut() {
                for p in parts {
                    let name = p["part"].as_str().unwrap_or("");
                    let average = self.history.average_drain(key, name, now);
                    p["forecast"] = if name.is_empty() && forecast.part.is_empty() {
                        serde_json::json!(forecast)
                    } else {
                        serde_json::json!(self.history.part_forecast(d, name, now))
                    };
                    p["averageDrainRate"] = average.into();
                }
            }
        }
        report
    }

    pub fn reset_learning(&mut self, key: &str) {
        crate::hid::traffic::clear_stats(Some(key));
        crate::energy::forget(Some(key));
        self.history.forget_hints(key);
        self.dirty = true;
        self.reset_evidence(Some(key));
        self.persist(false);
    }

    fn reset_evidence(&mut self, key: Option<&str>) {
        self.charge.reset_sessions(key);
        self.warned
            .retain(|k, _| key.is_some_and(|wanted| k != wanted));
        for d in self
            .devices
            .iter_mut()
            .filter(|d| key.is_none_or(|k| k == d.key))
        {
            self.catalog_dirty |= d.inferred_full || d.batteries.iter().any(|p| p.inferred_full);
            d.inferred_full = false;
            for part in &mut d.batteries {
                part.inferred_full = false;
            }
        }
        self.study_saved = 0;
    }

    pub fn clear(&mut self, key: Option<&str>) {
        crate::hid::traffic::clear_stats(key);
        crate::energy::forget(key);
        self.dirty |= self.history.clear(key);
        self.reset_evidence(key);
        self.persist(false)
    }

    // Include stored devices even when hidden, offline or absent from this scan.
    // Commit once before changing live preferences. No device I/O or history writes.
    pub fn reset_device_icons(&mut self, channel: IconChannel) -> io::Result<()> {
        if channel.count(&self.settings) == 0 {
            return Ok(());
        }
        let mut next = self.settings.clone();
        for pref in next.devices.values_mut() {
            channel.reset(pref);
        }
        if let Some(dir) = &self.dir {
            save(&dir.join("settings.json"), &next)?;
        }
        self.settings = next;
        Ok(())
    }

    pub fn backup_preferences(&self, patch: &serde_json::Value) -> io::Result<()> {
        if self.demo {
            return Ok(());
        }
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| io::Error::other("Read-only"))?;
        save(&dir.join("preferences-before-reset.json"), patch)
    }

    pub fn has_preferences_backup(&self) -> bool {
        self.dir
            .as_ref()
            .is_some_and(|d| d.join("preferences-before-reset.json").is_file())
    }
    pub fn previous_preferences(&self) -> io::Result<serde_json::Value> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| io::Error::other("Read-only"))?;
        load(&dir.join("preferences-before-reset.json"))
    }

    pub fn persist(&mut self, settings_changed: bool) {
        self.sort();
        if !self.settings.record && settings_changed {
            self.dirty |= self.history.pause_all();
            self.reset_evidence(None);
        }
        let Some(dir) = &self.dir else { return };
        let now = Utc::now().timestamp();
        let due = self.settings.record && !(0..120).contains(&now.saturating_sub(self.study_saved));
        if due {
            self.charge.study.prune(now);
        }
        // A diagnostic file error must never prevent saving user data.
        let metrics = crate::energy::persist(dir, self.settings.record, settings_changed);
        // Persist preferences independently of derived data. Retry a failed
        // preference write on the next ordinary save, even without a UI edit.
        self.settings_dirty |= settings_changed;
        if settings_changed {
            self.purge_learning = !self.settings.record;
        }
        let preferences = if self.settings_dirty {
            let result = save(&dir.join("settings.json"), &self.settings);
            self.settings_dirty = result.is_err();
            result
        } else {
            Ok(())
        };
        let mut cleanup = Ok(());
        if self.purge_learning && !self.settings.record {
            for file in [STUDY, "runtime-learning.json"] {
                if let Err(e) = fs::remove_file(dir.join(file))
                    && e.kind() != io::ErrorKind::NotFound
                {
                    cleanup = Err(e);
                }
            }
            self.purge_learning = cleanup.is_err();
        }
        let write = || -> io::Result<()> {
            if due {
                save(&dir.join(STUDY), &self.charge.study)?;
            }
            if self.catalog_dirty {
                let mut saved = self.devices.clone();
                for d in &mut saved {
                    if let Some(last) = self.last.get(&d.key) {
                        last.restore(d);
                    }
                }
                self.pairings.save(dir, saved)?
            }
            if self.dirty {
                let (chart, model) = self.history.snapshots();
                if self.settings.record {
                    save(&dir.join("runtime-learning.json"), &model)?;
                }
                save(&dir.join("history.json"), &chart)?
            }
            save(&dir.join("status.json"), &self.status())
        };
        if let Err(e) = write() {
            self.error = Some(e.to_string())
        } else {
            if due {
                self.study_saved = now;
            }
            self.catalog_dirty = false;
            self.dirty = false;
            self.error = preferences
                .and(cleanup)
                .and(metrics)
                .err()
                .map(|err| err.to_string())
        }
        if self.error.is_none() {
            self.pairings.finish(dir);
        }
    }

    pub fn close(&self) {
        if let Some(dir) = &self.dir {
            if self.settings.record {
                let _ = save(&dir.join(STUDY), &self.charge.study);
            }
            let _ = crate::energy::persist(dir, self.settings.record, true);
            let _ = fs::remove_file(dir.join("status.json"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_resume_breaks_accessory_history_once_without_breaking_host_power() {
        let mut monitor = Monitor::default();
        monitor.settings.record = true;
        let t = 1_800_000_000;
        for key in ["first", "custom:second", crate::windows_devices::host::KEY] {
            let d = Device {
                key: key.into(),
                percent: 61,
                connected: true,
                ..Default::default()
            };
            monitor.history.record(&d, t);
            monitor.devices.push(d);
        }
        monitor.history_session(0);
        assert!(!monitor.dirty);
        monitor.history_session(64);
        assert!(monitor.dirty);
        monitor.dirty = false;
        monitor.history_session(64);
        assert!(!monitor.dirty);
        for d in &monitor.devices {
            monitor.history.record(d, t + 120);
            let points = monitor.history.chart(&d.key, t + 120, 1);
            if d.key == crate::windows_devices::host::KEY {
                assert_eq!(points.len(), 1);
            } else {
                assert_eq!(points.len(), 2);
                assert!(points[1].gap && !points[1].bridge);
            }
        }
    }

    #[test]
    fn resetting_device_icons_is_atomic_and_scoped_to_one_channel() {
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-icons-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        fs::create_dir(&dir).unwrap();
        let mut m = Monitor {
            dir: Some(dir.clone()),
            ..Default::default()
        };
        m.settings.device_tray_style = "halo".into();
        m.settings.dock_halo = true;
        for key in ["offline", "hidden"] {
            *m.settings.edit(key)=serde_json::from_value(json!({
                "alias":"test","hidden":key=="hidden","show_offline_icons":false,
                "tray_style":"glyph","tray_icon":"mouse","tray_color":"#ff0000",
                "dock_style":"ring","dock_icon":"keyboard","dock_label":"name","dock_size":"large","dock_color":"#224466",
                "dock_position":{"monitor":"Display 2","x":0,"y":10000},
                "dock_floating":true,"dock_auto":false,"levels":[25,15,5]
            })).unwrap();
        }
        m.settings.edit("inherited").order = 4;
        let mut expected = json!(m.settings);
        let file = dir.join("settings.json");
        fs::create_dir(&file).unwrap();
        assert!(m.reset_device_icons(IconChannel::Tray).is_err());
        assert_eq!(json!(m.settings), expected);
        fs::remove_dir(&file).unwrap();
        for (channel, prefix) in [
            (IconChannel::Tray, "tray_"),
            (IconChannel::Taskbar, "dock_"),
        ] {
            assert_eq!(channel.count(&m.settings), 2);
            m.reset_device_icons(channel).unwrap();
            assert_eq!(channel.count(&m.settings), 0);
            for key in ["offline", "hidden"] {
                for field in ["style", "icon", "color", "size", "label"] {
                    let name = format!("{prefix}{field}");
                    if expected["devices"][key].get(&name).is_some() {
                        expected["devices"][key][name] = serde_json::Value::Null;
                    }
                }
            }
            assert_eq!(json!(m.settings), expected);
            assert_eq!(load::<serde_json::Value>(&file).unwrap(), expected);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn per_device_appearance_defaults_roundtrip_and_reject_invalid_values() {
        use serde_json::json;
        let old: Preference = serde_json::from_value(json!({"alias": "Work"})).unwrap();
        assert!(old.valid_appearance());
        assert!(old.tray_style.is_none() && old.dock_position.is_none() && !old.dock_floating);
        let mut raw = json!({
            "tray_style": "glyph", "tray_color": "#CaB384", "tray_icon": "microphone",
            "dock_style": "ring", "dock_color": "#0080ff", "dock_icon": "keyboard",
            "dock_label": "name", "dock_size": "large", "dock_tag":"Key", "dock_floating": true,
            "dock_position": {"monitor":"Display 2", "x":0, "y":10000}
        });
        let pref: Preference = serde_json::from_value(raw.clone()).unwrap();
        assert!(pref.valid_appearance());
        let saved = json!(pref);
        for (key, value) in raw.as_object().unwrap() {
            assert_eq!(&saved[key], value);
        }
        for style in [
            "classic", "battery", "ring", "number", "device", "halo", "glyph",
        ] {
            raw["tray_style"] = json!(style);
            raw["dock_style"] = json!(style);
            assert!(
                serde_json::from_value::<Preference>(raw.clone())
                    .unwrap()
                    .valid_appearance()
            );
        }
        for (key, invalid) in [
            ("tray_image", json!("012345ff")),
            ("dock_image", json!("00000000".repeat(4096))),
            ("dock_image", json!("00000zff".repeat(4096))),
            ("tray_style", json!("other")),
            ("dock_style", json!("")),
            ("tray_color", json!("#123")),
            ("dock_color", json!("00aabb")),
            ("tray_color", json!("#abé12")),
            ("dock_color", json!("#f0z000")),
            ("dock_size", json!("medium")),
            ("dock_label", json!("value-only")),
            ("dock_tag", json!("1234")),
            ("dock_tag", json!("中文")),
            ("dock_tag", json!("A-B")),
            ("dock_tag", json!("")),
            ("dock_tag", json!("A\nB")),
            ("dock_position", json!({"monitor":"M","x":10001,"y":0})),
            ("dock_position", json!({"monitor":"M","x":0,"y":10001})),
            (
                "dock_position",
                json!({"monitor":"x".repeat(257),"x":0,"y":0}),
            ),
        ] {
            let mut bad = raw.clone();
            bad[key] = invalid;
            assert!(
                !serde_json::from_value::<Preference>(bad)
                    .unwrap()
                    .valid_appearance(),
                "{key}"
            );
        }
    }

    #[test]
    fn first_background_save_retains_first_run_settings_without_a_ui_edit() {
        let dir =
            std::env::temp_dir().join(format!("batteryhub-first-save-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Settings::save_language(&dir, Some("de")).unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        assert!(m.settings_dirty);
        m.persist(false);
        let again = Monitor::from_dir(dir.clone()).unwrap();
        assert!(
            !again.settings_dirty && again.settings.standard_portable && again.settings.welcome
        );
        assert_eq!(again.settings.game_mode, "auto");
        assert_eq!(again.settings.language.as_deref(), Some("de"));
        for path in std::fs::read_dir(&dir).unwrap() {
            std::fs::remove_file(path.unwrap().path()).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn first_run_is_distinct_from_legacy_serde_defaults() {
        let d = std::env::temp_dir().join(format!("batteryhub-first-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("settings.json");
        let fresh = Settings::read_from(&d).unwrap();
        assert_eq!(fresh.tray_mode, "single");
        assert_eq!(fresh.tray_style, "classic");
        assert_eq!(fresh.device_tray_style, "halo");
        assert_eq!(fresh.game_mode, "auto");
        assert!(
            !fresh.game_overlay.edge && !fresh.game_overlay.enabled && fresh.game_overlay.valid()
        );
        assert!(fresh.island.valid() && fresh.island.enabled && !fresh.show_offline_icons);
        assert!(fresh.normal_sound.valid() && fresh.shortcuts.valid(None));
        Settings::save_language(&d, Some("de")).unwrap();
        let setup = Settings::read_from(&d).unwrap();
        assert_eq!(setup.language.as_deref(), Some("de"));
        assert_eq!(setup.game_mode, "auto");
        assert_eq!(fresh.island.visibility, "events");
        assert_eq!(setup.island, fresh.island);
        std::fs::write(
            &path,
            br#"{"island":{"enabled":false,"visibility":"edge"}}"#,
        )
        .unwrap();
        let opted_out = Settings::read_from(&d).unwrap();
        assert!(!opted_out.island.enabled);
        assert_eq!(opted_out.island.visibility, "edge");
        std::fs::write(&path, br#"{"interval":90,"language":"de"}"#).unwrap();
        let old = Settings::read_from(&d).unwrap();
        assert_eq!(old.game_mode, "off");
        assert!(!old.island.enabled);
        assert!(
            old.game_overlay.edge
                && old.show_offline_icons
                && old.normal_sound.event_tones.is_empty()
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(d).unwrap();
    }

    #[test]
    fn icon_visibility_defaults_and_overrides_survive_settings_roundtrips() {
        use serde_json::json;
        let mut s: Settings = serde_json::from_value(json!({
            "dock_enabled": true,
            "devices": {"mouse": {"alias": "Desk mouse"}}
        }))
        .unwrap();
        let mut d = Device {
            key: "mouse".into(),
            connected: false,
            asleep: true,
            ..Default::default()
        };
        assert!(s.show_offline_icons && s.show_sleeping_icons);
        assert_eq!(s.pref(&d.key).show_offline_icons, None);
        assert_eq!(s.pref(&d.key).show_sleeping_icons, None);
        assert!(s.in_tray(&d) && s.on_taskbar(&d) && s.shares_tray_icon(&d));

        // A disconnected device uses the offline rule, even if asleep is set.
        s.show_offline_icons = false;
        assert!(!s.icons_visible(&d));
        d.connected = true;
        assert!(s.icons_visible(&d));
        let pref = s.edit(&d.key);
        pref.show_sleeping_icons = Some(false);
        pref.show_offline_icons = Some(true);
        let mut s: Settings = serde_json::from_value(json!(s)).unwrap();
        assert!(!s.icons_visible(&d));
        assert!(s.visible(&d));
        d.connected = false;
        assert!(s.shares_tray_icon(&d) && s.on_taskbar(&d));
        d.key = "other".into();
        assert!(!s.icons_visible(&d));
        d.key = "mouse".into();
        s.edit(&d.key).show_offline_icons = None;
        assert!(!s.icons_visible(&d));
        d.connected = true;
        s.edit(&d.key).show_sleeping_icons = None;
        assert!(s.icons_visible(&d));
        s.edit(&d.key).hidden = true;
        assert!(!s.icons_visible(&d));
    }

    #[test]
    fn shell_filters_match_snapshot_when_a_receiver_stops_reporting() {
        let s = Settings {
            show_sleeping_icons: false,
            show_offline_icons: true,
            ..Default::default()
        };
        for (mut d, reason) in [
            (Device::default(), "sleeping"),
            (
                Device {
                    poll_deferred: true,
                    ..Default::default()
                },
                "deferred",
            ),
            (
                Device {
                    radio_silent: true,
                    ..Default::default()
                },
                "radioSilent",
            ),
            (
                Device {
                    no_response: true,
                    ..Default::default()
                },
                "noResponse",
            ),
        ] {
            d.connected = true;
            d.asleep = true;
            let snapshot = d.external_reading();
            assert_eq!(snapshot["readingReason"], reason);
            assert_eq!(snapshot["asleep"], reason == "sleeping");
            assert_eq!(s.icons_visible(&d), reason != "sleeping");
        }
    }

    #[test]
    fn temporary_icon_filters_preserve_all_destinations_and_saved_positions() {
        let mut s = Settings {
            dock_enabled: true,
            show_offline_icons: false,
            show_sleeping_icons: false,
            ..Default::default()
        };
        let pos = DockPosition {
            monitor: "Display 2".into(),
            x: 8275,
            y: 1600,
        };
        let mut d = Device {
            key: "desk".into(),
            ..Default::default()
        };
        for (location, tray, bar) in [
            (DisplayLocation::Default, true, true),
            (DisplayLocation::Tray, true, false),
            (DisplayLocation::Taskbar, false, true),
            (DisplayLocation::Both, true, true),
        ] {
            let p = s.edit(&d.key);
            p.display_location = location;
            p.dock_floating = true;
            p.dock_position = Some(pos.clone());
            for (connected, asleep) in [(false, false), (true, true)] {
                d.connected = connected;
                d.asleep = asleep;
                assert!(!s.in_tray(&d) && !s.on_taskbar(&d) && !s.shares_tray_icon(&d));
                assert!(s.visible(&d));
                // A newly connected device waiting for its first gauge is
                // already awake, even when its percentage is still unknown.
                d.connected = true;
                d.asleep = false;
                assert_eq!((s.in_tray(&d), s.on_taskbar(&d)), (tray, bar));
                assert_eq!(s.shares_tray_icon(&d), tray);
                let p = &s.devices[&d.key];
                assert!(p.dock_floating);
                assert_eq!(p.dock_position.as_ref(), Some(&pos));
                assert_eq!(p.display_location, location);
            }
        }
    }

    #[test]
    fn sleeping_icons_leave_the_aggregate_only_after_the_hold_and_return_on_wake() {
        let mut m = Monitor::default();
        m.settings.show_sleeping_icons = false;
        m.settings.show_offline_icons = false;
        m.settings.dock_enabled = true;
        let now = 1_760_000_000;
        let live = Device {
            key: "keyboard".into(),
            kind: "keyboard".into(),
            percent: 60,
            grace_sec: 1800,
            ..Default::default()
        };
        let sleep = Device {
            asleep: true,
            percent: -1,
            ..live.clone()
        };
        m.accept(vec![live.clone()], now);
        // The first sleep transition is provisional. Confirm it with a
        // second report after the receiver's two-second debounce.
        m.accept(vec![sleep.clone()], now + 10);
        m.accept(vec![sleep], now + 13);
        let held = &m.devices[0];
        assert!(held.holding() && m.settings.shares_tray_icon(held));
        assert!(m.settings.on_taskbar(held));
        assert_eq!(m.tray_meter().0, Some(60));
        assert!(m.expire_sleep_holds(now + 10 + SLEEP_HOLD_SEC));
        let asleep = m.visible().next().unwrap();
        assert!(asleep.asleep && !m.settings.icons_visible(asleep));
        assert_eq!(m.tray_reading().0, None);
        assert_eq!(m.history.last_sample(&live.key).unwrap().percent, 60);
        assert_eq!(m.status()["devices"].as_array().unwrap().len(), 1);
        let events = m.accept(vec![Device { percent: 4, ..live }], now + 100);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1, Alert::Emergency);
        assert_eq!(m.history.last_sample("keyboard").unwrap().percent, 4);
        assert_eq!(m.tray_meter(), (Some(4), Severity::Emergency));
        assert!(m.settings.on_taskbar(&m.devices[0]));
    }

    #[test]
    fn combined_source_ignores_individual_artwork_and_tracks_an_optional_preferred_device() {
        let mut m = Monitor {
            devices: crate::demo(),
            ..Default::default()
        };
        m.devices[0].percent = 58;
        m.settings.edit("demo:keyboard").tray_color = Some("#0055ff".into());
        m.settings.edit("demo:headset").levels = Some([70, 60, 20]);
        m.settings.edit("demo:gamepad").display_location = DisplayLocation::Taskbar;
        assert_eq!(m.minimum(), Some(18));
        assert_eq!(m.tray_source().unwrap().0.key, "demo:keyboard");
        m.settings.tray_focus = Some("demo:headset".into());
        assert_eq!(m.tray_reading(), (Some(58), [70, 60, 20]));
        assert_eq!(m.tray_meter(), (Some(58), Severity::Critical));
        assert_eq!(m.tray_source().unwrap().0.key, "demo:headset");
        m.settings.edit("demo:headset").display_location = DisplayLocation::Both;
        assert_eq!(m.tray_meter(), (Some(58), Severity::Critical));
        m.settings.edit("demo:mouse").display_location = DisplayLocation::Tray;
        m.settings.tray_focus = Some("demo:mouse".into());
        assert_eq!(m.tray_meter(), (Some(58), Severity::Normal));
        m.devices[0].connected = false;
        assert_eq!(m.tray_meter().0, Some(18));
        m.devices[0].connected = true;
        assert_eq!(m.tray_meter().0, Some(58));
        m.settings.edit("demo:mouse").display_location = DisplayLocation::Taskbar;
        assert_eq!(m.tray_meter().0, Some(18));
        m.settings.edit("demo:mouse").display_location = DisplayLocation::Both;
        assert_eq!(m.minimum(), Some(18));
        m.settings.tray_mode = "device".into();
        assert_eq!(m.tray_meter().0, Some(18));
        m.settings.tray_mode = "single".into();
        assert_eq!(m.tray_meter().0, Some(58));
    }

    #[test]
    fn legacy_tray_appearance_is_copied_once_then_modes_persist_independently() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-tray-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let path = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        save(
            &path,
            &serde_json::json!({"tray_mode":"device","tray_style":"glyph","tray_color":"#ffaa33"}),
        )
        .unwrap();
        let mut old = Settings::read_from(&dir).unwrap();
        assert_eq!(old.device_tray_style, "glyph");
        assert_eq!(old.device_tray_color, "#ffaa33");
        old.tray_mode = "single".into();
        old.tray_style = "number".into();
        old.tray_color = "#48b4ac".into();
        save(&path, &old).unwrap();
        let saved = Settings::read_from(&dir).unwrap();
        assert_eq!(saved.tray_style, "number");
        assert_eq!(saved.tray_color, "#48b4ac");
        assert_eq!(saved.device_tray_style, "glyph");
        assert_eq!(saved.device_tray_color, "#ffaa33");
        assert!(saved.valid_tray_defaults());
        old.device_tray_style = "device".into();
        save(&path, &old).unwrap();
        assert_eq!(
            Settings::read_from(&dir).unwrap().device_tray_style,
            "device"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blocked_settings_retry_until_success_and_never_leave_partial_files() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-retry-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let path = dir.join("settings.json");
        fs::create_dir_all(&path).unwrap();
        m.settings.interval = 301;
        for edited in [true, false] {
            m.persist(edited);
            assert!(m.settings_dirty && m.error.is_some());
            assert!(dir.join("status.json").exists());
            assert!(!fs::read_dir(&dir).unwrap().any(|f| {
                f.unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "tmp")
            }));
        }
        fs::remove_dir(&path).unwrap();
        m.persist(false);
        assert!(m.error.is_none() && !m.settings_dirty);
        assert_eq!(
            Monitor::from_dir(dir.clone()).unwrap().settings.interval,
            301
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn blocked_learning_cleanup_cannot_undo_preferences_and_retries_after_restart() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-purge-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let blocker = dir.join(STUDY);
        fs::create_dir_all(&blocker).unwrap();
        let model = dir.join("runtime-learning.json");
        fs::write(&model, b"{}").unwrap();
        m.settings.record = false;
        m.settings.interval = 200;
        m.persist(true);
        assert!(m.error.is_some() && m.purge_learning && !m.settings_dirty);
        assert!(!model.exists());
        let mut reopened = Monitor::from_dir(dir.clone()).unwrap();
        assert!(!reopened.settings.record);
        assert_eq!(reopened.settings.interval, 200);
        fs::remove_dir(&blocker).unwrap();
        fs::write(&blocker, b"{}").unwrap();
        reopened.persist(false);
        assert!(!blocker.exists());
        assert!(reopened.error.is_none() && !reopened.purge_learning && !model.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn status_only_update_cannot_extend_grace_or_add_history_points() {
        let mut m = Monitor::default();
        let start = 1_790_000_000;
        let mut d=Device{key:"bt:change".into(),percent:50,grace_sec:600,
         reception:Some(serde_json::from_value(serde_json::json!({"state":"received","samples":[{"name":"","source":"BLE","at":start,"raw":50}]})).unwrap()),
         ..Default::default()};
        m.accept(vec![d.clone()], start);
        for t in [300, 500] {
            d.charging = !d.charging;
            let s = &mut d.reception.as_mut().unwrap().samples[0];
            s.charging = d.charging;
            s.status_at = Some(start + t);
            m.receive_power(vec![d.clone()], start + t);
            assert_eq!(m.devices[0].charging, d.charging);
            assert_eq!(m.last[&d.key].time, Some(start));
            assert_eq!(m.cache[0].0[&d.key].0, start);
            assert_eq!(m.history.last_sample(&d.key).unwrap().time, start);
        }
        m.accept(vec![], start + 601);
        assert!(m.cache[0].0.is_empty());
    }
    #[test]
    fn recent_radio_silence_expires_without_retiming_the_gauge_or_learning() {
        for kind in ["keyboard", "mouse", "controller", "headset"] {
            let mut m = Monitor::default();
            m.settings.show_sleeping_icons = false;
            m.settings.show_offline_icons = true;
            let live = Device {
                key: "receiver".into(),
                kind: kind.into(),
                percent: 20,
                grace_sec: 150,
                usb_id: Some((1, 2)),
                ..Default::default()
            };
            let silent = Device {
                connected: false,
                radio_silent: true,
                percent: -1,
                ..live.clone()
            };
            let start = 1_760_000_000;
            m.accept(vec![live.clone()], start);
            for age in [10, 13, 73, 149, 150, 300] {
                let now = start + age;
                assert!(m.accept(vec![silent.clone()], now).is_empty());
                let d = &m.devices[0];
                let expected_sleep = (13..150).contains(&age);
                assert_eq!(d.sleeping_for_display(), expected_sleep, "{kind} {now}");
                assert_eq!(m.settings.icons_visible(d), !expected_sleep || d.holding());
                assert!(!d.live() && !d.current_battery_report() && !d.reported_sleep());
                assert_eq!((d.percent, d.cached_at), (20, Some(start)));
                assert_eq!(m.history.last_sample(&d.key).unwrap().time, start);
                let row = &m.status()["devices"][0];
                assert_eq!(row["asleep"], expected_sleep);
                assert_eq!(row["readingAgeSeconds"], age);
            }
            m.accept(
                vec![Device {
                    percent: 19,
                    ..live
                }],
                start + 301,
            );
            let d = &m.devices[0];
            assert!(d.live() && !d.sleeping_for_display() && m.settings.icons_visible(d));
            assert_eq!((d.percent, m.last[&d.key].time), (19, Some(start + 301)));
        }
    }

    #[test]
    fn radio_confirmation_distinguishes_a_link_reply_from_a_missing_reply() {
        let mut m = Monitor::default();
        let d = Device {
            key: "radio".into(),
            kind: "keyboard".into(),
            percent: 61,
            grace_sec: 300,
            input_id: Some((144, 235)),
            ..Default::default()
        };
        let quiet = Device {
            connected: false,
            radio_silent: true,
            percent: -1,
            ..d.clone()
        };
        m.accept(vec![d.clone()], 100);
        for now in [110, 111, 112, 171] {
            m.accept(vec![quiet.clone()], now);
            let row = &m.status()["devices"][0];
            assert_eq!(row["readingState"], "lastKnown");
            assert_eq!(row["readingReason"], "radioSilent");
            assert_eq!(row["lastReadingAt"], 100);
            assert_eq!(row["asleep"], now >= 112);
            assert_eq!(row["holding"], now < 170);
            let device = &m.devices[0];
            assert!(!device.reported_sleep());
            assert!(device.radio_silent && !device.no_response && !device.live());
            assert_eq!(device.external_reading()["readingReason"], "radioSilent");
        }
        m.accept(vec![d.clone()], 175);
        m.accept(vec![quiet], 180);
        let active = HashSet::from([d.key.clone()]);
        assert!(m.apply_activity(&active));
        assert!(!m.apply_activity(&active));
        assert!(m.confirming(Feed::Standard, &d.key));
        assert!(!m.needs_link_retry() && !m.take_link_wake());
        assert!(!m.devices[0].holding() && !m.devices[0].live());
        assert_eq!(m.status()["devices"][0]["readingReason"], "pending");
        assert_eq!(m.status()["devices"][0]["lastReadingAt"], 175);
        m.accept(vec![], 183);
        assert_eq!(m.status()["devices"][0]["readingReason"], "noResponse");
        m.accept(vec![d], 190);
        assert_eq!(m.status()["devices"][0]["readingReason"], "reported");
        assert!(m.devices[0].live());
    }

    #[test]
    fn negative_link_evidence_cannot_promote_residual_battery_bytes() {
        for radio_silent in [false, true] {
            let d = Device {
                key: "radio".into(),
                radio_silent,
                no_response: !radio_silent,
                charging: true,
                millivolts: 4200,
                percent: 100,
                full_signal: true,
                ..Default::default()
            };
            assert!(!d.live());
            let row = &normalize(vec![d])[0];
            assert!(!row.live() && !row.charging && !row.full_signal);
            assert_eq!((row.percent, row.millivolts), (-1, 0));
        }
    }

    #[test]
    fn missing_radio_and_reported_sleep_share_age_but_not_reason() {
        let mut m = Monitor::default();
        let d = Device {
            key: "radio".into(),
            name: "Radio".into(),
            percent: 62,
            grace_sec: 600,
            ..Default::default()
        };
        m.accept(vec![d.clone()], 100);
        assert_eq!(m.status()["devices"][0]["readingState"], "current");
        m.accept(vec![], 110);
        m.accept(vec![], 580);
        let row = &m.status()["devices"][0];
        assert_eq!(row["readingState"], "lastKnown");
        assert_eq!(row["readingReason"], "noResponse");
        assert_eq!(row["asleep"], false);
        assert_eq!(row["readingAgeSeconds"], 480);
        m.accept(
            vec![Device {
                asleep: true,
                percent: -1,
                ..d.clone()
            }],
            590,
        );
        assert_eq!(m.status()["devices"][0]["readingReason"], "sleeping");
        m.accept(
            vec![Device {
                percent: -1,
                charging: true,
                ..d
            }],
            600,
        );
        assert_eq!(m.status()["devices"][0]["readingReason"], "charging");
        assert_eq!(m.status()["devices"][0]["lastReadingAt"], 100);
        m.accept(vec![], 800);
        m.accept(vec![], 810);
        assert_eq!(m.status()["devices"][0]["readingState"], "disconnected");
    }
    #[test]
    fn charging_report_does_not_renew_a_retained_level() {
        let mut cache = Cache::default();
        let mut d = Device {
            key: "headset".into(),
            percent: 42,
            grace_sec: 60,
            usb_id: Some((0x054c, 0x0d5e)),
            ..Default::default()
        };
        cache.update(vec![d.clone()], 100);
        d.cached_at = Some(99);
        d.charging = true;
        d.millivolts = 3900;
        let row = &cache.update(vec![d.clone()], 120)[0];
        assert_eq!(
            (row.percent, row.cached_at, row.millivolts),
            (42, Some(99), 0)
        );
        assert!(row.charging && !row.live());
        d.asleep = true;
        assert!(!cache.update(vec![d], 121)[0].charging);
        assert!(cache.update(vec![], 161).is_empty());
    }

    #[test]
    fn swapped_unit_does_not_replay_another_batterys_cache_or_accept_late_events() {
        let mut m = Monitor::default();
        let before = Device {
            key: "item".into(),
            percent: 82,
            grace_sec: 120,
            kind: "mouse".into(),
            input_id: Some((1, 2)),
            battery_identity: Some("0001:0002:s=a".into()),
            ..Default::default()
        };
        let replacement = Device {
            percent: -1,
            battery_identity: Some("0001:0002:s=b".into()),
            ..before.clone()
        };
        let mut cache = Cache::default();
        cache.update(vec![before.clone()], 100);
        assert_eq!(cache.update(vec![replacement.clone()], 101)[0].percent, -1);
        assert!(cache.update(vec![], 102).is_empty());
        m.accept(vec![before.clone()], 100);
        m.accept(
            vec![Device {
                radio_silent: true,
                connected: false,
                ..replacement.clone()
            }],
            101,
        );
        assert_eq!(m.devices[0].percent, -1);
        assert!(m.devices[0].cached_at.is_none());
        assert!(m.tray_meter().0.is_none());
        m.accept(
            vec![Device {
                percent: 36,
                ..replacement
            }],
            102,
        );
        m.receive_power(vec![before], 103);
        assert_eq!(m.devices[0].percent, 36);
    }

    #[test]
    fn silent_replacement_cannot_recover_the_previous_units_chart_after_restart() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-swap-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let now = Utc::now().timestamp() - 60;
        let before = Device {
            key: "swap".into(),
            percent: 82,
            charging: true,
            battery_identity: Some("0001:0002:s=a".into()),
            ..Default::default()
        };
        let replacement = Device {
            key: before.key.clone(),
            percent: -1,
            connected: false,
            radio_silent: true,
            battery_identity: Some("0001:0002:s=b".into()),
            ..Default::default()
        };
        m.accept(vec![before], now);
        assert_eq!(m.history.last_sample("swap").unwrap().percent, 82);
        m.accept(vec![replacement.clone()], now + 1);
        m.close();
        fs::write(dir.join("runtime-learning.json"), b"truncated").unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.devices[0].percent, -1);
        assert!(m.history.last_sample("swap").is_none());
        assert_eq!(m.history.summary(&replacement, now + 2, 1).count, 1);
        m.accept(
            vec![Device {
                percent: 23,
                connected: true,
                radio_silent: false,
                ..replacement
            }],
            now + 3,
        );
        let next = m.history.last_sample("swap").unwrap();
        assert_eq!(next.percent, 23);
        assert!(next.gap);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn offset_timer_retires_only_its_device_without_recording_a_cached_sample() {
        let mut m = Monitor::default();
        let now = 1_760_000_100;
        let live = Device {
            key: "rebased".into(),
            kind: "keyboard".into(),
            percent: 71,
            ..Default::default()
        };
        m.accept(
            vec![
                live.clone(),
                Device {
                    key: "other-unchanged".into(),
                    ..live.clone()
                },
            ],
            now,
        );
        assert!(m.retire_idle(&[live.key.clone(), "absent".into()]));
        let d = m.devices.iter().find(|d| d.key == live.key).unwrap();
        assert!(d.idle_retained() && !d.live());
        assert_eq!((d.percent, d.cached_at), (71, Some(now)));
        assert_eq!(d.presentation().percent, 71);
        assert!(d.presentation().live() && !d.live());
        assert_eq!(m.history.summary(d, now + 60, 1).count, 1);
        assert!(
            m.devices
                .iter()
                .any(|d| d.key == "other-unchanged" && d.live())
        );
        assert!(!m.retire_idle(std::slice::from_ref(&live.key)));
        m.accept(vec![live.clone()], now + 61);
        assert!(
            m.devices
                .iter()
                .any(|d| d.key == live.key && d.live() && !d.idle_guarded)
        );
    }

    #[test]
    fn display_hold_expires_without_polling_and_never_renews_a_reading() {
        for (feed, key, kind) in [
            (Feed::Standard, "a", "keyboard"),
            (Feed::Standard, "b", "headset"),
            (Feed::Custom, "custom:c", "other"),
        ] {
            let mut m = Monitor::default();
            let live = Device {
                key: key.into(),
                kind: kind.into(),
                percent: 19,
                grace_sec: 1800,
                ..Device::default()
            };
            let quiet = Device {
                asleep: true,
                percent: -1,
                ..live.clone()
            };
            m.receive(feed, vec![live.clone()], 1_760_000_100);
            for t in [1_760_000_110, 1_760_000_113, 1_760_000_139, 1_760_000_169] {
                assert!(m.receive(feed, vec![quiet.clone()], t).is_empty());
                let d = &m.devices[0];
                assert!(d.holding() && !d.live() && !d.charging);
                assert_eq!(d.cached_at, Some(1_760_000_100));
                assert_eq!(m.tray_meter().0, Some(19));
                assert_eq!(m.history.summary(d, t, 1).count, 1);
                assert_eq!(m.status()["devices"][0]["low"], false);
            }
            assert!(!m.expire_sleep_holds(1_760_000_169));
            assert!(m.expire_sleep_holds(1_760_000_170));
            assert_eq!(m.tray_meter().0, None);
            assert!(m.devices[0].asleep && !m.devices[0].holding());
            m.receive(feed, vec![quiet.clone()], 1_760_000_185);
            assert!(!m.devices[0].holding());
            m.receive(feed, vec![live.clone()], 1_760_000_200);
            m.receive(feed, vec![quiet.clone()], 1_760_000_201);
            assert!(m.devices[0].holding());
            m.receive(
                feed,
                vec![Device {
                    connected: false,
                    asleep: false,
                    ..quiet
                }],
                1_760_000_205,
            );
            assert!(!m.devices[0].holding());
        }
    }

    #[test]
    fn positive_link_without_gauge_ends_sleep_and_repeats_cannot_extend_pending() {
        for (feed, key) in [(Feed::Standard, "wake"), (Feed::Custom, "custom:wake")] {
            let mut m = Monitor::default();
            let fresh = Device {
                key: key.into(),
                percent: 12,
                grace_sec: 300,
                ..Default::default()
            };
            let waiting = Device {
                percent: -1,
                ..fresh.clone()
            };
            let asleep = Device {
                asleep: true,
                ..waiting.clone()
            };
            m.receive(feed, vec![fresh.clone()], 100);
            for t in [105, 108] {
                m.receive(feed, vec![asleep.clone()], t);
            }
            assert_eq!(m.minimum(), Some(12));
            m.receive(feed, vec![waiting.clone()], 110);
            assert_eq!(m.minimum(), None);
            assert!(!m.devices[0].asleep && !m.devices[0].holding());
            assert_eq!(m.devices[0].cached_at, Some(100));
            m.receive(feed, vec![fresh], 120);
            for t in [130, 140, 189] {
                m.receive(feed, vec![waiting.clone()], t);
                assert_eq!(m.devices[0].pending_until, Some(190));
                assert_eq!(m.devices[0].cached_at, Some(120));
                assert_eq!(m.minimum(), None);
            }
            m.receive(feed, vec![waiting], 190);
            assert_eq!(m.devices[0].pending_until, None);
        }
    }

    #[test]
    fn sleep_hold_keeps_order_and_is_cancelled_by_a_real_reading() {
        let mut m = Monitor::default();
        let a = Device {
            key: "a".into(),
            kind: "mouse".into(),
            percent: 40,
            ..Default::default()
        };
        let b = Device {
            key: "b".into(),
            kind: "keyboard".into(),
            percent: 70,
            ..Default::default()
        };
        m.accept(vec![a.clone(), b.clone()], 100);
        for t in [110, 115] {
            m.accept(
                vec![
                    Device {
                        asleep: true,
                        percent: -1,
                        ..a.clone()
                    },
                    b.clone(),
                ],
                t,
            );
            assert_eq!(m.devices[0].key, "a");
            assert_eq!(m.minimum(), Some(40));
        }
        m.accept(
            vec![
                Device {
                    percent: 85,
                    charging: true,
                    ..a
                },
                b,
            ],
            120,
        );
        assert!(!m.devices[0].holding());
        assert_eq!(m.minimum(), Some(70));
        assert!(!m.expire_sleep_holds(180));
    }

    #[test]
    fn quiet_radio_and_detached_receiver_have_distinct_lifetimes() {
        for kind in ["mouse", "keyboard"] {
            let mut m = Monitor::default();
            let live = Device {
                key: kind.into(),
                kind: kind.into(),
                percent: 71,
                charging: true,
                grace_sec: 1800,
                input_id: Some((123, 456)),
                ..Device::default()
            };
            let quiet = Device {
                connected: false,
                radio_silent: true,
                percent: -1,
                ..live.clone()
            };
            m.accept(vec![live.clone()], 100);
            m.accept(vec![quiet.clone()], 110);
            m.accept(vec![quiet.clone()], 113);
            let d = &m.devices[0];
            assert!(d.connected && d.asleep && !d.live() && !d.charging);
            assert_eq!(
                (d.percent, d.cached_at, m.minimum()),
                (71, Some(100), Some(71))
            );
            m.receive_power(vec![live.clone()], 114);
            assert!(m.devices[0].live());
            let mut detached = vec![];
            m.include_detached(&mut detached, |row| {
                if row.usb_id.or(row.input_id) == Some((123, 456)) {
                    crate::hid::Absence::Removed
                } else {
                    crate::hid::Absence::Unconfirmed
                }
            });
            m.accept(detached, 120);
            let mut detached = vec![];
            m.include_detached(&mut detached, |_| crate::hid::Absence::Removed);
            m.accept(detached, 123);
            assert!(!m.devices[0].connected && !m.devices[0].asleep);
            assert_eq!(m.devices[0].cached_at, Some(114));
            m.accept(vec![quiet], 2000);
            assert!(!m.devices[0].connected);
        }
    }

    #[test]
    fn equal_gauge_does_not_hide_hardware_status_or_resolution_changes() {
        let mut m = Monitor::default();
        let mut d=Device{key:"bt:pair".into(),percent:70,batteries:vec![crate::Component{name:"A".into(),percent:70,..Default::default()}],
         reception:Some(serde_json::from_value(serde_json::json!({"state":"received","samples":[{"name":"A","source":"radio","raw":70,"at":100,"step":10}]})).unwrap()),
         ..Default::default()};
        m.accept(vec![d.clone()], 100);
        d.batteries[0].muted = true;
        d.batteries[0].low_signal = true;
        assert_eq!(m.receive_power(vec![d.clone()], 101).len(), 1);
        assert!(m.devices[0].batteries[0].muted && hardware_warning(&m.devices[0]));
        assert!(m.receive_power(vec![d.clone()], 102).is_empty());
        d.reception.as_mut().unwrap().samples[0].step = Some(1);
        m.receive_power(vec![d.clone()], 103);
        assert!(!m.devices[0].reception.as_ref().unwrap().repeated("A"));
        d.batteries[0].low_signal = false;
        d.batteries[0].full = true;
        d.batteries[0].full_signal = true;
        m.settings.full = true;
        assert_eq!(m.receive_power(vec![d.clone()], 104)[0].1, Alert::Full);
        assert_eq!(m.last["bt:pair"].time, Some(103));
        assert!(m.receive_power(vec![d], 105).is_empty());
    }

    #[test]
    fn late_notifications_are_accepted_once_and_never_refresh_other_devices() {
        let mut m = Monitor::default();
        m.accept(
            vec![Device {
                key: "other".into(),
                percent: 56,
                ..Default::default()
            }],
            100,
        );
        let sample = |at| {
            Device{
            key:"bt:sample".into(),name:"test".into(),kind:"headset".into(),percent:65,
            library_id:Some("test".into()),
            reception:Some(serde_json::from_value(serde_json::json!({"state":"listening","samples":[{"name":"","source":"GATT","raw":65,"at":at}]})).unwrap()),
            ..Default::default()
        }
        };
        m.receive_power(vec![sample(102)], 102);
        assert_eq!(m.last["bt:sample"].time, Some(102));
        m.receive_power(vec![sample(102)], 107);
        assert_eq!(m.last["bt:sample"].time, Some(102));
        m.receive_power(vec![sample(109)], 109);
        assert_eq!(m.last["bt:sample"].time, Some(109));
        let mut late = sample(103);
        late.percent = 3;
        late.reception.as_mut().unwrap().samples[0].raw = 3;
        assert!(m.receive_power(vec![late], 110).is_empty());
        assert_eq!(m.last["bt:sample"].time, Some(109));
        let mut status = sample(108);
        status.charging = true;
        status.percent = 2;
        let cell = &mut status.reception.as_mut().unwrap().samples[0];
        cell.raw = 2;
        cell.status_at = Some(111);
        cell.charging = true;
        assert!(m.receive_power(vec![status], 111).is_empty());
        let current = m.devices.iter().find(|d| d.key == "bt:sample").unwrap();
        assert!(current.charging);
        assert_eq!(current.percent, 65);
        assert_eq!(m.last["bt:sample"].time, Some(109));
        assert_eq!(current.reception.as_ref().unwrap().samples[0].at, 109);
        let mut delayed = sample(110);
        delayed.percent = 64;
        delayed.reception.as_mut().unwrap().samples[0].raw = 64;
        m.receive_power(vec![delayed], 112);
        assert!(
            m.devices
                .iter()
                .any(|d| d.key == "bt:sample" && d.charging && d.percent == 64)
        );
        assert_eq!(m.last["other"].time, Some(100));
    }

    #[test]
    fn queued_partial_cannot_switch_back_to_previous_usb_transport() {
        let mut m = Monitor::default();
        let row = |pid, percent| Device {
            key: "headset".into(),
            usb_id: Some((33, pid)),
            percent,
            ..Default::default()
        };
        m.accept(vec![row(41, 83)], 100);
        m.accept(vec![row(42, 82)], 110);
        assert!(m.receive_power(vec![row(41, 1)], 111).is_empty());
        assert_eq!(m.last["headset"].time, Some(110));
        assert_eq!(m.devices[0].usb_id, Some((33, 42)));
        assert_eq!(m.minimum(), Some(82));
        m.receive_power(vec![row(42, 81)], 112);
        assert_eq!(m.last["headset"].time, Some(112));
        assert_eq!(m.minimum(), Some(81));
    }

    #[test]
    fn a_busy_receiver_retires_the_gauge_but_not_its_connection_or_history() {
        use crate::hid::Absence;
        let mut m = Monitor::default();
        let d = Device {
            key: "meter".into(),
            usb_id: Some((31, 41)),
            grace_sec: 0,
            percent: 55,
            charging: true,
            ..Default::default()
        };
        m.accept(vec![d.clone()], 100);
        for t in [101, 106, 117] {
            let mut rows = vec![];
            m.include_detached(&mut rows, |_| Absence::Unavailable);
            m.include_detached(&mut rows, |_| Absence::Unavailable);
            assert_eq!(rows.len(), 1);
            assert!(rows[0].poll_deferred && rows[0].replayed);
            assert!(m.accept(rows, t).is_empty());
            let old = &m.devices[0];
            assert!(old.connected && !old.live() && !old.charging);
            assert_eq!((old.percent, old.cached_at), (55, Some(100)));
            assert_eq!(m.minimum(), None);
        }
        let mut rows = vec![Device {
            percent: 54,
            charging: false,
            ..d
        }];
        m.include_detached(&mut rows, |_| Absence::Unavailable);
        assert_eq!(rows.len(), 1);
        m.accept(rows, 121);
        assert_eq!(m.minimum(), Some(54));
        assert_eq!(m.last["meter"].time, Some(121));
    }

    #[test]
    fn detached_usb_without_input_id_cannot_survive_on_grace_cache() {
        let mut m = Monitor::default();
        let d = Device {
            key: "audio".into(),
            usb_id: Some((31, 41)),
            grace_sec: 600,
            percent: 55,
            charging: true,
            ..Default::default()
        };
        m.accept(vec![d.clone()], 100);
        let mut live = vec![d];
        m.include_detached(&mut live, |_| crate::hid::Absence::Removed);
        assert_eq!(live.len(), 1);
        for t in [101, 104] {
            let mut rows = vec![];
            m.include_detached(&mut rows, |row| {
                assert_eq!(row.usb_id, Some((31, 41)));
                crate::hid::Absence::Removed
            });
            assert_eq!(rows.len(), 1);
            assert!(!rows[0].connected && !rows[0].charging);
            m.accept(rows, t);
        }
        assert!(!m.devices[0].connected);
        assert_eq!(m.devices[0].cached_at, Some(100));
        assert_eq!(m.minimum(), None);
    }

    #[test]
    fn partial_power_updates_never_refresh_siblings() {
        let mut m = Monitor::default();
        let first = Device {
            key: "mouse".into(),
            kind: "mouse".into(),
            input_id: Some((1, 2)),
            percent: 70,
            ..Device::default()
        };
        let second = Device {
            key: "keyboard".into(),
            kind: "keyboard".into(),
            input_id: Some((3, 4)),
            percent: 56,
            ..Device::default()
        };
        m.accept(vec![first.clone(), second.clone()], 100);
        m.receive_power(
            vec![Device {
                charging: true,
                ..first.clone()
            }],
            110,
        );
        assert_eq!(m.last["keyboard"].time, Some(100));
        assert_eq!(m.last["mouse"].time, Some(110));
        assert!(m.devices.iter().all(Device::live));
        m.receive_power(vec![first], 111);
        assert!(m.devices.iter().all(|d| !d.charging));
        assert_eq!(m.last["keyboard"].time, Some(100));
    }

    #[test]
    fn mute_preserves_custom_thresholds_across_saves() {
        let original = Preference {
            levels: Some([30, 15, 5]),
            ..Default::default()
        };
        let mut muted = Preference {
            levels: Some([0; 3]),
            ..Default::default()
        };
        muted.remember_levels(&original);
        let mut saved: Preference = serde_json::from_value(serde_json::json!(muted)).unwrap();
        saved.remember_levels(&muted);
        assert_eq!(saved.previous_levels, original.levels);
        saved.levels = saved.previous_levels;
        saved.remember_levels(&muted);
        assert_eq!(saved.levels, original.levels);
        assert!(saved.previous_levels.is_none());
    }

    #[test]
    fn waiting_listener_uses_input_without_triggering_another_scan() {
        let pair = (0x1234, 0x1235);
        let waiting = Device {
            key: "passive-mouse".into(),
            kind: "mouse".into(),
            usb_id: Some(pair),
            input_id: Some(pair),
            connected: false,
            receiver_only: true,
            radio_silent: true,
            ..Default::default()
        };
        let actual = Device {
            percent: 52,
            connected: true,
            radio_silent: false,
            receiver_only: false,
            ..waiting.clone()
        };
        let mut m = Monitor::default();
        let active = HashSet::from([waiting.key.clone()]);
        for t in [100, 160, 220] {
            assert!(m.accept(vec![waiting.clone()], t).is_empty());
            assert!(m.apply_activity(&active));
            assert!(!m.devices[0].live() && m.devices[0].connected);
            assert!(!m.needs_link_retry() && !m.take_link_wake() && !m.needs_wake_scan());
            assert!(!m.needs_confirmation(Feed::Standard));
            assert!(m.follow_up(true).hid.pairs.is_empty());
            assert!(
                m.follow_up_links(false, &[pair].into())
                    .hid
                    .pairs
                    .contains(&pair)
            );
            assert_eq!(m.minimum(), None);
        }
        m.receive_power(vec![actual.clone()], 221);
        assert_eq!(m.minimum(), Some(52));
        m.accept(vec![waiting], 260);
        assert!(!m.needs_confirmation(Feed::Standard));
        assert!(!m.devices[0].connected && !m.devices[0].asleep);
        assert_eq!(m.devices[0].cached_at, Some(221));
        assert_eq!(m.minimum(), None);
        m.receive_power(
            vec![Device {
                percent: 51,
                ..actual
            }],
            261,
        );
        assert_eq!(m.minimum(), Some(51));
        assert_eq!(m.devices.len(), 1);
    }

    #[test]
    fn activity_confirms_only_the_link_until_a_fresh_report() {
        let mut m = Monitor::default();
        let mut mouse = Device {
            key: "mouse".into(),
            kind: "mouse".into(),
            percent: 5,
            charging: true,
            millivolts: 3600,
            ..Default::default()
        };
        m.accept(vec![mouse.clone()], 100);
        mouse.connected = false;
        m.accept(vec![mouse.clone()], 160);
        m.accept(vec![mouse.clone()], 162);
        assert!(!m.devices[0].connected);
        let keys = HashSet::from([mouse.key.clone()]);
        assert!(m.apply_activity(&keys));
        assert!(m.needs_link_retry());
        assert!(!m.apply_activity(&keys));
        assert_eq!(m.minimum(), None);
        let d = &m.devices[0];
        assert!(d.connected && !d.charging && !d.live() && !d.asleep);
        assert_eq!((d.percent, d.cached_at, d.millivolts), (5, Some(100), 0));
        m.accept(vec![mouse.clone()], 180);
        m.accept(vec![mouse.clone()], 182);
        assert!(!m.devices[0].connected);
        mouse.connected = true;
        mouse.percent = 61;
        m.accept(vec![mouse], 190);
        assert_eq!(m.minimum(), Some(61));
        assert!(!m.needs_link_retry());
        assert!(!m.apply_activity(&keys));
    }

    #[test]
    fn link_wake_survives_unrelated_feeds_and_is_consumed_once() {
        let mut m = Monitor::default();
        let sibling = Device {
            key: "sibling".into(),
            percent: 85,
            ..Default::default()
        };
        m.devices.push(sibling.clone());
        m.devices.push(Device {
            key: "keyboard".into(),
            kind: "keyboard".into(),
            connected: false,
            ..Default::default()
        });
        // Another feed already reconciled the input. A second pass sees no
        // transition, yet the standard poller still needs a targeted check.
        let active = HashSet::from(["keyboard".into()]);
        assert!(m.apply_activity(&active));
        m.receive(Feed::Custom, vec![], 100);
        m.receive(Feed::Scheduled, vec![], 101);
        m.receive_power(vec![sibling.clone()], 102);
        assert!(!m.apply_activity(&active));
        assert!(m.take_link_wake());
        let plan = m.follow_up(false);
        assert!(plan.windows.contains_key("keyboard"));
        assert!(plan.hid.untouched.contains("sibling"));

        // The keyboard can be verified immediately without rescheduling its
        // otherwise healthy peer while game mode limits full inventories.
        let mut budget = crate::idle::PollBudget::default();
        budget.update_game(std::time::Instant::now(), &m, Feed::Standard, true);
        let normal = std::time::Duration::from_secs(60);
        let game = std::time::Duration::from_secs(90);
        assert_eq!(budget.delay(Feed::Standard, normal), game);
        let query = budget.plan(&m, Feed::Standard);
        assert_eq!(query.interval("keyboard", normal), normal);
        assert_eq!(query.interval("sibling", normal), game);
        for now in 103..110 {
            m.receive_power(vec![sibling.clone()], now);
            assert!(!m.apply_activity(&active));
            assert!(!m.take_link_wake());
            assert!(m.needs_link_retry());
        }
        m.accept(
            vec![
                sibling,
                Device {
                    key: "keyboard".into(),
                    percent: 52,
                    ..Default::default()
                },
            ],
            110,
        );
        assert!(!m.needs_link_retry() && !m.take_link_wake());
    }

    #[test]
    fn link_wake_ignores_hidden_other_routes_and_already_checked_inputs() {
        let mut m = Monitor::default();
        for key in ["hidden", "custom:input", "lark:a2:input", "visible"] {
            m.devices.push(Device {
                key: key.into(),
                connected: false,
                ..Default::default()
            });
        }
        m.settings.edit("hidden").hidden = true;
        assert!(m.apply_activity(&["custom:input".into(), "lark:a2:input".into()].into()));
        assert!(m.link_retries.is_empty() && !m.take_link_wake());
        assert!(m.apply_activity(&["hidden".into()].into()));
        assert!(!m.needs_link_retry() && !m.take_link_wake());
        assert!(m.apply_activity(&["visible".into()].into()));
        assert!(m.needs_link_retry());
        m.receive_power(
            vec![Device {
                key: "visible".into(),
                percent: 45,
                ..Default::default()
            }],
            100,
        );
        assert!(!m.needs_link_retry() && !m.take_link_wake());
    }

    #[test]
    fn waking_during_sleep_hold_does_not_rank_cached_charge() {
        let mut m = Monitor::default();
        m.devices.push(Device {
            key: "receiver".into(),
            percent: 7,
            cached_at: Some(100),
            sleep_hold_until: Some(160),
            asleep: true,
            radio_silent: true,
            low_signal: true,
            ..Default::default()
        });
        assert_eq!(m.minimum(), Some(7));
        assert!(m.apply_activity(&HashSet::from(["receiver".into()])));
        let d = &m.devices[0];
        assert!(d.connected && !d.asleep && !d.radio_silent && !d.low_signal);
        assert_eq!((d.percent, d.cached_at), (7, Some(100)));
        assert_eq!(m.minimum(), None);
        assert!(m.needs_link_retry());
    }

    #[test]
    fn input_does_not_create_a_reading_on_a_cold_start() {
        let mut m = Monitor::default();
        m.accept(
            vec![Device {
                key: "kbd".into(),
                kind: "keyboard".into(),
                connected: false,
                percent: 0,
                ..Default::default()
            }],
            100,
        );
        assert!(m.apply_activity(&HashSet::from(["kbd".into()])));
        assert_eq!(m.minimum(), None);
        assert_eq!(m.devices[0].percent, -1);
    }

    #[test]
    fn windows_broadcast_discovers_devices_and_preserves_unrelated_receivers() {
        let mut m = Monitor::default();
        let empty = m.follow_up_events(false, &Default::default(), true);
        assert!(empty.discover_windows && empty.windows.is_empty());
        assert!(empty.hid.pairs.is_empty());
        let row = |key: &str, usb_id| Device {
            key: key.into(),
            usb_id,
            percent: 81,
            ..Default::default()
        };
        m.accept(
            vec![
                row("receiver", Some((1, 2))),
                row("another", Some((3, 4))),
                row("bt:first", None),
                row("hsc:external", None),
            ],
            100,
        );
        let scan = m.follow_up_events(false, &Default::default(), true);
        assert!(scan.discover_windows && scan.hid.pairs.is_empty());
        assert_eq!(scan.windows.len(), 1);
        assert!(scan.windows.contains_key("bt:first"));
        let simultaneous = m.follow_up_events(false, &[(1, 2)].into(), true);
        assert!(simultaneous.discover_windows);
        assert_eq!(simultaneous.hid.pairs, [(1, 2)].into());
        assert!(simultaneous.hid.untouched.contains("another"));
        let rows = scan.complete(vec![row("bt:first", None), row("bt:new", None)]);
        assert_eq!(rows.iter().filter(|d| d.replayed).count(), 3);
        m.accept(rows, 110);
        for key in ["receiver", "another", "hsc:external"] {
            assert!(
                m.devices
                    .iter()
                    .any(|d| d.key == key && d.live() && d.percent == 81)
            );
        }
        assert!(m.devices.iter().any(|d| d.key == "bt:new" && d.live()));
        assert!(!m.needs_confirmation(Feed::Standard));
    }

    #[test]
    fn a_single_radio_change_does_not_query_sibling_products() {
        let mut m = Monitor::default();
        for (id, key) in [((1, 2), "first"), ((3, 4), "second")] {
            m.devices.push(Device {
                usb_id: Some(id),
                key: key.into(),
                connected: true,
                percent: 80,
                ..Default::default()
            });
        }
        let retry = m.follow_up_links(false, &[(1, 2)].into());
        assert_eq!(retry.hid.pairs, [(1, 2)].into());
        assert!(retry.hid.untouched.contains("second"));
        assert!(!retry.hid.untouched.contains("first"));
        let discovery = m.follow_up_links(false, &[(5, 6)].into());
        assert_eq!(discovery.hid.pairs, [(5, 6)].into());
        assert_eq!(discovery.hid.untouched.len(), 2);
        let rows = discovery.complete(vec![Device {
            key: "new".into(),
            usb_id: Some((5, 6)),
            percent: 71,
            ..Default::default()
        }]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().filter(|d| d.replayed).count(), 2);
        assert!(rows.iter().any(|d| d.key == "new" && d.live()));
    }
    #[test]
    fn link_confirmation_is_per_device_and_does_not_confuse_input_with_recovery() {
        let mut m = Monitor::default();
        let now = 1_760_000_000;
        let active = |kind: &str| Device {
            kind: kind.into(),
            key: kind.into(),
            percent: 55,
            charging: true,
            ..Device::default()
        };
        let offline = |kind: &str| Device {
            connected: false,
            detail: "disconnected".into(),
            ..active(kind)
        };
        m.devices.push(offline("keyboard"));
        assert!(!m.needs_wake_scan());
        m.accept(
            vec![active("mouse"), active("keyboard"), active("headset")],
            now,
        );
        assert!(!m.needs_wake_scan());
        // A missing mouse, an explicit keyboard disconnect and an asleep headset.
        m.accept(
            vec![
                offline("keyboard"),
                Device {
                    asleep: true,
                    ..active("headset")
                },
            ],
            now + 60,
        );
        assert!(m.needs_confirmation(Feed::Standard) && m.needs_wake_scan());
        assert!(m.devices.iter().all(|d| d.connected
            && !d.asleep
            && !d.live()
            && !d.charging
            && d.detail.is_empty()
            && d.cached_at == Some(now)));
        // Only the explicit sleep report holds the headset in the tray.
        assert_eq!(m.minimum(), Some(55));
        assert_eq!(
            m.devices
                .iter()
                .filter(|d| d.holding())
                .map(|d| d.key.as_str())
                .collect::<Vec<_>>(),
            ["headset"]
        );
        m.receive(Feed::Custom, vec![], now + 61);
        m.accept(
            vec![offline("mouse"), offline("keyboard"), offline("headset")],
            now + 61,
        );
        assert!(m.devices.iter().all(|d| d.connected));
        m.accept(
            vec![offline("mouse"), active("keyboard"), active("headset")],
            now + 63,
        );
        assert!(!m.needs_confirmation(Feed::Standard));
        assert!(m.needs_wake_scan());
        let mouse = m.devices.iter().find(|d| d.key == "mouse").unwrap();
        assert!(!mouse.connected && !mouse.live());
        assert_eq!(mouse.cached_at, Some(now));
        assert_eq!(mouse.detail, "disconnected");
        // A later live collection supersedes an offline one in the same scan.
        m.accept(
            vec![
                offline("mouse"),
                active("mouse"),
                active("keyboard"),
                active("headset"),
            ],
            now + 64,
        );
        assert!(!m.needs_wake_scan());
        assert!(m.devices.iter().all(Device::live));
    }

    #[test]
    fn custom_cache_replays_neither_confirm_loss_nor_refresh_history() {
        let mut m = Monitor::default();
        let now = 1_760_000_000;
        let row = |connected, replayed| Device {
            key: "custom:test".into(),
            kind: "mouse".into(),
            percent: 46,
            connected,
            replayed,
            ..Device::default()
        };
        let poll = |m: &mut Monitor, d, delta| m.receive(Feed::Custom, vec![d], now + delta);
        poll(&mut m, row(true, false), 0);
        poll(&mut m, row(true, true), 70);
        poll(&mut m, row(false, false), 120);
        poll(&mut m, row(false, true), 190);
        assert!(m.needs_confirmation(Feed::Custom));
        assert!(!m.needs_wake_scan());
        assert_eq!(m.devices[0].cached_at, Some(now));
        assert_eq!(m.history.summary(&m.devices[0], now + 190, 1).count, 1);
        poll(&mut m, row(false, false), 240);
        assert!(!m.devices[0].connected);
        poll(&mut m, row(true, false), 300);
        poll(&mut m, row(false, false), 360);
        m.receive(Feed::Custom, vec![], now + 361);
        assert!(m.devices.is_empty() && !m.needs_confirmation(Feed::Custom));
    }

    #[test]
    fn custom_removal_expires_grace_but_replay_and_other_feeds_keep_their_own_age() {
        let mut m = Monitor::default();
        let row = |key: &str| Device {
            key: key.into(),
            percent: 64,
            grace_sec: 300,
            ..Default::default()
        };
        m.accept(vec![row("ordinary")], 100);
        m.receive(
            Feed::Custom,
            vec![row("custom:drop"), row("custom:stay")],
            100,
        );
        let mut stay = row("custom:stay");
        stay.replayed = true;
        m.receive(Feed::Custom, vec![stay], 101);
        assert_eq!(m.devices.len(), 2);
        assert!(!m.last.contains_key("custom:drop"));
        assert_eq!(m.last["custom:stay"].time, Some(100));
        assert_eq!(m.cache[Feed::Custom as usize].0.len(), 1);
        m.receive(Feed::Custom, vec![], 102);
        assert_eq!(m.devices.len(), 1);
        assert_eq!(m.devices[0].key, "ordinary");
        let mut readd = row("custom:drop");
        readd.percent = -1;
        m.receive(Feed::Custom, vec![readd], 103);
        assert_eq!(
            m.devices
                .iter()
                .find(|d| d.key == "custom:drop")
                .unwrap()
                .percent,
            -1
        );
        assert!(m.cache[Feed::Custom as usize].0.is_empty());
    }

    #[test]
    fn independent_feeds_keep_offline_rows_out_of_the_minimum() {
        let mut m = Monitor::default();
        let now = 1_760_000_000;
        let row = |k: &str, n| Device {
            key: k.to_owned(),
            percent: n,
            grace_sec: 10,
            ..Device::default()
        };
        let slow = vec![
            row("kbd", 4),
            Device {
                asleep: true,
                ..row("sleep", 1)
            },
            Device {
                connected: false,
                ..row("off", 0)
            },
        ];
        m.receive(Feed::Standard, slow, now);
        assert_eq!(m.minimum(), Some(4));
        m.receive(Feed::Scheduled, vec![row("lark:a2:a", 29)], now + 3);
        assert_eq!(m.minimum(), Some(4));
        m.receive(Feed::Standard, vec![], now + 7);
        assert_eq!(m.minimum(), Some(29));
        assert_eq!(m.devices[0].key, "lark:a2:a");
        m.receive(Feed::Standard, vec![], now + 12);
        assert!(!m.devices.iter().find(|d| d.key == "kbd").unwrap().connected);
        m.settings.edit("lark:a2:a").hidden = true;
        assert_eq!(m.minimum(), None);
        m.receive(Feed::Custom, vec![row("custom:z", 0)], now + 14);
        assert_eq!(m.minimum(), None);
        assert!(m.pending_gauge("custom:z"));
        m.receive(Feed::Custom, vec![row("custom:z", 0)], now + 15);
        assert_eq!(m.minimum(), Some(0));
    }

    #[test]
    fn stale_sleeping_part_cannot_lower_the_public_reading() {
        let mut m = Monitor::default();
        let d = Device {
            key: "custom:dual".into(),
            percent: 0,
            batteries: vec![
                crate::Component {
                    name: "sleep".into(),
                    percent: 0,
                    status: "sleeping".into(),
                    ..Default::default()
                },
                crate::Component {
                    name: "awake".into(),
                    percent: 83,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(m.receive(Feed::Custom, vec![d], 1_760_000_000).is_empty());
        assert_eq!(m.tray_reading().0, Some(83));
        let item = &m.status()["devices"][0];
        assert_eq!(item["low"], false);
        assert!(item["batteries"][0]["percent"].is_null());
        assert_eq!(item["batteries"][1]["percent"], 83);
    }

    #[test]
    fn level_validation_allows_only_descending_positive_integers_and_device_mute() {
        use serde_json::{from_value, json};
        let settings: Settings = from_value(json!({})).unwrap();
        assert!(settings.low_alerts);
        assert_eq!(settings.levels, [20, 10, 5]);
        for levels in [[100, 99, 98], [3, 2, 1], [88, 19, 1]] {
            assert!(from_value::<Settings>(json!({"levels": levels})).is_ok());
            assert!(from_value::<Preference>(json!({"levels": levels})).is_ok());
        }
        for levels in [
            json!([101, 20, 5]),
            json!([20, 20, 1]),
            json!([20, 10, 10]),
            json!([20, 10, 0]),
            json!([20, 1, 2]),
            json!([1, 2]),
            json!([20, 10, 1.5]),
        ] {
            assert!(from_value::<Settings>(json!({"levels": levels})).is_err());
            assert!(from_value::<Preference>(json!({"levels": levels})).is_err());
        }
        for levels in [json!(null), json!([0, 0, 0])] {
            assert!(from_value::<Settings>(json!({"levels": levels})).is_err());
            assert!(from_value::<Preference>(json!({"levels": levels})).is_ok());
        }
    }

    #[test]
    fn a_charging_minimum_does_not_silence_a_discharging_component() {
        let mut m = Monitor::default();
        let d = Device {
            key: "custom:abcd".into(),
            percent: 3,
            charging: true,
            batteries: vec![
                crate::Component {
                    name: "TX1".into(),
                    percent: 3,
                    charging: true,
                    ..Default::default()
                },
                crate::Component {
                    name: "TX2".into(),
                    percent: 5,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let now = 1_760_000_000;
        let notices = m.receive(Feed::Custom, vec![d.clone()], now);
        assert_eq!(notices.len(), 1);
        let (event, alert) = &notices[0];
        assert_eq!(*alert, Alert::Emergency);
        assert_eq!(event.key, d.key);
        assert_eq!(event.batteries[0].name, "TX2");
        assert_eq!(event.percent, 5);
        assert!(!event.charging);
        assert_eq!(m.tray_reading().0, Some(3));
        assert_eq!(m.status()["devices"][0]["low"], true);
        assert!(m.receive(Feed::Custom, vec![d.clone()], now + 3).is_empty());

        let mut muted = Monitor::default();
        muted.settings.edit(&d.key).levels = Some([0; 3]);
        assert!(muted.receive(Feed::Custom, vec![d.clone()], now).is_empty());
        assert_eq!(muted.tray_reading().0, Some(3));
        let mut hidden = Monitor::default();
        hidden.settings.edit(&d.key).hidden = true;
        assert!(hidden.receive(Feed::Custom, vec![d], now).is_empty());
        assert_eq!(hidden.minimum(), None);
    }

    #[test]
    fn tray_breaks_ties_by_urgency_and_keeps_muted_devices_visible() {
        let mut m = Monitor::default();
        let device = |key: &str, percent| Device {
            key: key.into(),
            percent,
            ..Default::default()
        };
        m.settings.edit("a").levels = Some([0; 3]);
        m.settings.edit("b").levels = Some([50, 40, 30]);
        m.settings.edit("hidden").hidden = true;
        let rows = vec![device("a", 15), device("b", 15), device("hidden", 1)];
        let events = m.accept(rows.clone(), 1_760_000_000);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0.key, "b");
        assert_eq!(events[0].1, Alert::Emergency);
        assert_eq!(m.tray_reading(), (Some(15), [50, 40, 30]));
        m.devices.reverse();
        assert_eq!(m.tray_reading(), (Some(15), [50, 40, 30]));
        assert!(m.accept(rows, 1_760_000_060).is_empty());
        m.settings.low_alerts = false;
        let next = vec![device("a", 13), device("b", 15), device("c", 19)];
        assert!(m.accept(next, 1_760_000_120).is_empty());
        assert_eq!(m.tray_reading(), (Some(13), DEFAULT_LEVELS));
    }

    #[test]
    fn named_custom_readings_do_not_leak_sorting_weights_or_fake_history() {
        for (level, weight, levels, severity) in [
            ("Normal", 50, [80, 70, 60], Severity::Normal),
            ("Low", 15, [7, 5, 2], Severity::Low),
        ] {
            let mut monitor = Monitor::default();
            monitor.settings.record = true;
            monitor.settings.levels = levels;
            let device = Device {
                key: "custom:state".into(),
                percent: weight,
                level: level.into(),
                batteries: vec![crate::Component {
                    name: "Speaker".into(),
                    percent: weight,
                    level: level.into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let now = 1_760_000_000;
            let alerts = monitor.receive(Feed::Custom, vec![device.clone()], now);
            assert_eq!(alerts.is_empty(), severity == Severity::Normal);
            assert_eq!(monitor.tray_meter(), (Some(weight), severity));
            let current = &monitor.status()["devices"][0];
            assert_eq!(current["levelText"], level);
            assert_eq!(current["low"], severity != Severity::Normal);
            assert!(current["percent"].is_null());
            assert!(current["batteries"][0]["percent"].is_null());
            assert!(monitor.history.summary(&device, now, 7).points.is_empty());
        }
    }

    #[test]
    fn local_activity_never_wakes_a_hidden_or_unrelated_device() {
        let mut m = Monitor::default();
        for (index, key) in ["a", "b", "h"].into_iter().enumerate() {
            m.devices.push(Device {
                key: key.into(),
                kind: "mouse".into(),
                connected: false,
                usb_id: Some((17, index as u16)),
                ..Default::default()
            });
            m.observed_inputs.insert(key.to_owned());
        }
        m.settings.edit("h").hidden = true;
        m.link_retries.insert("a".into());
        assert_eq!(m.inventory_rechecks(), HashSet::from(["a".to_owned()]));
        let focused = m.follow_up(false);
        assert_eq!(focused.hid.pairs.into_iter().collect::<Vec<_>>(), [(17, 0)]);
        let resumed = m.follow_up(true);
        assert_eq!(
            resumed.hid.pairs.into_iter().collect::<Vec<_>>(),
            [(17, 0), (17, 1)]
        );
        assert!(resumed.windows.is_empty());
    }

    #[test]
    fn partial_inventory_preserves_other_samples_and_missing_report_has_one_deadline() {
        let start = 1_760_000_000;
        let mut m = Monitor::default();
        let a = Device {
            key: "flow:a".into(),
            name: "A".into(),
            percent: 81,
            grace_sec: 1800,
            millivolts: 4000,
            usb_id: Some((11, 21)),
            ..Default::default()
        };
        let b = Device {
            key: "flow:b".into(),
            name: "B".into(),
            percent: 48,
            usb_id: Some((11, 22)),
            ..Default::default()
        };
        m.accept(vec![a.clone(), b.clone()], start);
        m.accept(vec![a.clone(), disconnect(b.clone())], start + 60);
        assert_eq!(m.inventory_rechecks(), HashSet::from([b.key.clone()]));
        let focus = m.follow_up(false);
        assert!(focus.hid.pairs.contains(&(11, 22)));
        assert!(!focus.hid.pairs.contains(&(11, 21)));
        assert!(m.accept(focus.complete(vec![b]), start + 63).is_empty());
        assert!(m.inventory_rechecks().is_empty());
        let current = m.devices.iter().find(|d| d.key == a.key).unwrap();
        assert!(current.live() && current.millivolts == 4000);
        assert_eq!(m.last[&a.key].time, Some(start + 60));
        let missing = Device {
            percent: -1,
            millivolts: 0,
            ..a.clone()
        };
        let row = |m: &Monitor| m.devices.iter().find(|d| d.key == a.key).unwrap().clone();
        assert!(m.accept(vec![missing.clone()], start + 120).is_empty());
        let cached = row(&m);
        assert_eq!(cached.cached_at, Some(start + 60));
        assert_eq!(cached.pending_until, Some(start + 180));
        assert!(!cached.live() && !cached.holding() && !cached.charging);
        assert_eq!(cached.millivolts, 0);
        assert!(m.expire_sleep_holds(start + 180));
        m.accept(vec![missing], start + 181);
        assert_eq!(row(&m).pending_until, None);
        assert_eq!(row(&m).cached_at, Some(start + 60));
        m.accept(
            vec![Device {
                percent: 72,
                ..a.clone()
            }],
            start + 185,
        );
        assert_eq!(row(&m).percent, 72);
        assert!(row(&m).live());
    }

    #[test]
    fn active_link_without_battery_preserves_last_sample_but_never_renews_it() {
        let now = 1_760_000_000;
        let mut m = Monitor::default();
        let row = |percent| Device {
            key: "keychron-kb:08A0".into(),
            kind: "keyboard".into(),
            name: "Keychron Q10 Max".into(),
            grace_sec: 1800,
            percent,
            ..Default::default()
        };
        m.accept(vec![row(-1)], now - 60);
        assert!(!m.devices[0].asleep && !m.devices[0].live());
        assert_eq!(m.devices[0].cached_at, None);
        m.accept(
            vec![Device {
                charging: true,
                ..row(4)
            }],
            now,
        );
        for delta in [60, 120, 1800] {
            assert!(m.accept(vec![row(-1)], now + delta).is_empty());
            let kb = &m.devices[0];
            assert!(kb.connected && !kb.asleep && !kb.live() && !kb.charging);
            assert_eq!(kb.percent, 4);
            assert_eq!(kb.cached_at, Some(now));
            assert_eq!(m.tray_reading().0, None);
            assert_eq!(m.history.summary(kb, now + delta, 1).count, 1);
            let view = &m.status()["devices"][0];
            assert_eq!(view["cachedAt"], now);
            assert_eq!(view["low"], false);
            assert_eq!(view["live"], false);
        }
        m.accept(vec![row(-1)], now + 1801);
        assert_eq!(m.devices[0].percent, -1);
        assert_eq!(m.devices[0].cached_at, None);
        assert!(m.devices[0].connected && !m.devices[0].asleep);
        let alerts = m.accept(vec![row(4)], now + 1860);
        assert_eq!(alerts[0].1, Alert::Emergency);
        assert_eq!(m.tray_reading().0, Some(4));
        assert!(m.devices[0].live());
        assert_eq!(m.devices[0].cached_at, None);
        m.accept(
            vec![Device {
                asleep: true,
                ..row(-1)
            }],
            now + 1920,
        );
        assert!(m.needs_confirmation(Feed::Standard));
        assert!(!m.devices[0].asleep && !m.devices[0].live());
        m.accept(vec![], now + 1980);
        assert!(m.devices[0].asleep && !m.needs_confirmation(Feed::Standard));
        m.accept(vec![row(-1)], now + 2040);
        assert!(!m.devices[0].asleep && !m.devices[0].live());
        assert_eq!(m.devices[0].cached_at, Some(now + 1860));
    }

    #[test]
    fn missed_poll_never_renews_grace() {
        let mut c = Cache::default();
        let d = Device {
            key: "a".into(),
            percent: 4,
            grace_sec: 15,
            ..Default::default()
        };
        c.update(vec![d.clone()], 100);
        assert!(c.update(vec![], 109)[0].asleep);
        let stale = c.update(
            vec![Device {
                percent: -1,
                ..d.clone()
            }],
            110,
        );
        assert_eq!(stale[0].percent, 4);
        assert!(!stale[0].live());
        assert!(c.update(vec![], 116).is_empty());
        c.update(vec![d.clone()], 120);
        c.update(
            vec![Device {
                connected: false,
                ..d
            }],
            121,
        );
        assert!(c.update(vec![], 122).is_empty());
    }
    #[test]
    fn receiver_offline_reports_keep_only_the_last_real_reading() {
        for (feed, key, level) in [
            (Feed::Scheduled, "lark:a2:rx", ""),
            (Feed::Standard, "mouse", ""),
            (Feed::Custom, "custom:case", "Low"),
        ] {
            let mut m = Monitor::default();
            m.settings.record = false;
            let row = |connected, percent| Device {
                key: key.into(),
                connected,
                percent,
                charging: connected,
                level: if connected && percent > 0 {
                    level.into()
                } else {
                    String::new()
                },
                ..Default::default()
            };
            let now = 1_760_000_000;
            m.receive(feed, vec![row(false, -1)], now);
            assert_eq!(m.devices[0].percent, -1);
            m.receive(feed, vec![row(true, 94)], now + 1);
            for delta in [4, 7, 600] {
                assert!(
                    m.receive(feed, vec![row(false, -1)], now + delta)
                        .is_empty()
                );
                let off = &m.devices[0];
                assert_eq!(off.percent, 94);
                assert_eq!(off.level, level);
                assert_eq!(off.cached_at, Some(now + 1));
                assert!(!off.live() && !off.charging);
                assert_eq!(off.connected, delta == 4);
                assert_eq!(m.needs_confirmation(feed), delta == 4);
                assert_eq!(m.minimum(), None);
                assert_eq!(m.status()["devices"][0]["low"], false);
            }
            m.receive(feed, vec![row(true, 0)], now + 650);
            // A link returning with a bare zero does not replace the last
            // reading until another fresh report agrees, even while charging.
            assert_eq!(m.minimum(), None);
            assert_eq!(m.devices[0].percent, 94);
            assert_eq!(m.devices[0].cached_at, Some(now + 1));
            m.receive(feed, vec![row(true, 0)], now + 653);
            assert_eq!(m.minimum(), Some(0));
            m.receive(feed, vec![row(false, -1)], now + 660);
            assert_eq!(m.devices[0].percent, 0);
            m.receive(feed, vec![row(false, -1)], now + 663);
            assert!(m.forget(key));
            m.receive(feed, vec![row(false, -1)], now + 670);
            assert_eq!(m.devices[0].percent, -1);
        }
    }

    #[test]
    fn forgetting_a_device_preserves_independent_game_filters() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-forget-game-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        for key in ["sim:hud", "sim:edge", "sim:tray"] {
            m.devices.push(Device {
                key: key.into(),
                connected: false,
                ..Default::default()
            });
        }
        m.settings.game_overlay.devices = Some(vec!["sim:hud".into(), "sim:keep".into()]);
        m.settings.game_overlay.edge_devices = Some(vec!["sim:edge".into()]);
        m.settings.tray_focus = Some("sim:tray".into());
        m.persist(true);
        // Each selection must be independently durable even when the user
        // exits immediately after forgetting the device, with no other edits.
        for key in ["sim:edge", "sim:hud", "sim:tray"] {
            assert!(m.forget(key));
            let saved = Monitor::from_dir(dir.clone()).unwrap().settings;
            assert_eq!(saved.game_overlay, m.settings.game_overlay);
            assert_eq!(saved.tray_focus, m.settings.tray_focus);
        }
        let hud = &m.settings.game_overlay;
        assert_eq!(hud.devices.as_deref().unwrap(), ["sim:keep"]);
        assert_eq!(hud.edge_devices.as_deref(), Some(&[][..]));
        assert!(!hud.edge_includes("sim:edge") && !hud.edge_includes("sim:new"));
        assert!(hud.valid());
        assert!(m.settings.tray_focus.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_offline_row_recovers_from_matching_history_and_survives_restart() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-offline-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let now = Utc::now().timestamp();
        let row = Device {
            key: "lark:a2:one".into(),
            percent: 94,
            ..Device::default()
        };
        let offline = Device {
            connected: false,
            percent: -1,
            ..row.clone()
        };
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        m.settings.record = true;
        m.receive(Feed::Scheduled, vec![row.clone()], now);
        save(&dir.join("known.json"), &vec![offline.clone()]).unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.devices[0].percent, 94);
        let other = Device {
            key: "lark:a2:two".into(),
            ..offline.clone()
        };
        m.receive(Feed::Scheduled, vec![offline, other], now + 3);
        assert_eq!(m.history.summary(&row, now + 3, 1).count, 1);
        m.clear(None);
        let m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.devices[0].percent, 94);
        assert_eq!(m.devices[0].cached_at, Some(now));
        assert_eq!(m.devices[1].percent, -1);
        assert_eq!(m.minimum(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn setup_language_survives_first_launch_and_updates_only_one_field() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-language-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let path = dir.join("settings.json");
        Settings::save_language(&dir, None).unwrap();
        assert!(!path.exists());
        Settings::save_language(&dir, Some("ja")).unwrap();
        let app = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(app.settings.language.as_deref(), Some("ja"));
        assert_eq!(app.settings.interval, Settings::default().interval);
        let mut expected = serde_json::json!({"language":"ja","interval":42,"devices":{"x":{"alias":"手柄"}},"futureFlag":true});
        save(&path, &expected).unwrap();
        for language in [Some("zh-TW"), None] {
            Settings::save_language(&dir, language).unwrap();
            expected["language"] = serde_json::json!(language);
            assert_eq!(load::<serde_json::Value>(&path).unwrap(), expected);
            let app = Monitor::from_dir(dir.clone()).unwrap();
            assert_eq!(app.settings.language.as_deref(), language);
            assert_eq!(app.settings.devices["x"].alias, "手柄");
        }
        for damaged in ["{", "[]", "null"] {
            fs::write(&path, damaged).unwrap();
            assert!(Settings::save_language(&dir, Some("en")).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_personal_or_all_learning_drops_only_inferred_signals() {
        let mut m = Monitor::default();
        let d = |name: &str| Device {
            key: name.into(),
            percent: 99,
            full_signal: true,
            inferred_full: true,
            batteries: vec![crate::Component {
                name: "cell".into(),
                percent: 99,
                inferred_full: true,
                full_signal: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        m.devices = vec![d("a"), d("b")];
        m.warned.insert("a".into(), 123);
        m.warned.insert("b".into(), 123);
        m.clear(Some("a"));
        assert_eq!(m.warned.len(), 1);
        assert!(!m.devices[0].inferred_full && !m.devices[0].batteries[0].inferred_full);
        assert!(m.devices[1].inferred_full);
        m.clear(None);
        assert!(m.warned.is_empty());
        assert!(m.devices.iter().all(|d| !d.inferred_full
            && d.full_signal
            && !d.batteries[0].inferred_full
            && d.batteries[0].full_signal
            && d.percent == 99));
    }

    #[test]
    fn study_is_local_recoverable_and_removed_with_history() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-study-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let now = Utc::now().timestamp();
        for i in 0..10 {
            m.accept(
                vec![Device {
                    key: "fixture".into(),
                    percent: 90 - i,
                    ..Default::default()
                }],
                now - 100 + i64::from(i) * 10,
            );
        }
        m.close();
        let m = Monitor::from_dir(dir.clone()).unwrap();
        let model = dir.join("runtime-learning.json");
        assert!(model.is_file());
        assert!(m.history.last_sample("fixture").is_some());
        fs::write(&model, b"truncated").unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        assert!(m.history.last_sample("fixture").is_some());
        let stats = &m.charge.study.report()["batteries"][0];
        assert_eq!(stats["samples"], 10);
        assert_eq!(stats["medianSampleSec"], 10);
        m.clear(Some("fixture"));
        assert_eq!(
            read_study(&dir).report()["batteries"],
            serde_json::json!([])
        );
        fs::write(dir.join(STUDY), b"cut off").unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.charge.study.report()["batteries"], serde_json::json!([]));
        m.settings.record = false;
        m.persist(true);
        m.close();
        assert!(!dir.join(STUDY).exists());
        assert!(!model.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Polls attached devices against a read-only copy of local history"]
    fn attached_runtime_forecast() {
        let mut m = Monitor::from_dir(data_dir()).unwrap();
        m.dir = None;
        assert!(m.settings.record);
        let mut checked = 0;
        for i in 0..4 {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_secs(4));
            }
            let rows = crate::scan_slow();
            let now = Utc::now().timestamp();
            m.accept(rows, now);
            for d in &m.devices {
                let f = m.forecast(d, now);
                let history = m.history.summary(d, now, 1);
                assert_eq!(history.remaining_hours, f.hours);
                assert_eq!(history.minutes_to_full, f.to_full);
                if !d.live() || d.replayed {
                    assert!(f.hours.is_none() && f.to_full.is_none());
                    continue;
                }
                let report = m.analysis(&d.key);
                assert_eq!(report["forecast"], serde_json::json!(history.forecast));
                println!(
                    "{} {}% learning={:?} cycles={}, full_hours={:?}, current_hours={:?}",
                    d.name, d.percent, f.learning, f.cycles, history.full_hours, f.hours
                );
                if let Some(row) = report["batteries"]
                    .as_array()
                    .and_then(|a| a.iter().find(|b| b["part"] == f.part))
                {
                    println!(
                        "assessment {} {} checks={}",
                        d.name, row["curveAssessment"], report["forecast"]["runtimeChecks"]
                    );
                    if let Some(s) = row["recent"].as_array().and_then(|a| a.last()) {
                        println!(
                            "reading {} raw={} mv={} candidate={} display={} rejected={} reason={} gauge={} calibration={} voltage={}",
                            d.name,
                            s["raw"],
                            s["mv"],
                            s["candidate"],
                            s["display"],
                            s["rejectedCurve"],
                            s["reason"],
                            row["gauge"],
                            row["calibration"],
                            row["voltage"]
                        );
                        if d.batteries.is_empty() {
                            assert_eq!(s["display"], d.percent);
                        }
                    }
                    let expected = m.history.part_forecast(d, &f.part, now);
                    assert_eq!(row["forecast"], serde_json::json!(expected));
                }
                checked += 1;
                println!(
                    "round={} {} {}% charging={} reason={} hours={:?} range={:?} to_full={:?} runs={} data_hours={:.1}",
                    i + 1,
                    d.name,
                    d.percent,
                    d.charging,
                    f.reason,
                    f.hours,
                    (f.low_hours, f.high_hours),
                    f.to_full,
                    f.runs,
                    f.observed_hours
                );
            }
        }
        assert!(checked > 0);
    }

    #[test]
    #[ignore = "Polls connected devices, isolated history and learning profile"]
    fn attached_battery_study() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-bench-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        for i in 0..10 {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_secs(4));
            }
            let rows = crate::scan_slow();
            let inputs = rows
                .iter()
                .filter(|d| d.live() && !d.replayed)
                .cloned()
                .collect::<Vec<_>>();
            m.accept(rows, Utc::now().timestamp());
            for raw in inputs {
                let d = m.devices.iter().find(|d| d.key == raw.key).unwrap();
                println!(
                    "round={} {} input={} mV={} charging={} display={} full={} likely={} eta={:?}",
                    i + 1,
                    d.name,
                    raw.percent,
                    raw.millivolts,
                    d.charging,
                    d.percent,
                    crate::alerts::fully_charged(d),
                    d.inferred_full,
                    m.history
                        .summary(d, Utc::now().timestamp(), 1)
                        .minutes_to_full
                );
            }
        }
        m.close();
        let reopened = Monitor::from_dir(dir.clone()).unwrap();
        let data = reopened.charge.study.report();
        if std::env::var_os("BH_PRINT_TEST_SAMPLES").is_some() {
            println!("study={data}");
        }
        let rows = data["batteries"].as_array().unwrap();
        for s in rows {
            println!(
                "reloaded samples={} medianSeconds={} voltageChange={} nonCharging={}",
                s["samples"], s["medianSampleSec"], s["medianVoltageChangeMv"], s["nonCharging"]
            );
        }
        assert!(
            rows.iter()
                .any(|s| s["samples"].as_u64().unwrap() >= 6 && s["medianSampleSec"].is_number())
        );
        assert_eq!(m.charge.study.report(), data);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runtime_controls_default_on_and_follow_history() {
        let old: Settings = serde_json::from_str(r#"{"record":true}"#).unwrap();
        assert!(old.card_runtime && old.hover_runtime);
        let mut m = Monitor::default();
        let mut d = Device {
            key: "generic".into(),
            ..Default::default()
        };
        for i in 0..=4 {
            d.percent = 80 - i * 5;
            m.updated = 1_800_000_000 + i64::from(i) * 3600;
            m.history.record(&d, m.updated);
        }
        m.devices.push(d.clone());
        m.settings.card_runtime = false;
        let saved: Settings = serde_json::from_value(serde_json::json!(m.settings)).unwrap();
        assert!(!saved.card_runtime && saved.hover_runtime);
        assert!(m.status()["devices"][0]["remainingHours"].is_null());
        let report = m.analysis(&d.key);
        assert_eq!(report["batteries"], serde_json::json!([]));
        assert!(report["forecast"]["hours"].is_null());
        // A new session cannot turn a partial discharge into a full cycle.
        m.updated += 86400;
        m.history.record(&d, m.updated);
        let stats = m.history.summary(&d, m.updated, 1);
        assert!(stats.full_hours.is_none());
        assert!(stats.remaining_hours.is_none());
        assert_eq!(
            m.analysis(&d.key)["forecast"],
            serde_json::json!(stats.forecast)
        );
        m.settings.record = false;
        assert!(m.analysis(&d.key)["forecast"].is_null());
        assert!(m.status()["devices"][0]["remainingHours"].is_null());
        assert!(m.forecast(&d, m.updated).hours.is_none());
    }

    #[test]
    fn settings_and_history_survive_restart() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-test-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let devices = crate::demo();
        let key = &devices[0].key;
        m.settings.edit(key).alias = "蓝牙鼠标".into();
        m.settings.edit(&devices[1].key).hidden = true;
        let now = Utc::now().timestamp();
        m.accept(devices.clone(), now);
        m.persist(true);
        assert!(m.error.is_none(), "{:?}", m.error);
        assert_eq!(m.status()["devices"].as_array().unwrap().len(), 3);
        m.close();
        assert!(!dir.join("status.json").exists());
        let m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.settings.name(&devices[0]), "蓝牙鼠标");
        assert_eq!(m.history.summary(&devices[0], now, 1).count, 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn live_and_saved_connection_labels_match_without_renaming_products() {
        for (raw, label) in [
            ("2.4 GHz receiver", "2.4 GHz"),
            ("2.4 GHz 接收器", "2.4 GHz"),
            ("2.4 GHz", "2.4 GHz"),
            ("Logitech receiver", "2.4 GHz"),
            ("2.4 GHz receiver / USB", "2.4 GHz / USB"),
            ("NearLink receiver", "NearLink"),
            ("Bluetooth LE", "Bluetooth LE"),
            ("USB HID", "USB HID"),
        ] {
            for connected in [false, true] {
                let row = Device {
                    key: "device".into(),
                    via: raw.into(),
                    name: "USB Receiver".into(),
                    connected,
                    ..Device::default()
                };
                let devices = normalize(vec![row]);
                assert_eq!(devices[0].via, label);
                assert_eq!(devices[0].name, "USB Receiver");
            }
        }
    }

    #[test]
    fn duplicate_reports_prefer_provably_newer_levels_and_status_in_both_orders() {
        let row = |at: i64, status: i64, source: &str, raw: i32| {
            Device {
            key:"bt:duplicate".into(), percent:raw,
            reception:Some(serde_json::from_value(serde_json::json!({
                "state":"received","samples":[{"name":"","source":source,"at":at,"statusAt":status,"raw":raw}]
            })).unwrap()), ..Default::default()
        }
        };
        let prev = row(100, 100, "BLE", 5);
        let next = row(101, 101, "BLE", 60);
        for mut batch in [
            vec![prev.clone(), next.clone()],
            vec![next.clone(), prev.clone()],
        ] {
            let mut m = Monitor::default();
            m.accept(batch.clone(), 110);
            assert_eq!(m.devices.len(), 1);
            assert_eq!(m.devices[0].percent, 60);
            for d in &mut batch {
                d.cached_at = Some(d.reception.take().unwrap().samples[0].at);
            }
            assert_eq!(normalize(batch)[0].percent, 60);
        }
        let crossed = row(101, 99, "BLE", 60);
        for batch in [
            vec![prev.clone(), crossed.clone()],
            vec![crossed, prev.clone()],
        ] {
            let joined = normalize(batch).remove(0);
            let sample = &joined.reception.as_ref().unwrap().samples[0];
            assert_eq!(
                (joined.percent, sample.at, sample.status_at),
                (60, 101, Some(100))
            );
        }
        for other in [
            row(100, 99, "BLE", 60),
            row(101, 101, "HID", 60),
            Device {
                library_id: Some("other".into()),
                ..next.clone()
            },
            Device {
                cached_at: Some(101),
                ..next.clone()
            },
        ] {
            assert_eq!(normalize(vec![prev.clone(), other])[0].percent, 5);
        }
    }

    #[test]
    fn preserves_zero_and_deduplicates() {
        let d = Device {
            key: "a".into(),
            percent: 0,
            ..Default::default()
        };
        let out = normalize(vec![d.clone(), d, Device::default()]);
        assert_eq!(out.len(), 1);
        assert!(out[0].live());
        assert_eq!(out[0].display_level(), "0%");
    }
    #[test]
    fn demo_never_persists() {
        let mut m = Monitor::open(true);
        assert!(m.dir.is_none());
        assert!(m.accept(Vec::new(), 5).is_empty());
        assert_eq!(m.devices.len(), 6);
        let lark = m.devices.iter().find(|d| d.key == "lark:a2:demo").unwrap();
        assert_eq!(lark.via, "2.4 GHz");
        assert_eq!(m.devices.iter().filter(|d| d.kind == "keyboard").count(), 2);
    }
}
