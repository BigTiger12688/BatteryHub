//! Keep the permanent notification icon and reconcile additional device
//! icons by identity, never by battery level, connection state or list order.
use super::icons::{Face, NATIVE_SIDE, symbol};
use super::{
    AppHandle, ID, Manager, Meter, RefCell, Severity, TrayIconBuilder, TrayItems, on_tray, wide,
};
use batteryhub::{
    Device, DeviceIcon,
    monitor::{Monitor, Settings, hardware_warning},
};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::{collections::BTreeMap, sync::Mutex};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

// Explorer uses the system palette even when Windows apps have a different
// theme. A failed read should not flip icons that were already installed.
fn taskbar_light() -> Option<bool> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?
        .get_value::<u32, _>("SystemUsesLightTheme")
        .ok()
        .map(|value| value != 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    key: Option<String>,
    artwork: Option<(std::sync::Arc<str>, Meter)>,
    tooltip: String,
    face: Face,
    light: bool,
    // Logical height of the first page with this device moved to the top.
    hover_height: i32,
}

pub(crate) struct TrayState {
    list_height: i32,
    pub(super) pin_preference: bool,
    slots: Vec<Slot>,
}

thread_local! {
    static ICONS: RefCell<BTreeMap<String, Slot>> = const { RefCell::new(BTreeMap::new()) };
}

// The snapshot command can run on a different thread from the icon event.
// Do not hold this lock across a Wry call or while taking the monitor lock.
static HOVER_KEY: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn device_key(id: &str) -> Option<String> {
    ICONS.with_borrow(|icons| icons.get(id).and_then(|s| s.key.clone()))
}

pub(super) fn focus(id: &str) -> Option<i32> {
    ICONS.with_borrow(|icons| {
        let slot = icons.get(id)?;
        let mut active = HOVER_KEY.lock().unwrap_or_else(|e| e.into_inner());
        if *active == slot.key {
            return None;
        }
        active.clone_from(&slot.key);
        Some(slot.hover_height)
    })
}

pub(crate) fn prioritize_hover(devices: &mut [Value]) {
    let key = HOVER_KEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(key) = key
        && let Some(pos) = devices.iter().position(|d| d["key"].as_str() == Some(&key))
    {
        devices[..=pos].rotate_right(1);
    }
}

pub(super) const DEFAULT_ROW: i32 = 62;
const PAGE_ROWS: usize = 7;

// Match resolveDesign(..., "tray", key). Borrow the device entries so a bad
// override cannot invalidate another device, and skip the layer arrays.
#[derive(Default, Deserialize)]
struct Layouts<'a> {
    version: u8,
    #[serde(borrow)]
    tray: Option<&'a RawValue>,
    #[serde(default, rename = "byDevice", borrow)]
    by_device: BTreeMap<String, &'a RawValue>,
}

#[derive(Deserialize)]
struct Card {
    height: f64,
}

impl Card {
    fn row_height(&self) -> i32 {
        // The custom tile wrapper adds 4 logical pixels above and below.
        (self.height.round() as i32).clamp(48, 220) + 8
    }
}

impl<'a> Layouts<'a> {
    fn read(layouts: &'a str) -> Self {
        if !layouts.is_empty()
            && layouts.len() <= 2 * 1024 * 1024
            && let Ok(parsed) = serde_json::from_str::<Self>(layouts)
            && parsed.version == 1
        {
            return parsed;
        }
        Self::default()
    }

    fn global_height(&self) -> i32 {
        self.tray
            .and_then(|raw| serde_json::from_str::<Card>(raw.get()).ok())
            .map_or(DEFAULT_ROW, |card| card.row_height())
    }

    fn row_height(&self, key: &str, global: i32) -> i32 {
        #[derive(Deserialize)]
        struct Pair {
            tray: Card,
        }
        self.by_device
            .get(key)
            .and_then(|raw| serde_json::from_str::<Pair>(raw.get()).ok())
            .map_or(global, |pair| pair.tray.row_height())
    }
}

impl Slot {
    fn symbol(d: &Device, s: &Settings) -> DeviceIcon {
        s.devices
            .get(&d.key)
            .and_then(|p| p.tray_icon.or(p.display_icon))
            .or(d.icon)
            .unwrap_or_else(|| symbol(&d.kind))
    }

    fn meter(d: &Device, s: &Settings) -> Meter {
        if d.live() || d.holding() {
            Meter {
                pct: Some(d.percent as u8),
                severity: Severity::measured(
                    &d.level,
                    d.percent,
                    s.display_levels(&d.key),
                    hardware_warning(d),
                ),
            }
        } else {
            Meter {
                pct: None,
                severity: Severity::Normal,
            }
        }
    }

    fn device(d: &Device, s: &Settings) -> Self {
        let meter = Self::meter(d, s);
        let pref = s.devices.get(&d.key);
        let style = pref
            .and_then(|p| p.tray_style.as_deref())
            .unwrap_or(&s.tray_style);
        let color = pref
            .and_then(|p| p.tray_color.as_deref())
            .unwrap_or(&s.tray_color);
        // Do not let an Explorer tooltip obscure the WebView preview.
        let tooltip = if s.hover && !s.pinned {
            String::new()
        } else {
            let text = format!("{} · {}", s.name(d), d.display_level());
            let tip = wide::<128>(&text);
            String::from_utf16_lossy(&tip[..tip.iter().position(|&ch| ch == 0).unwrap_or(127)])
        };
        Self {
            key: Some(d.key.clone()),
            artwork: pref
                .and_then(|p| p.tray_image.clone())
                .map(|image| (image, meter)),
            tooltip,
            light: false,
            hover_height: DEFAULT_ROW,
            face: Face::new(
                meter,
                style,
                color,
                !d.level.is_empty(),
                Some(Self::symbol(d, s)),
            ),
        }
    }

    fn aggregate(m: &Monitor, list_height: i32) -> Self {
        let s = &m.settings;
        let source = m.tray_source();
        let selected = source.map(|(d, _)| d);
        let meter = Meter {
            pct: selected.map(|d| d.percent as u8),
            severity: source.map_or(Severity::Normal, |(_, severity)| severity),
        };
        Self {
            // A click on the group opens the overview, even if a single
            // device remains. Only a dedicated slot opens a device's page.
            key: None,
            artwork: None,
            tooltip: String::new(),
            light: false,
            hover_height: list_height,
            face: Face::new(
                meter,
                &s.tray_style,
                &s.tray_color,
                selected.is_some_and(|d| !d.level.is_empty()),
                selected.map(|d| Self::symbol(d, s)),
            ),
        }
    }

    fn needs_icon(&self, old: Option<&Self>) -> bool {
        old.is_none_or(|s| {
            s.face != self.face || s.light != self.light || s.artwork != self.artwork
        })
    }

    fn install(&self, app: &AppHandle, id: &str, old: Option<&Self>) -> tauri::Result<()> {
        let image = || {
            self.artwork
                .as_ref()
                .and_then(|(source, meter)| {
                    super::artwork::image(source, NATIVE_SIDE, *meter, self.light)
                })
                .unwrap_or_else(|| self.face.on_light(self.light).image(NATIVE_SIDE))
        };
        if let Some(tray) = app.tray_by_id(id) {
            if self.needs_icon(old) {
                tray.set_icon(Some(image()))?;
            }
            if old.map_or("", |s| &s.tooltip) != self.tooltip {
                tray.set_tooltip((!self.tooltip.is_empty()).then_some(&self.tooltip))?;
            }
        } else {
            // Only setup() registers the global on_menu_event callback.
            let menu = app.state::<TrayItems>();
            let mut builder = TrayIconBuilder::with_id(id)
                .icon(image())
                .menu(&menu.menu)
                .show_menu_on_left_click(false)
                .show_menu_on_right_click(false)
                .on_tray_icon_event(on_tray);
            if !self.tooltip.is_empty() {
                builder = builder.tooltip(&self.tooltip);
            }
            builder.build(app)?;
        }
        Ok(())
    }
}

impl TrayState {
    pub(crate) fn from_monitor(m: &Monitor) -> Self {
        let s = &m.settings;
        let layouts = Layouts::read(&s.card_layouts);
        let global = layouts.global_height();
        let mut slots = Vec::new();
        let mut shared = false;
        let mut first_page_icons = 0;
        let mut list_height = 0;
        let mut last_row = 0;
        // Use the monitor's visible order before the primary icon is assigned.
        // Moving an off-page device to the front displaces only the last row.
        for (index, d) in m.visible().filter(|d| s.in_tray(d)).enumerate() {
            let grouped = s.shares_tray_icon(d);
            shared |= grouped;
            if grouped && index >= PAGE_ROWS {
                continue;
            }
            let row = layouts.row_height(&d.key, global);
            if index < PAGE_ROWS {
                list_height += row;
                last_row = row;
            }
            if !grouped {
                let mut slot = Slot::device(d, s);
                if index >= PAGE_ROWS {
                    slot.hover_height = list_height - last_row + row;
                } else {
                    first_page_icons += 1;
                }
                slots.push(slot);
            }
        }
        // The first seven rows can include shared devices, so the number of
        // dedicated icons for those rows may be smaller than PAGE_ROWS.
        for slot in slots.iter_mut().take(first_page_icons) {
            slot.hover_height = list_height;
        }
        if shared {
            slots.insert(0, Slot::aggregate(m, list_height));
        } else if slots.is_empty() {
            // Keep the shell menu reachable even if every device lives on
            // the taskbar. The empty-state message never uses a custom tile.
            list_height = DEFAULT_ROW;
            slots.push(Slot {
                key: None,
                artwork: None,
                tooltip: String::new(),
                light: false,
                hover_height: DEFAULT_ROW,
                face: Face::Classic(Meter {
                    pct: None,
                    severity: Severity::Normal,
                }),
            });
        }
        Self {
            slots,
            list_height,
            pin_preference: s.pinned,
        }
    }

    // Match the snapshot's ordering. A pinned list always shows the regular
    // first page, even if the last hovered device is still connected.
    fn height_for(&self, focused: Option<&str>) -> i32 {
        if !self.pin_preference
            && let Some(key) = focused
            && let Some(slot) = self.slots.iter().find(|s| s.key.as_deref() == Some(key))
        {
            return slot.hover_height;
        }
        self.list_height
    }

    pub(super) fn list_height(&self) -> i32 {
        let mut focused = HOVER_KEY.lock().unwrap_or_else(|e| e.into_inner());
        // A previously dedicated device can rejoin the group while its
        // preview is open. Do not keep moving it to the front of snapshots.
        if focused.is_some() && !self.slots.iter().any(|s| s.key == *focused) {
            *focused = None;
        }
        self.height_for(focused.as_deref())
    }

    fn assign(mut self, previous: Option<&str>) -> impl Iterator<Item = (String, Slot)> + use<> {
        // The group always owns ID when present. Otherwise preserve the
        // primary device across reconnects and monitor sorting changes.
        if self.slots.first().is_some_and(|s| s.key.is_some())
            && let Some(key) = previous
            && let Some(pos) = self
                .slots
                .iter()
                .position(|s| s.key.as_deref() == Some(key))
        {
            self.slots.swap(0, pos);
        }
        self.slots.into_iter().enumerate().map(|(index, slot)| {
            let id = match (index, &slot.key) {
                (0, _) | (_, None) => ID.to_owned(),
                (_, Some(key)) => format!("{ID}:{key}"),
            };
            (id, slot)
        })
    }

    pub(super) fn sync(self, app: &AppHandle) {
        // Avoid holding any RefCell borrow while interacting with Explorer.
        let mut previous = ICONS.take();
        let light = taskbar_light().unwrap_or_else(|| previous.get(ID).is_some_and(|s| s.light));
        let primary = previous.get(ID).and_then(|s| s.key.as_deref());
        let mut current = BTreeMap::new();
        for (id, mut slot) in self.assign(primary) {
            slot.light = light;
            let old = previous.remove(&id);
            if old.as_ref() != Some(&slot)
                && let Err(error) = slot.install(app, &id, old.as_ref())
            {
                batteryhub::trace(&format!("tray update failed: {error}"));
                // Do not cache a failed shell update. Retry at the next read.
                if let Some(old) = old {
                    current.insert(id, old);
                }
                continue;
            }
            current.insert(id, slot);
        }
        for id in previous.keys().filter(|id| id.as_str() != ID) {
            app.remove_tray_by_id(id.as_str());
        }
        ICONS.set(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use batteryhub::monitor::DisplayLocation;
    use serde_json::json;

    fn slots(m: &Monitor, primary: Option<&str>) -> BTreeMap<String, Slot> {
        TrayState::from_monitor(m).assign(primary).collect()
    }

    #[test]
    fn taskbar_theme_changes_invalidate_the_icon_even_with_an_unchanged_reading() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.tray_style = "device".into();
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            for dark in slots(&m, None).into_values() {
                let mut light = dark.clone();
                light.light = true;
                assert_ne!(light, dark);
                assert!(light.needs_icon(Some(&dark)));
                assert!(dark.needs_icon(Some(&light)));
                assert!(dark.needs_icon(None));
                let mut renamed = light.clone();
                renamed.tooltip = "Updated name".into();
                assert!(!renamed.needs_icon(Some(&light)));
            }
        }
    }

    #[test]
    fn device_style_uses_preferences_then_reported_icon_then_device_kind() {
        let mut m = Monitor::default();
        m.settings.tray_style = "device".into();
        m.settings.tray_mode = "device".into();
        m.devices = batteryhub::demo();
        let face = |m: &Monitor| slots(m, None)[ID].face;
        assert!(matches!(face(&m), Face::Device(_, _, DeviceIcon::Mouse)));
        m.devices[0].icon = Some(DeviceIcon::Keyboard);
        assert!(matches!(face(&m), Face::Device(_, _, DeviceIcon::Keyboard)));
        m.settings.edit(&m.devices[0].key).display_icon = Some(DeviceIcon::Microphone);
        m.devices[0].connected = false;
        assert!(matches!(
            face(&m),
            Face::Device(Meter { pct: None, .. }, _, DeviceIcon::Microphone)
        ));
        m.settings.edit(&m.devices[0].key).tray_icon = Some(DeviceIcon::Speaker);
        assert!(matches!(
            face(&m),
            Face::Device(Meter { pct: None, .. }, _, DeviceIcon::Speaker)
        ));
    }

    #[test]
    fn user_image_uses_only_its_device_and_selected_channel() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let key = m.devices[0].key.clone();
        let image: std::sync::Arc<str> = "20abcdef".repeat(4096).into();
        let before = super::super::dock::Badge::new(&m.devices[0], &m.settings);
        m.settings.edit(&key).tray_image = Some(image.clone());
        assert_eq!(
            super::super::dock::Badge::new(&m.devices[0], &m.settings),
            before
        );
        let tray = slots(&m, None);
        assert_eq!(tray.len(), 2);
        let separate = &tray[&format!("{ID}:{key}")];
        assert!(tray[ID].artwork.is_none());
        assert_eq!(separate.artwork.as_ref().unwrap().0, image);
        m.settings.edit(&key).dock_image = Some("880000ff".repeat(4096).into());
        assert_eq!(slots(&m, None), tray);
        assert_ne!(
            super::super::dock::Badge::new(&m.devices[0], &m.settings),
            before
        );
        m.settings.edit(&key).tray_image = None;
        assert_eq!(slots(&m, None).len(), 1);
    }

    #[test]
    fn each_tray_override_splits_one_device_and_other_preferences_still_inherit() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.devices[2].percent = 87;
        m.settings.tray_style = "device".into();
        m.settings.tray_color = "#112233".into();
        m.settings.edit("demo:mouse").tray_style = Some("ring".into());
        m.settings.edit("demo:headset").tray_color = Some("#Fa608C".into());
        m.settings.edit("demo:keyboard").tray_icon = Some(DeviceIcon::Microphone);
        let pad = m.settings.edit("demo:gamepad");
        pad.display_icon = Some(DeviceIcon::Phone);
        pad.dock_style = Some("number".into());
        pad.dock_icon = Some(DeviceIcon::Laptop);
        pad.dock_color = Some("#775533".into());
        let split = slots(&m, Some("demo:mouse"));
        assert_eq!(split.len(), 4);
        assert_eq!(split[ID].key, None);
        assert!(matches!(
            split[ID].face,
            Face::Device(Meter { pct: Some(100), .. }, _, DeviceIcon::Phone)
        ));
        for (i, style, color, icon) in [
            (0, "ring", "#112233", DeviceIcon::Mouse),
            (1, "device", "#Fa608C", DeviceIcon::Headset),
            (2, "device", "#112233", DeviceIcon::Microphone),
        ] {
            let d = &m.devices[i];
            let slot = &split[&format!("{ID}:{}", d.key)];
            assert_eq!(slot.key.as_ref(), Some(&d.key));
            assert_eq!(
                slot.face,
                Face::new(Slot::meter(d, &m.settings), style, color, false, Some(icon))
            );
        }
        m.settings.edit("demo:keyboard").tray_icon = None;
        m.settings.edit("demo:headset").tray_color = None;
        m.settings.edit("demo:mouse").tray_style = None;
        let combined = slots(&m, Some("demo:mouse"));
        assert_eq!(combined.len(), 1);
        assert!(matches!(
            combined[ID].face,
            Face::Device(_, _, DeviceIcon::Headset)
        ));
    }

    #[test]
    fn aggregate_device_style_follows_the_lowest_visible_reading_and_per_device_severity() {
        let mut m = Monitor::default();
        m.settings.tray_style = "device".into();
        m.devices = batteryhub::demo();
        let face = |m: &Monitor| slots(m, None)[ID].face;
        assert!(matches!(face(&m), Face::Device(_, _, DeviceIcon::Keyboard)));
        m.devices[0].percent = 18;
        m.settings.edit(&m.devices[2].key).levels = Some([40, 25, 12]);
        assert!(matches!(
            face(&m),
            Face::Device(
                Meter {
                    severity: Severity::Critical,
                    ..
                },
                _,
                DeviceIcon::Keyboard
            )
        ));
        m.settings.edit(&m.devices[2].key).hidden = true;
        assert!(matches!(face(&m), Face::Device(_, _, DeviceIcon::Mouse)));
        for d in &mut m.devices {
            d.connected = false;
        }
        assert!(matches!(face(&m), Face::Classic(Meter { pct: None, .. })));
    }

    #[test]
    fn one_per_visible_device_keeps_identity_and_falls_back_to_one_icon() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.tray_mode = "device".into();
        let before = slots(&m, None);
        assert_eq!(before.len(), m.devices.len());
        let primary = before[ID].key.as_deref().unwrap();
        m.devices.reverse();
        assert_eq!(slots(&m, Some(primary)), before);
        m.settings.edit(primary).hidden = true;
        let hidden = slots(&m, Some(primary));
        assert_eq!(hidden.len(), before.len() - 1);
        assert!(!hidden.values().any(|s| s.key.as_deref() == Some(primary)));
        assert!(hidden[ID].key.is_some());
        m.settings.tray_mode = "single".into();
        let single = slots(&m, Some(primary));
        assert_eq!(single.len(), 1);
        assert_eq!(single[ID].key, None);
        let (pct, severity) = m.tray_meter();
        assert_eq!(
            single[ID].face,
            Face::Classic(Meter {
                pct: pct.map(|n| n as u8),
                severity
            })
        );
        m.devices.clear();
        m.settings.tray_mode = "device".into();
        let empty = slots(&m, Some(primary));
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[ID].key, None);
        assert!(matches!(
            empty[ID].face,
            Face::Classic(Meter { pct: None, .. })
        ));
    }

    #[test]
    fn tray_routes_filter_the_winning_symbol_and_rows_before_assigning_icons() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        // Give the first (taskbar-only) device the same reading as the
        // winning tray device. The aggregate symbol must still be a keyboard.
        m.devices[0].percent = m.devices[2].percent;
        m.settings.edit("demo:mouse").display_location = DisplayLocation::Taskbar;
        m.settings.edit("demo:headset").display_location = DisplayLocation::Both;
        m.settings.edit("demo:gamepad").hidden = true;
        m.settings.card_layouts = json!({
            "version": 1, "byDevice": {
                "demo:mouse": {"tray": {"height": 220, "items": []}},
                "demo:keyboard": {"tray": {"height": 87, "items": []}}
            }
        })
        .to_string();
        m.settings.tray_style = "device".into();
        let single = TrayState::from_monitor(&m);
        assert_eq!(single.list_height, 62 + 95);
        assert_eq!(single.slots.len(), 2);
        assert_eq!(single.slots[0].key, None);
        assert_eq!(single.slots[1].key.as_deref(), Some("demo:headset"));
        assert!(matches!(
            single.slots[0].face,
            Face::Device(_, _, DeviceIcon::Keyboard)
        ));
        m.settings.tray_style = "glyph".into();
        assert!(matches!(
            slots(&m, None)[ID].face,
            Face::Glyph(_, DeviceIcon::Keyboard)
        ));
        m.settings.edit("demo:keyboard").display_location = DisplayLocation::Tray;
        let split = slots(&m, Some("demo:mouse"));
        assert_eq!(split.len(), 2);
        assert_eq!(split[ID].key.as_deref(), Some("demo:headset"));
        assert!(split.contains_key(&format!("{ID}:demo:keyboard")));
        assert!(split.values().all(|s| s.hover_height == 62 + 95));
        m.settings.tray_mode = "device".into();
        assert_eq!(slots(&m, Some("demo:mouse")), split);
    }

    #[test]
    fn routing_all_devices_to_the_taskbar_preserves_only_a_neutral_app_entry() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        for d in &m.devices {
            m.settings.edit(&d.key).display_location = DisplayLocation::Taskbar;
        }
        m.settings.tray_style = "number".into();
        m.settings.card_layouts = r#"{"version":1,"tray":{"height":220,"items":[]}}"#.into();
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            let remaining = slots(&m, Some("demo:keyboard"));
            assert_eq!(remaining.len(), 1);
            let entry = &remaining[ID];
            assert_eq!(entry.key, None);
            assert_eq!(entry.hover_height, DEFAULT_ROW);
            assert_eq!(
                entry.face,
                Face::Classic(Meter {
                    pct: None,
                    severity: Severity::Normal
                })
            );
        }
        m.settings.edit("demo:keyboard").display_location = DisplayLocation::Default;
        assert_eq!(slots(&m, None)[ID].key.as_deref(), Some("demo:keyboard"));
    }

    #[test]
    fn per_device_rules_aliases_and_stale_or_named_readings() {
        let mut m = Monitor::default();
        let mut d = Device {
            key: "mouse".into(),
            percent: 43,
            ..Device::default()
        };
        m.settings.hover = false;
        m.settings.tray_style = "number".into();
        m.settings.edit(&d.key).alias = "Desk mouse".into();
        m.settings.edit(&d.key).levels = Some([50, 44, 10]);
        let live = Slot::device(&d, &m.settings);
        assert_eq!(live.tooltip, "Desk mouse · 43%");
        assert!(matches!(
            live.face,
            Face::Number(
                Meter {
                    pct: Some(43),
                    severity: Severity::Critical
                },
                _
            )
        ));
        d.connected = false;
        let offline = Slot::device(&d, &m.settings);
        assert!(!offline.tooltip.contains("43"));
        assert!(matches!(
            offline.face,
            Face::Number(
                Meter {
                    pct: None,
                    severity: Severity::Normal
                },
                _
            )
        ));
        d.connected = true;
        d.level = "Normal".into();
        let named = Slot::device(&d, &m.settings);
        assert!(!named.tooltip.contains("43"));
        assert!(matches!(
            named.face,
            Face::Battery(
                Meter {
                    severity: Severity::Normal,
                    ..
                },
                _
            )
        ));
        m.devices.push(d);
        assert_eq!(slots(&m, None)[ID].face, named.face);
    }

    #[test]
    fn focus_moves_only_the_selected_row_and_leaves_relative_order_intact() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.tray_mode = "device".into();
        let mut list: Vec<_> = m.devices.iter().map(|d| json!({"key": d.key})).collect();
        let original = list.clone();
        ICONS.set(slots(&m, None));
        let key = &m.devices[2].key;
        let id = format!("{ID}:{key}");
        assert_eq!(
            focus(&id),
            Some(list.len().min(PAGE_ROWS) as i32 * DEFAULT_ROW)
        );
        assert_eq!(focus(&id), None);
        assert_eq!(device_key(&id).as_ref(), Some(key));
        prioritize_hover(&mut list);
        assert_eq!(list[0], original[2]);
        assert_eq!(list[1..3], original[0..2]);
        assert_eq!(list[3..], original[3..]);
        m.settings.tray_mode = "single".into();
        m.settings.edit(key).display_location = DisplayLocation::Tray;
        ICONS.set(slots(&m, None));
        assert_eq!(device_key(ID), None);
        assert_eq!(device_key(&id).as_ref(), Some(key));
        assert!(focus(ID).is_some());
        list = original.clone();
        prioritize_hover(&mut list);
        assert_eq!(list, original);
        assert!(focus(&id).is_some());
        prioritize_hover(&mut list);
        assert_eq!(list[0], original[2]);
        m.settings.edit(key).display_location = DisplayLocation::Default;
        let grouped = TrayState::from_monitor(&m);
        assert_eq!(grouped.list_height(), grouped.list_height);
        list = original.clone();
        prioritize_hover(&mut list);
        assert_eq!(list, original);
        ICONS.take();
    }

    #[test]
    fn custom_tray_layout_is_bounded_and_independent_of_overview() {
        let row_height = |raw: &str| Layouts::read(raw).global_height();
        assert_eq!(row_height(""), 62);
        assert_eq!(row_height("broken"), 62);
        assert_eq!(row_height(r#"{"version":1,"overview":{"height":204}}"#), 62);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":96.5}}"#), 105);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":10000}}"#), 228);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":-50}}"#), 56);
        assert_eq!(row_height(r#"{"version":2,"tray":{"height":96}}"#), 62);
    }

    #[test]
    fn mixed_rows_use_their_own_tray_design_then_global_then_builtin() {
        let mut m = Monitor::default();
        m.devices = ["mouse", "keyboard", "mic", "hidden", "tablet"]
            .map(|key| Device {
                key: key.into(),
                ..Device::default()
            })
            .into();
        m.settings.edit("hidden").hidden = true;
        let mut raw = json!({
            "version": 1, "overview": {"height": 200, "items": []},
            "byDevice": {
                "mouse": {"tray": {"height": 101, "items": []}},
                "keyboard": {"overview": {"height": 178, "items": []}},
                "hidden": {"tray": {"height": 220, "items": []}},
                "tablet": {"tray": null}
            }
        });
        m.settings.card_layouts = raw.to_string();
        assert_eq!(TrayState::from_monitor(&m).list_height, 109 + 3 * 62);
        raw["tray"] = json!({"height": 70, "items": []});
        m.settings.card_layouts = raw.to_string();
        assert_eq!(TrayState::from_monitor(&m).list_height, 109 + 3 * 78);
        m.settings.tray_mode = "device".into();
        let state = TrayState::from_monitor(&m);
        assert_eq!(state.slots.len(), 4);
        assert!(state.slots.iter().all(|s| s.hover_height == 109 + 3 * 78));
        m.devices.clear();
        assert_eq!(TrayState::from_monitor(&m).list_height, DEFAULT_ROW);
    }

    #[test]
    fn hovering_an_off_page_device_displaces_only_the_seventh_visible_row() {
        let mut m = Monitor::default();
        m.devices = (0..=9)
            .map(|i| Device {
                key: format!("row{i}"),
                ..Device::default()
            })
            .collect();
        m.settings.edit("row0").hidden = true;
        m.settings.tray_mode = "device".into();
        m.settings.card_layouts = json!({
            "version": 1,
            "byDevice": {
                "row2": {"tray": {"height": 48, "items": []}},
                "row7": {"tray": {"height": 100, "items": []}},
                "row8": {"tray": {"height": 220, "items": []}}
            }
        })
        .to_string();
        let head = 5 * DEFAULT_ROW + 56;
        let state = TrayState::from_monitor(&m);
        for key in [None, Some("row0"), Some("row7"), Some("removed")] {
            assert_eq!(state.height_for(key), head + 108);
        }
        assert_eq!(state.height_for(Some("row8")), head + 228);
        assert_eq!(state.height_for(Some("row9")), head + 62);
        // Rebinding the primary icon must not change the snapshot order.
        let assigned: BTreeMap<_, _> = state.assign(Some("row8")).collect();
        assert_eq!(assigned[ID].hover_height, head + 228);
        assert_eq!(assigned[&format!("{ID}:row1")].hover_height, head + 108);
        m.settings.pinned = true;
        assert_eq!(
            TrayState::from_monitor(&m).height_for(Some("row8")),
            head + 108
        );
        m.settings.pinned = false;
        m.settings.edit("row7").display_location = DisplayLocation::Taskbar;
        let filtered = TrayState::from_monitor(&m);
        assert_eq!(filtered.list_height, head + 228);
        assert_eq!(filtered.height_for(Some("row7")), head + 228);
        assert_eq!(filtered.height_for(Some("row9")), head + 62);
        m.settings.edit("row7").display_location = DisplayLocation::Both;
        m.settings.tray_mode = "single".into();
        assert_eq!(
            TrayState::from_monitor(&m).height_for(Some("row8")),
            head + 108
        );
        m.settings.edit("row8").tray_style = Some("glyph".into());
        let mixed = slots(&m, Some("row8"));
        assert_eq!(mixed.len(), 3);
        assert_eq!(mixed[ID].key, None);
        assert_eq!(mixed[ID].hover_height, head + 108);
        assert_eq!(mixed[&format!("{ID}:row7")].hover_height, head + 108);
        assert_eq!(mixed[&format!("{ID}:row8")].hover_height, head + 228);
    }
}
