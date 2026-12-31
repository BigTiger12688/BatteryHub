//! Keep the permanent notification icon and reconcile additional device
//! icons by identity, never by battery level, connection state or list order.
use super::icons::{Face, Signal, symbol};
use super::{
    AppHandle, ID, Image, Manager, Meter, PopupSize, PopupSize::Framed, RefCell, Severity,
    TrayIconBuilder, TrayItems, canvas::Composition, on_tray, wide,
};
use batteryhub::{
    Device, DeviceIcon,
    monitor::{Monitor, Settings, battery_rules, hardware_warning},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, sync::Mutex};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

// Explorer uses the system palette even when Windows apps have a different
// theme. A failed read should not flip icons that were already installed.
pub(crate) fn tray_light() -> Option<bool> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?
        .get_value::<u32, _>("SystemUsesLightTheme")
        .ok()
        .map(|value| value != 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    ring: super::canvas::RingMetrics,
    key: Option<String>,
    composition: Option<Composition>,
    artwork: Option<(std::sync::Arc<str>, Meter)>,
    tooltip: String,
    face: Face,
    signal: Signal,
    side: usize,
    light: bool,
    hover_size: PopupSize,
}

pub(crate) struct TrayState {
    list_height: i32,
    auto_show: bool,
    badges: BTreeMap<String, PopupSize>,
    pub(super) pin_preference: bool,
    pub(super) shortcuts_enabled: bool,
    slots: Vec<Slot>,
}

thread_local! {
    static ICONS: RefCell<BTreeMap<String, Slot>> = const { RefCell::new(BTreeMap::new()) };
    static BADGES: RefCell<BTreeMap<String, PopupSize>> = const { RefCell::new(BTreeMap::new()) };
}

// The snapshot command can run on a different thread from the icon event.
// Do not hold this lock across a Wry call or while taking the monitor lock.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Group,
    Tray(String),
    Taskbar(String),
}

static TARGET: Mutex<Option<Target>> = Mutex::new(None);
// The test harness runs independent UI threads in parallel but they still
// share the process-wide snapshot target.
#[cfg(test)]
pub(super) static TARGET_TEST: Mutex<()> = Mutex::new(());

pub(crate) fn hover_target() -> Option<String> {
    match TARGET.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(Target::Tray(key) | Target::Taskbar(key)) => Some(key.clone()),
        Some(Target::Group) | None => None,
    }
}

pub(super) fn clear_focus() {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(super) fn over_badge(key: Option<&str>) -> bool {
    matches!(TARGET.lock().unwrap_or_else(|e| e.into_inner()).as_ref(),
        Some(Target::Taskbar(active)) if key.is_none_or(|k| k == active))
}

pub(super) fn device_key(id: &str) -> Option<String> {
    ICONS.with_borrow(|icons| icons.get(id).and_then(|s| s.key.clone()))
}

pub(super) fn icon_ids() -> Vec<String> {
    ICONS.with_borrow(|icons| icons.keys().cloned().collect())
}

pub(super) enum Source<'a> {
    Tray(&'a str),
    Taskbar(&'a str),
}

pub(super) fn focus(source: Source<'_>) -> Option<(PopupSize, bool)> {
    let (target, size) = match source {
        Source::Tray(id) => ICONS.with_borrow(|icons| {
            let slot = icons.get(id)?;
            Some((
                slot.key.clone().map_or(Target::Group, Target::Tray),
                slot.hover_size,
            ))
        })?,
        Source::Taskbar(key) => {
            let size = BADGES.with_borrow(|badges| badges.get(key).copied())?;
            (Target::Taskbar(key.into()), size)
        }
    };
    let mut active = TARGET.lock().unwrap_or_else(|e| e.into_inner());
    let changed = active.as_ref() != Some(&target);
    if changed {
        *active = Some(target);
    }
    Some((size, changed))
}

pub(super) const DEFAULT_ROW: i32 = 62;
const WRAPPER_PADDING: i32 = 8;
// Keep the built-in hover canvas in sync with CardStudioLayout.hoverTemplate.
const DETAIL_HEIGHT: i32 = 168;
const DEFAULT_HOVER: PopupSize = hover_canvas(68 + DETAIL_HEIGHT + WRAPPER_PADDING);
// The default and inherited hover designs are complete editor canvases.
// Fit them proportionally on small displays, just like saved popup designs.
const fn hover_canvas(content: i32) -> PopupSize {
    PopupSize::Canvas {
        width: 344,
        height: content + 104,
    }
}
const PAGE_ROWS: usize = 7;

// The root and each device share the same tray and hover design fields.
// Borrow raw entries so one malformed design cannot discard its siblings
// and shell refreshes need not allocate or walk individual layer objects.
#[derive(Default, Deserialize)]
struct Layouts<'a> {
    #[serde(default)]
    version: u8,
    #[serde(borrow)]
    tray: Option<&'a RawValue>,
    #[serde(borrow)]
    hover: Option<&'a RawValue>,
    #[serde(default, rename = "byDevice", borrow)]
    by_device: BTreeMap<String, &'a RawValue>,
}

#[derive(Clone, Copy)]
struct LayoutSizes {
    tray: Option<i32>,
    hover: Option<PopupSize>,
}

// Parse shared dimensions once per refresh, even when many devices inherit
// the same set of artwork. The WebView matches the exact same condition.
struct ConditionalSizes {
    base: LayoutSizes,
    tray: Vec<(battery_rules::Condition, LayoutSizes)>,
    hover: Vec<(battery_rules::Condition, LayoutSizes)>,
}

impl ConditionalSizes {
    fn read(pair: &Layouts<'_>) -> Self {
        #[derive(Deserialize)]
        struct Rules<'a> {
            #[serde(borrow)]
            rules: Vec<&'a RawValue>,
        }
        #[derive(Deserialize)]
        struct Rule<'a> {
            condition: battery_rules::Condition,
            #[serde(borrow)]
            design: &'a RawValue,
        }
        let parse = |card: Option<&RawValue>, hover: bool| {
            let Some(rules) = card
                .filter(|raw| raw.get().contains("\"rules\""))
                .and_then(|raw| serde_json::from_str::<Rules>(raw.get()).ok())
            else {
                return Vec::new();
            };
            let mut parsed = Vec::new();
            for raw in rules.rules.into_iter().take(109) {
                let Ok(rule) = serde_json::from_str::<Rule>(raw.get()) else {
                    continue;
                };
                let sizes = Layouts {
                    tray: (!hover).then_some(rule.design),
                    hover: hover.then_some(rule.design),
                    ..Default::default()
                }
                .sizes();
                if (sizes.tray.is_some() || sizes.hover.is_some())
                    && battery_rules::valid(
                        parsed
                            .iter()
                            .map(|&(condition, _)| condition)
                            .chain([rule.condition]),
                    )
                {
                    parsed.push((rule.condition, sizes));
                }
            }
            parsed
        };
        Self {
            base: pair.sizes(),
            tray: parse(pair.tray, false),
            hover: parse(pair.hover, true),
        }
    }

    fn select(&self, d: &Device) -> LayoutSizes {
        LayoutSizes {
            tray: battery_rules::select(d, &self.tray, |r| r.0)
                .and_then(|r| r.1.tray)
                .or(self.base.tray),
            hover: battery_rules::select(d, &self.hover, |r| r.0)
                .and_then(|r| r.1.hover)
                .or(self.base.hover),
        }
    }
}

impl LayoutSizes {
    fn row(self) -> i32 {
        self.tray.unwrap_or(DEFAULT_ROW)
    }

    fn detail(self, record: bool) -> PopupSize {
        // Resolve hover overrides before adapting a legacy tray card. The
        // built-in list row is shorter than the default single-device canvas.
        self.hover.unwrap_or_else(|| {
            let row = self.tray.unwrap_or(68 + WRAPPER_PADDING);
            hover_canvas(row + if record { DETAIL_HEIGHT } else { 36 })
        })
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

    fn sizes(&self) -> LayoutSizes {
        #[derive(Deserialize)]
        struct Tray {
            height: f64,
        }
        #[derive(Deserialize)]
        struct Hover<'raw> {
            #[serde(borrow)]
            width: Option<&'raw RawValue>,
            #[serde(borrow)]
            height: Option<&'raw RawValue>,
            #[serde(borrow)]
            items: &'raw RawValue,
        }
        let tray = self
            .tray
            .and_then(|raw| serde_json::from_str::<Tray>(raw.get()).ok())
            .map(|card| (card.height.round() as i32).clamp(48, 220) + WRAPPER_PADDING);
        let hover = self
            .hover
            .and_then(|raw| serde_json::from_str::<Hover>(raw.get()).ok())
            // An empty array is an intentional blank canvas.
            .filter(|card| card.items.get().starts_with('['))
            .map(|card| {
                let number = |value: Option<&RawValue>| {
                    value
                        .and_then(|n| serde_json::from_str::<f64>(n.get()).ok())
                        .filter(|n| n.is_finite())
                        .map(|n| n.round() as i32)
                };
                let height = number(card.height);
                // Only an explicit numeric width opts into the full canvas.
                // Old designs continue to reserve the list frame and padding.
                match number(card.width) {
                    Some(width) => PopupSize::Canvas {
                        width: width.clamp(64, 1280),
                        height: height.unwrap_or(32).clamp(32, 960),
                    },
                    None => Framed(height.unwrap_or(48).clamp(48, 420) + WRAPPER_PADDING),
                }
            });
        LayoutSizes { tray, hover }
    }

    fn for_device(&self, device: &Device, global: &ConditionalSizes) -> LayoutSizes {
        let global = global.select(device);
        let Some(local) = self
            .by_device
            .get(&device.key)
            .and_then(|raw| serde_json::from_str::<Layouts>(raw.get()).ok())
            .map(|pair| ConditionalSizes::read(&pair).select(device))
        else {
            return global;
        };
        LayoutSizes {
            tray: local.tray.or(global.tray),
            hover: local.hover.or(global.hover),
        }
    }
}

// Do not send every user's dashboard and artwork to the small preview
// WebView. Keep both the shared and local fallbacks: the frontend resolves
// invalid layers, legacy tray cards and intentionally empty canvases.
pub(crate) fn popup_layouts<'k>(
    text: &str,
    focused: bool,
    keys: impl Iterator<Item = &'k str>,
) -> String {
    #[derive(Serialize)]
    struct Pair<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        tray: Option<&'a RawValue>,
        #[serde(skip_serializing_if = "Option::is_none")]
        hover: Option<&'a RawValue>,
    }
    #[derive(Serialize)]
    struct View<'a> {
        version: u8,
        #[serde(flatten)]
        shared: Pair<'a>,
        #[serde(rename = "byDevice", skip_serializing_if = "BTreeMap::is_empty")]
        local: BTreeMap<&'a str, Pair<'a>>,
    }
    let root = Layouts::read(text);
    if root.version != 1 {
        return String::new();
    }
    let shared = Pair {
        tray: root.tray,
        hover: root.hover.filter(|_| focused),
    };
    let local = keys
        .filter_map(|key| {
            let raw = root.by_device.get(key)?;
            let pair = serde_json::from_str::<Layouts>(raw.get()).ok()?;
            let tray = pair.tray;
            let hover = pair.hover.filter(|_| focused);
            (tray.is_some() || hover.is_some()).then_some((key, Pair { tray, hover }))
        })
        .collect::<BTreeMap<_, _>>();
    if shared.tray.is_none() && shared.hover.is_none() && local.is_empty() {
        return String::new();
    }
    serde_json::to_string(&View {
        version: 1,
        shared,
        local,
    })
    .unwrap_or_default()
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

    fn device(d: &Device, s: &Settings, side: usize) -> Self {
        let d = d.presentation();
        let meter = Self::meter(d, s);
        let pref = s.devices.get(&d.key);
        let style = pref
            .and_then(|p| p.tray_style.as_deref())
            .unwrap_or(&s.device_tray_style);
        let color = pref
            .and_then(|p| p.tray_color.as_deref())
            .unwrap_or(&s.device_tray_color);
        // Do not let an Explorer tooltip obscure the WebView preview.
        let tooltip = if s.hover && !s.pinned {
            String::new()
        } else {
            let text = format!(
                "{} · {}",
                s.name(d),
                super::composition::labeled_level(d, s)
            );
            let tip = wide::<128>(&text);
            String::from_utf16_lossy(&tip[..tip.iter().position(|&ch| ch == 0).unwrap_or(127)])
        };
        Self {
            ring: super::canvas::RingMetrics::from_settings(s, false).with_colors(
                pref.and_then(|p| p.tray_symbol_color.as_deref())
                    .or(s.device_tray_symbol_color.as_deref()),
                pref.and_then(|p| p.tray_digit_color.as_deref())
                    .or(s.device_tray_digit_color.as_deref()),
            ),
            key: Some(d.key.clone()),
            signal: Signal::of(d),
            composition: Composition::from_device(d, s, false),
            artwork: pref
                .and_then(|p| p.tray_image.clone())
                .map(|image| (image, meter)),
            tooltip,
            side,
            light: false,
            hover_size: DEFAULT_HOVER,
            face: Face::new(
                meter,
                style,
                color,
                !d.level.is_empty(),
                Some(Self::symbol(d, s)),
            ),
        }
    }

    fn aggregate(m: &Monitor, list_height: i32, side: usize) -> Self {
        let s = &m.settings;
        let source = m.tray_source();
        // A fresh charge-only report has no percentage to sort by. Keep
        // the normal selection whenever a real reading exists.
        let selected = source.map(|(d, _)| d).or_else(|| {
            if !matches!(s.tray_style.as_str(), "device" | "halo") && s.single_tray_layout.is_none()
            {
                return None;
            }
            m.visible()
                .filter(|d| s.in_tray(d) && d.fresh_charge_only())
                .min_by_key(|d| s.tray_focus.as_deref() != Some(d.key.as_str()))
        });
        let composition = s.single_tray_layout.as_ref().and_then(|_| {
            selected
                .or_else(|| m.visible().find(|d| s.in_tray(d)))
                .and_then(|d| {
                    let mut composition = Composition::from_group(d, s)?;
                    if selected.is_some() {
                        composition.load_charts(m, &d.key);
                    }
                    Some(composition)
                })
        });
        let meter = Meter {
            pct: source.map(|(d, _)| d.percent as u8),
            severity: source.map_or(Severity::Normal, |(_, severity)| severity),
        };
        Self::group(s, selected, composition, meter, list_height, side)
    }

    fn group(
        s: &Settings,
        selected: Option<&Device>,
        composition: Option<Composition>,
        meter: Meter,
        list_height: i32,
        side: usize,
    ) -> Self {
        Self {
            // A click on the group opens the overview, even if a single
            // device remains. Only a dedicated slot opens a device's page.
            key: None,
            ring: super::canvas::RingMetrics::from_settings(s, false).with_colors(
                s.tray_symbol_color.as_deref(),
                s.tray_digit_color.as_deref(),
            ),
            signal: selected.map(Signal::of).unwrap_or_default(),
            composition,
            artwork: None,
            tooltip: String::new(),
            side,
            light: false,
            hover_size: Framed(list_height),
            face: Face::new(
                meter,
                &s.tray_style,
                &s.tray_color,
                selected.is_some_and(|d| !d.level.is_empty()),
                selected.map(|d| {
                    s.devices
                        .get(&d.key)
                        .and_then(|p| p.display_icon)
                        .or(d.icon)
                        .unwrap_or_else(|| symbol(&d.kind))
                }),
            ),
        }
    }

    fn needs_icon(&self, old: Option<&Self>) -> bool {
        old.is_none_or(|s| {
            s.side != self.side
                || s.ring != self.ring
                || s.face != self.face
                || s.signal != self.signal
                || s.light != self.light
                || s.artwork != self.artwork
                || s.composition != self.composition
        })
    }

    fn image(&self) -> Image<'static> {
        self.raster(self.side)
    }

    fn raster(&self, side: usize) -> Image<'static> {
        if let Some(composition) = &self.composition {
            let pixels = composition.render_on(side as u32, side as u32, self.light);
            if pixels.len() == side * side * 4 {
                return Image::new_owned(pixels, side as u32, side as u32);
            }
        }
        self.artwork
            .as_ref()
            .and_then(|(source, meter)| super::artwork::image(source, side, *meter, self.light))
            .unwrap_or_else(|| {
                self.face
                    .on_light(self.light)
                    .with_metrics(side, self.signal, self.ring)
            })
    }

    fn install(&self, app: &AppHandle, id: &str, old: Option<&Self>) -> tauri::Result<()> {
        if let Some(tray) = app.tray_by_id(id) {
            if self.needs_icon(old) {
                tray.set_icon(Some(self.image()))?;
            }
            if old.map_or("", |s| &s.tooltip) != self.tooltip {
                tray.set_tooltip((!self.tooltip.is_empty()).then_some(&self.tooltip))?;
            }
        } else {
            // Only setup() registers the global on_menu_event callback.
            let menu = app.state::<TrayItems>();
            let mut builder = TrayIconBuilder::with_id(id)
                .icon(self.image())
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

// Repaint the existing notification icons in place. A scale change can
// happen between two readings, including while devices are asleep.
fn refresh_rasters(
    icons: &mut BTreeMap<String, Slot>,
    side: usize,
    light: Option<bool>,
    mut submit: impl FnMut(&str, &Slot) -> bool,
) {
    for (id, slot) in icons {
        let palette = light.unwrap_or(slot.light);
        if (slot.side, slot.light) == (side, palette) {
            continue;
        }
        let old = (slot.side, slot.light);
        (slot.side, slot.light) = (side, palette);
        if !submit(id, slot) {
            (slot.side, slot.light) = old;
        }
    }
}

// Explorer may change scale while the editor stays on another monitor.
// Notify previews on the actual raster transition, including a late
// transition detected by a settle timer or a queued device frame.
fn notify_surface(
    app: &AppHandle,
    previous: &BTreeMap<String, Slot>,
    side: usize,
    light: Option<bool>,
) {
    use tauri::Emitter;
    if previous
        .values()
        .any(|slot| slot.side != side || light.is_some_and(|l| l != slot.light))
        && let Some(main) = app.get_webview_window("main")
    {
        let _ = main.emit("tray-raster", ());
    }
}

pub(crate) fn refresh_icons(app: &AppHandle) {
    let mut icons = ICONS.take();
    let side = super::tray_side();
    let light = tray_light();
    notify_surface(app, &icons, side, light);
    refresh_rasters(&mut icons, side, light, |id, slot| {
        app.tray_by_id(id)
            .is_some_and(|tray| tray.set_icon(Some(slot.image())).is_ok())
    });
    ICONS.set(icons);
}

impl TrayState {
    // Simulate only the four readings. Reuse the installed artwork, conditional
    // layers, symbol and chart paths, without changing a real reading or alert.
    pub(crate) fn alert_icons(
        m: &Monitor,
        key: Option<&str>,
        levels: [i32; 3],
        draft: Option<batteryhub::monitor::Preference>,
        preview_side: Option<usize>,
    ) -> impl FnOnce() -> Vec<u8> + use<> {
        let source = key.and_then(|key| m.devices.iter().find(|d| d.key == key));
        let mut d = Device {
            key: key.unwrap_or_default().to_owned(),
            name: source.map(|d| d.name.clone()).unwrap_or_default(),
            kind: source
                .map(|d| d.kind.clone())
                .unwrap_or_else(|| "keyboard".into()),
            icon: source.and_then(|d| d.icon),
            connected: true,
            ..Device::default()
        };
        let mut s = Settings {
            devices: Default::default(),
            levels,
            ..m.settings.clone()
        };
        let mut pref = draft.unwrap_or_else(|| m.settings.pref(&d.key));
        pref.levels = Some(levels);
        *s.edit(&d.key) = pref;
        let side = preview_side.map_or_else(super::tray_side, |size| size.clamp(16, 128));
        let mut slots = [0, 1, 2, 3].map(|index| {
            d.percent = levels.get(index).copied().unwrap_or(100);
            d.full = index == 3;
            let mut slot = if s.tray_mode == "device" {
                Slot::device(&d, &s, side)
            } else {
                Slot::group(
                    &s,
                    Some(&d),
                    Composition::from_group(&d, &s),
                    Slot::meter(&d, &s),
                    DEFAULT_ROW,
                    side,
                )
            };
            if let Some(c) = &mut slot.composition {
                c.load_charts(m, &d.key);
            }
            slot
        });
        move || {
            let mut data = Vec::with_capacity(8 * side * side * 4);
            for light in [true, false] {
                for slot in &mut slots {
                    slot.light = light;
                    data.extend_from_slice(slot.image().rgba());
                }
            }
            data
        }
    }

    // Build a single draft even for a currently hidden device. Keep the
    // same RGBA header as a taskbar badge, but never convert tray RGBA to
    // premultiplied BGRA. The returned closure runs outside the monitor lock.
    pub(crate) fn draft_preview(
        d: &Device,
        s: &Settings,
        light: bool,
    ) -> impl FnOnce() -> Vec<u8> + use<> {
        let mut slot = Slot::device(d, s, super::tray_side());
        slot.light = light;
        move || {
            let mut pixels = Vec::with_capacity(4 + slot.side * slot.side * 4);
            let side = (slot.side as u16).to_le_bytes();
            pixels.extend_from_slice(&side);
            pixels.extend_from_slice(&side);
            pixels.extend_from_slice(slot.image().rgba());
            pixels
        }
    }

    /// Show the actual slot set, including inherited layouts and individual
    /// overrides. Rasterize only the requested page of larger fleets.
    pub(crate) fn samples(
        self,
        light: bool,
        offset: usize,
        enlarged: bool,
    ) -> Vec<(Option<String>, Vec<u8>)> {
        self.slots
            .into_iter()
            .skip(offset)
            .take(8)
            .map(|mut slot| {
                slot.light = light;
                // Zoom the design, never an already rasterized Explorer bitmap.
                let side = if enlarged { slot.side * 2 } else { slot.side };
                let pixels = slot.raster(side).rgba().to_vec();
                (slot.key, pixels)
            })
            .collect()
    }

    pub(crate) fn from_monitor(m: &Monitor) -> Self {
        let s = &m.settings;
        let layouts = Layouts::read(&s.card_layouts);
        let global = ConditionalSizes::read(&layouts);
        let side = super::tray_side();
        let mut slots = Vec::new();
        let mut badges = BTreeMap::new();
        let mut shared = false;
        let mut rows = 0;
        let mut list_height = 0;
        // Taskbar-only devices need a detail size but never consume a row
        // in the group or pinned list.
        for d in m.visible() {
            let in_tray = s.in_tray(d);
            let on_taskbar = s.on_taskbar(d);
            if !in_tray && !on_taskbar {
                continue;
            }
            let sizes = layouts.for_device(d, &global);
            if on_taskbar {
                badges.insert(d.key.clone(), sizes.detail(s.record));
            }
            if !in_tray {
                continue;
            }
            let grouped = s.shares_tray_icon(d);
            shared |= grouped;
            if rows < PAGE_ROWS {
                list_height += sizes.row();
                rows += 1;
            }
            if !grouped {
                let mut slot = Slot::device(d, s, side);
                if let Some(composition) = &mut slot.composition {
                    composition.load_charts(m, &d.key);
                }
                slot.hover_size = sizes.detail(s.record);
                slots.push(slot);
            }
        }
        if shared {
            slots.insert(0, Slot::aggregate(m, list_height, side));
        } else if slots.is_empty() {
            // Keep the shell menu reachable when all devices are filtered
            // out or live only on the taskbar. Never reuse a device tooltip.
            list_height = DEFAULT_ROW;
            slots.push(Slot {
                ring: Default::default(),
                key: None,
                signal: Signal::Normal,
                composition: None,
                artwork: None,
                tooltip: String::new(),
                side,
                light: false,
                hover_size: Framed(DEFAULT_ROW),
                face: Face::Classic(Meter {
                    pct: None,
                    severity: Severity::Normal,
                }),
            });
        }
        Self {
            auto_show: s.tray_mode == "device"
                && s.tray_auto_show
                && slots.iter().any(|slot| slot.key.is_some()),
            slots,
            badges,
            list_height,
            pin_preference: s.pinned,
            shortcuts_enabled: s.shortcuts_enabled,
        }
    }

    fn size_for(&self, target: &Target) -> Option<PopupSize> {
        match target {
            Target::Group => self
                .slots
                .iter()
                .any(|s| s.key.is_none())
                .then_some(Framed(self.list_height)),
            Target::Tray(key) => self
                .slots
                .iter()
                .find(|s| s.key.as_ref() == Some(key))
                .map(|s| s.hover_size),
            Target::Taskbar(key) => self.badges.get(key).copied(),
        }
    }

    // An active device may disappear, change destination or rejoin the
    // aggregate. Cancel its visit rather than showing an unrelated device.
    pub(super) fn preview_size(&self, enabled: bool) -> (PopupSize, bool) {
        let mut active = TARGET.lock().unwrap_or_else(|e| e.into_inner());
        if enabled
            && !self.pin_preference
            && let Some(target) = active.as_ref()
        {
            if let Some(size) = self.size_for(target) {
                return (size, false);
            }
            *active = None;
            return (Framed(self.list_height), true);
        }
        *active = None;
        (Framed(self.list_height), false)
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

    pub(super) fn sync(mut self, app: &AppHandle) {
        let auto_show = self.auto_show;
        let mut changed = false;
        BADGES.set(std::mem::take(&mut self.badges));
        // Avoid holding any RefCell borrow while interacting with Explorer.
        let mut previous = ICONS.take();
        // A queued frame may predate the latest Explorer DPI notification.
        let side = super::tray_side();
        let light = tray_light().unwrap_or_else(|| previous.get(ID).is_some_and(|s| s.light));
        notify_surface(app, &previous, side, Some(light));
        let primary = previous.get(ID).and_then(|s| s.key.as_deref());
        let mut current = BTreeMap::new();
        for (id, mut slot) in self.assign(primary) {
            slot.side = side;
            slot.light = light;
            let old = previous.remove(&id);
            changed |= old.as_ref().is_none_or(|s| s.key != slot.key);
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
        changed |= !previous.is_empty();
        ICONS.set(current);
        super::visibility::sync(app, auto_show, changed);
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
    fn enlarged_samples_rasterize_the_same_slots_at_double_resolution() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            m.settings.tray_style = "halo".into();
            m.settings.device_tray_style = "glyph".into();
            for light in [true, false] {
                for side in [16, 20, 24, 28, 32] {
                    let mut state = TrayState::from_monitor(&m);
                    let mut expected = Vec::new();
                    for slot in &mut state.slots {
                        slot.side = side;
                        slot.light = light;
                        expected.push((slot.key.clone(), slot.raster(side * 2).rgba().to_vec()));
                    }
                    let actual = state.samples(light, 0, true);
                    assert!(!actual.is_empty());
                    assert_eq!(actual, expected);
                    assert!(
                        actual
                            .iter()
                            .all(|(_, pixels)| pixels.len() == 16 * side * side)
                    );
                }
            }
        }
    }

    #[test]
    fn cached_appearance_changes_without_polling_or_modifying_the_device() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.tray_style = "halo".into();
        m.settings.device_tray_style = "halo".into();
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            m.settings.tray_symbol_weight = 100;
            let old = slots(&m, None);
            m.settings.tray_symbol_weight = 75;
            let new = slots(&m, None);
            assert!(!new.is_empty());
            for (id, slot) in &new {
                assert!(slot.needs_icon(Some(&old[id])));
                assert_eq!(slot.face, old[id].face);
            }
            m.settings.dock_symbol_weight = 135;
            assert_eq!(new, slots(&m, None));
            m.settings.tray_rounded_icons = !m.settings.tray_rounded_icons;
            for (id, slot) in slots(&m, None) {
                assert!(slot.needs_icon(Some(&new[&id])));
            }
            m.settings.tray_rounded_icons = true;
        }
    }

    #[test]
    fn dpi_changes_redraw_cached_icons_without_waiting_for_another_reading() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            let mut cache = slots(&m, None);
            assert!(!cache.is_empty());
            for slot in cache.values_mut() {
                slot.side = 16;
            }
            let original = cache.clone();
            refresh_rasters(&mut cache, 24, None, |_, _| false);
            assert_eq!(cache, original);
            for side in [24, 20, 28, 32, 16] {
                let mut count = 0;
                refresh_rasters(&mut cache, side, None, |id, slot| {
                    let mut expected = original[id].clone();
                    expected.side = side;
                    assert_eq!(&expected, slot);
                    assert_eq!(slot.image().rgba(), expected.raster(side).rgba());
                    count += 1;
                    true
                });
                assert_eq!(count, original.len());
                refresh_rasters(&mut cache, side, None, |_, _| panic!("duplicate redraw"));
            }
            assert_eq!(cache, original);
        }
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
                let mut resized = dark.clone();
                resized.side = if dark.side == 16 { 20 } else { 16 };
                assert!(resized.needs_icon(Some(&dark)));
                assert_eq!(resized.image().width() as usize, resized.side);
                let mut renamed = light.clone();
                renamed.tooltip = "Updated name".into();
                assert!(!renamed.needs_icon(Some(&light)));
            }
        }
    }

    #[test]
    fn skipped_query_preserves_both_tray_modes_until_a_new_reading() {
        let mut m = Monitor::default();
        m.settings.hover = false;
        m.settings.tray_style = "halo".into();
        let mut mouse = Device {
            key: "tray:deferred".into(),
            name: "Desk mouse".into(),
            kind: "mouse".into(),
            percent: 20,
            ..Default::default()
        };
        m.accept(vec![mouse.clone()], 100);
        let capture = |m: &Monitor| {
            (
                Slot::device(&m.devices[0], &m.settings, 24),
                Slot::aggregate(m, DEFAULT_ROW, 24),
            )
        };
        let original = capture(&m);
        assert_eq!(original.0.tooltip, "Desk mouse · 20%");
        for now in [110, 4000] {
            let skip = Device {
                key: mouse.key.clone(),
                connected: false,
                poll_deferred: true,
                replayed: true,
                ..Default::default()
            };
            assert!(m.accept(vec![skip], now).is_empty());
            assert_eq!(capture(&m), original);
            assert!(!m.devices[0].live() && !m.devices[0].current_battery_report());
            assert_eq!(m.devices[0].cached_at, Some(100));
        }
        mouse.percent = 19;
        m.accept(vec![mouse], 4010);
        let updated = capture(&m);
        assert_ne!(updated.0, original.0);
        assert_ne!(updated.1, original.1);
    }

    #[test]
    fn icon_updates_on_power_edges_even_at_the_same_percentage() {
        for style in ["halo", "device"] {
            for mode in ["single", "device"] {
                let mut m = Monitor::default();
                m.settings.tray_mode = mode.into();
                m.settings.device_tray_style = style.into();
                m.settings.tray_style = style.into();
                m.settings.hover = true;
                m.devices = vec![Device {
                    key: "battery".into(),
                    kind: "mouse".into(),
                    connected: true,
                    percent: 100,
                    ..Device::default()
                }];
                let slot = |m: &Monitor| slots(m, None).remove(ID).unwrap();
                let hundred = slot(&m);
                assert_eq!(hundred.signal, Signal::Normal);
                m.devices[0].charging = true;
                let charging = slot(&m);
                assert_eq!(charging.signal, Signal::Charging);
                m.devices[0].full = true;
                let full = slot(&m);
                assert_eq!(full.signal, Signal::Full);
                for (a, b) in [(&hundred, &charging), (&charging, &full), (&full, &hundred)] {
                    assert!(a.needs_icon(Some(b)));
                    assert!(!a.needs_icon(Some(a)));
                    for size in [16, 20, 24, 32] {
                        assert!(a.raster(size).rgba() != b.raster(size).rgba());
                    }
                }
                m.devices[0].full = false;
                m.devices[0].percent = -1;
                let unknown = slot(&m);
                assert_eq!(unknown.signal, Signal::Charging);
                assert!(matches!(
                    unknown.face,
                    Face::Device(Meter { pct: None, .. }, ..)
                        | Face::Halo(Meter { pct: None, .. }, ..)
                ));
                m.devices[0].charging = false;
                m.devices[0].percent = 100;
                assert_eq!(slot(&m), hundred);
            }
        }
    }

    #[test]
    fn threshold_and_full_charge_previews_match_the_live_slot_in_both_palettes() {
        use crate::shell_tray::dock::example_layout;
        let mut m = Monitor::default();
        m.devices = vec![batteryhub::demo().remove(0)];
        let key = m.devices[0].key.clone();
        let levels = [26, 14, 6];
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            for layered in [false, true] {
                m.settings.single_tray_layout = layered.then(|| example_layout(64, 64, "ring"));
                m.settings.edit(&key).tray_layout = layered.then(|| example_layout(64, 64, "bar"));
                m.settings.edit(&key).levels = Some([20, 10, 5]);
                let raw = TrayState::alert_icons(&m, Some(&key), levels, None, None)();
                let enlarged = TrayState::alert_icons(&m, Some(&key), levels, None, Some(55))();
                assert_eq!(enlarged.len(), 8 * 55 * 55 * 4);
                assert_eq!(m.settings.display_levels(&key), [20, 10, 5]);
                m.settings.edit(&key).levels = Some(levels);
                let mut expected = Vec::new();
                for light in [true, false] {
                    for pct in [26, 14, 6, 100] {
                        m.devices[0].percent = pct;
                        m.devices[0].full = pct == 100;
                        expected.extend(
                            TrayState::from_monitor(&m)
                                .samples(light, 0, false)
                                .remove(0)
                                .1,
                        );
                    }
                }
                assert!(raw == expected, "{mode} layered={layered}");
            }
        }
    }

    #[test]
    fn device_draft_is_the_same_physical_raster_as_the_installed_slot() {
        let mut monitor = Monitor::default();
        monitor.settings.tray_mode = "device".into();
        monitor.devices = batteryhub::demo();
        let d = &monitor.devices[0];
        for style in [
            "halo", "glyph", "device", "classic", "battery", "ring", "number",
        ] {
            monitor.settings.edit(&d.key).tray_style = Some(style.into());
            for light in [true, false] {
                let preview = TrayState::draft_preview(d, &monitor.settings, light)();
                let mut actual = slots(&monitor, None)
                    .into_values()
                    .find(|slot| slot.key.as_ref() == Some(&d.key))
                    .unwrap();
                actual.light = light;
                assert_eq!(&preview[..2], &(actual.side as u16).to_le_bytes());
                assert_eq!(&preview[2..4], &preview[..2]);
                assert_eq!(&preview[4..], actual.image().rgba());
            }
        }
    }

    #[test]
    fn device_style_uses_preferences_then_reported_icon_then_device_kind() {
        let mut m = Monitor::default();
        m.settings.device_tray_style = "device".into();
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
        let grouped = slots(&m, None);
        assert_eq!(grouped.len(), 1);
        assert!(grouped[ID].artwork.is_none());
        m.settings.tray_mode = "device".into();
        let tray = slots(&m, Some("demo:keyboard"));
        assert_eq!(tray.len(), m.devices.len());
        let separate = &tray[&format!("{ID}:{key}")];
        assert!(tray[ID].artwork.is_none());
        assert_eq!(separate.artwork.as_ref().unwrap().0, image);
        m.settings.edit(&key).dock_image = Some("880000ff".repeat(4096).into());
        assert_eq!(slots(&m, Some("demo:keyboard")), tray);
        assert_ne!(
            super::super::dock::Badge::new(&m.devices[0], &m.settings),
            before
        );
        m.settings.edit(&key).tray_image = None;
        assert!(slots(&m, None).values().all(|s| s.artwork.is_none()));
        m.settings.tray_mode = "single".into();
        assert_eq!(slots(&m, None), grouped);
    }

    #[test]
    fn device_canvas_repaints_its_own_slot_without_splitting_the_combined_icon() {
        use crate::shell_tray::dock::example_layout;
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let key = "demo:mouse";
        let id = ID.to_owned();
        m.settings.edit(key).dock_layout = Some(example_layout(112, 34, "shape"));
        assert_eq!(slots(&m, None).len(), 1);
        let mut shape = example_layout(64, 64, "shape");
        // Leave one real pixel free even on a 16px shell grid.
        let layer = &mut std::sync::Arc::make_mut(&mut shape).items[0];
        layer.x = 4;
        layer.w = 56;
        m.settings.edit(key).tray_layout = Some(shape);
        assert_eq!(slots(&m, None).len(), 1);
        assert!(slots(&m, None)[ID].composition.is_none());
        m.settings.tray_mode = "device".into();
        let split = slots(&m, None);
        assert_eq!(split.len(), m.devices.len());
        assert_eq!(split[ID].key.as_deref(), Some(key));
        let first = &split[&id];
        let pixels = first.image();
        let at = (first.side / 2 * first.side + first.side / 2) * 4;
        assert_eq!(&pixels.rgba()[at..at + 4], &[200, 120, 40, 128]);
        assert_eq!(&pixels.rgba()[..4], &[0; 4]);
        m.settings.edit(key).tray_layout = Some(example_layout(64, 64, "bar"));
        let changed = slots(&m, None);
        let live = &changed[&id];
        assert!(live.needs_icon(Some(first)));
        assert_ne!(live.image().rgba(), pixels.rgba());
        m.devices[0].percent = 31;
        let updated = slots(&m, None);
        assert!(updated[&id].needs_icon(Some(live)));
        assert_ne!(updated[&id].image().rgba(), live.image().rgba());
        m.settings.edit(key).tray_layout = None;
        assert!(slots(&m, None)[ID].composition.is_none());
        assert_eq!(slots(&m, None).len(), m.devices.len());
    }

    #[test]
    fn individual_overrides_only_apply_in_separate_mode_and_resume_after_switching_back() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.devices[2].percent = 87;
        m.settings.tray_style = "device".into();
        m.settings.device_tray_color = "#112233".into();
        m.settings.edit("demo:mouse").tray_style = Some("ring".into());
        m.settings.edit("demo:headset").tray_color = Some("#Fa608C".into());
        m.settings.edit("demo:keyboard").tray_icon = Some(DeviceIcon::Microphone);
        let pad = m.settings.edit("demo:gamepad");
        pad.display_icon = Some(DeviceIcon::Phone);
        pad.dock_style = Some("number".into());
        pad.dock_icon = Some(DeviceIcon::Laptop);
        pad.dock_color = Some("#775533".into());
        let grouped = slots(&m, Some("demo:mouse"));
        assert_eq!(grouped.len(), 1);
        assert!(matches!(
            grouped[ID].face,
            Face::Device(_, _, DeviceIcon::Headset)
        ));
        m.settings.tray_mode = "device".into();
        let split = slots(&m, Some("demo:gamepad"));
        assert_eq!(split.len(), 4);
        assert_eq!(split[ID].key.as_deref(), Some("demo:gamepad"));
        assert!(matches!(
            split[ID].face,
            Face::Halo(Meter { pct: Some(100), .. }, _, DeviceIcon::Phone)
        ));
        for (i, style, color, icon) in [
            (0, "ring", "#112233", DeviceIcon::Mouse),
            (1, "halo", "#Fa608C", DeviceIcon::Headset),
            (2, "halo", "#112233", DeviceIcon::Microphone),
        ] {
            let d = &m.devices[i];
            let slot = &split[&format!("{ID}:{}", d.key)];
            assert_eq!(slot.key.as_ref(), Some(&d.key));
            assert_eq!(
                slot.face,
                Face::new(Slot::meter(d, &m.settings), style, color, false, Some(icon))
            );
        }
        m.settings.tray_mode = "single".into();
        assert_eq!(slots(&m, Some("demo:gamepad")), grouped);
        m.settings.tray_mode = "device".into();
        assert_eq!(slots(&m, Some("demo:gamepad")), split);
        m.settings.edit("demo:keyboard").tray_icon = None;
        m.settings.edit("demo:headset").tray_color = None;
        m.settings.edit("demo:mouse").tray_style = None;
        m.settings.tray_mode = "single".into();
        let combined = slots(&m, Some("demo:mouse"));
        assert_eq!(combined.len(), 1);
        assert!(matches!(
            combined[ID].face,
            Face::Device(_, _, DeviceIcon::Headset)
        ));
    }

    #[test]
    fn charts_follow_the_actual_source_and_never_reuse_another_devices_trace() {
        use crate::shell_tray::dock::example_layout;
        use std::sync::Arc;
        let mut m = Monitor::open(true);
        let mut layout = example_layout(64, 64, "history");
        let layers = &mut Arc::make_mut(&mut layout).items;
        layers[0].chart = Some(batteryhub::monitor::ChartStyle {
            hours: 24,
            mode: "area".into(),
            auto: true,
            grid: false,
            dots: false,
            width: 3,
            charging: "#30bb77".into(),
        });
        let mut other = layers[0].clone();
        other.id = "step".into();
        other.chart.as_mut().unwrap().mode = "step".into();
        layers.push(other.clone());
        other.id = "week".into();
        other.chart.as_mut().unwrap().hours = 168;
        layers.push(other);
        m.settings.single_tray_layout = Some(layout.clone());
        m.settings.device_tray_layout = Some(layout);
        let mouse = m.chart("demo:mouse", 24);
        let keyboard = m.chart("demo:keyboard", 24);
        assert!(!mouse.is_empty() && !keyboard.is_empty() && mouse != keyboard);
        let charts = |m: &Monitor| {
            slots(m, None)[ID]
                .composition
                .as_ref()
                .unwrap()
                .charts
                .clone()
        };
        assert_eq!(charts(&m)[&24], keyboard);
        m.settings.tray_focus = Some("demo:mouse".into());
        assert_eq!(charts(&m)[&24], mouse);
        assert_eq!(charts(&m).len(), 2);
        assert_eq!(charts(&m)[&168], m.chart("demo:mouse", 168));
        m.settings.tray_mode = "device".into();
        for slot in slots(&m, None).values() {
            let trace = &slot.composition.as_ref().unwrap().charts[&24];
            assert_eq!(*trace, m.chart(slot.key.as_deref().unwrap(), 24));
        }
        m.history.clear(Some("demo:mouse"));
        m.settings.tray_mode = "single".into();
        assert!(charts(&m)[&24].is_empty());
        m.settings.tray_focus = None;
        assert_eq!(charts(&m)[&24], keyboard);
        m.settings.record = false;
        assert!(charts(&m)[&24].is_empty());
    }

    #[test]
    fn tray_templates_bind_to_one_source_or_each_matching_device_and_render_native_samples() {
        use crate::shell_tray::dock::example_layout;
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.single_tray_layout = Some(example_layout(64, 64, "shape"));
        m.settings.device_tray_layout = Some(example_layout(64, 64, "bar"));
        m.settings.edit("demo:keyboard").tray_icon = Some(DeviceIcon::Speaker);
        m.settings.edit("demo:mouse").tray_layout = Some(example_layout(64, 64, "ring"));
        m.settings.edit("demo:gamepad").display_location = DisplayLocation::Taskbar;
        let combined = slots(&m, None);
        let group = combined[ID].composition.as_ref().unwrap();
        assert_eq!(group.layout.items[0].kind, "shape");
        assert_eq!(group.icon, DeviceIcon::Keyboard);
        assert_eq!(group.pct, Some(18));
        let sample = TrayState::from_monitor(&m).samples(false, 0, false);
        assert_eq!(sample.len(), 1);
        assert_eq!(sample[0].0, None);
        assert_eq!(sample[0].1, combined[ID].image().rgba());
        m.settings.tray_focus = Some("demo:mouse".into());
        let preferred = slots(&m, None);
        assert_eq!(
            preferred[ID].composition.as_ref().unwrap().icon,
            DeviceIcon::Mouse
        );
        m.settings.tray_mode = "device".into();
        let separate = slots(&m, None);
        assert_eq!(separate.len(), 3);
        assert_eq!(
            separate[ID].composition.as_ref().unwrap().layout.items[0].kind,
            "ring"
        );
        assert_eq!(
            separate[&format!("{ID}:demo:headset")]
                .composition
                .as_ref()
                .unwrap()
                .layout
                .items[0]
                .kind,
            "bar"
        );
        let keyboard = &separate[&format!("{ID}:demo:keyboard")];
        assert!(keyboard.composition.is_none());
        assert!(matches!(
            keyboard.face,
            Face::Halo(_, _, DeviceIcon::Speaker)
        ));
        let samples = TrayState::from_monitor(&m).samples(true, 0, false);
        assert_eq!(samples.len(), 3);
        assert_eq!(
            TrayState::from_monitor(&m).samples(true, 2, false),
            samples[2..]
        );
        assert!(
            TrayState::from_monitor(&m)
                .samples(true, usize::MAX, false)
                .is_empty()
        );
        assert!(samples.iter().all(|(key, pixels)| key.is_some()
            && pixels.len() == crate::shell_tray::tray_side().pow(2) * 4));
        m.settings.tray_mode = "single".into();
        assert_eq!(slots(&m, None), preferred);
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
        assert_eq!(single.slots.len(), 1);
        assert_eq!(single.slots[0].key, None);
        assert!(matches!(
            single.slots[0].face,
            Face::Device(_, _, DeviceIcon::Keyboard)
        ));
        m.settings.tray_style = "glyph".into();
        assert!(matches!(
            slots(&m, None)[ID].face,
            Face::Glyph(_, DeviceIcon::Keyboard, _)
        ));
        m.settings.edit("demo:keyboard").display_location = DisplayLocation::Tray;
        assert_eq!(slots(&m, None).len(), 1);
        m.settings.tray_mode = "device".into();
        let split = slots(&m, Some("demo:mouse"));
        assert_eq!(split.len(), 2);
        assert_eq!(split[ID].key.as_deref(), Some("demo:headset"));
        assert!(split.contains_key(&format!("{ID}:demo:keyboard")));
        assert_eq!(split[ID].hover_size, DEFAULT_HOVER);
        assert_eq!(
            split[&format!("{ID}:demo:keyboard")].hover_size,
            hover_canvas(95 + DETAIL_HEIGHT)
        );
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
            assert_eq!(entry.hover_size, Framed(DEFAULT_ROW));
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
    fn filtered_devices_drop_their_badges_rows_and_tooltips_but_keep_the_app_entry() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.devices.truncate(2);
        m.devices[0].connected = false;
        m.devices[1].asleep = true;
        m.settings.dock_enabled = true;
        m.settings.tray_mode = "device".into();
        m.settings.hover = false;
        let offline = "demo:mouse";
        let sleeping = "demo:headset";
        m.settings.edit(offline).alias = "Desk mouse".into();
        m.settings.edit(sleeping).alias = "Headset".into();
        m.settings.card_layouts = json!({
            "version": 1, "byDevice": {
                "demo:mouse": {"tray": {"height": 100, "items": []}}
            }
        })
        .to_string();
        let all = TrayState::from_monitor(&m);
        assert_eq!(all.list_height, 108 + DEFAULT_ROW);
        assert_eq!(all.badges.len(), 2);
        assert!(all.slots[0].tooltip.contains("Desk mouse"));

        m.settings.show_offline_icons = false;
        let filtered = TrayState::from_monitor(&m);
        assert_eq!(filtered.list_height, DEFAULT_ROW);
        assert_eq!(filtered.size_for(&Target::Tray(offline.into())), None);
        assert_eq!(filtered.size_for(&Target::Taskbar(offline.into())), None);
        let remaining = slots(&m, Some(offline));
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[ID].key.as_deref(), Some(sleeping));
        assert!(remaining[ID].tooltip.contains("Headset"));

        m.settings.show_sleeping_icons = false;
        for mode in ["single", "device"] {
            m.settings.tray_mode = mode.into();
            let empty = TrayState::from_monitor(&m);
            assert!(empty.badges.is_empty());
            assert_eq!(empty.list_height, DEFAULT_ROW);
            let entries: BTreeMap<_, _> = empty.assign(Some(sleeping)).collect();
            assert_eq!(entries.len(), 1);
            assert!(entries[ID].key.is_none() && entries[ID].tooltip.is_empty());
            assert!(matches!(
                entries[ID].face,
                Face::Classic(Meter { pct: None, .. })
            ));
        }
        m.settings.edit(offline).show_offline_icons = Some(true);
        let restored = TrayState::from_monitor(&m);
        assert_eq!(restored.slots[0].key.as_deref(), Some(offline));
        assert_eq!(restored.list_height, 108);
        assert_eq!(restored.badges[offline], hover_canvas(108 + DETAIL_HEIGHT));
        m.settings.edit(offline).show_offline_icons = None;
        m.devices[0].connected = true;
        m.devices[1].asleep = false;
        let awake = TrayState::from_monitor(&m);
        assert_eq!(awake.list_height, all.list_height);
        assert_eq!(awake.badges, all.badges);
        assert_eq!(awake.slots.len(), 2);
    }

    #[test]
    fn hiding_a_sleeping_device_cancels_its_hover_and_recomputes_the_shared_icon() {
        let _guard = TARGET_TEST.lock().unwrap();
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.show_sleeping_icons = false;
        m.settings.dock_enabled = true;
        let key = "demo:keyboard";
        let before = TrayState::from_monitor(&m);
        assert_eq!(m.tray_meter().0, Some(18));
        BADGES.set(before.badges);
        clear_focus();
        assert_eq!(focus(Source::Taskbar(key)), Some((DEFAULT_HOVER, true)));
        m.devices[2].asleep = true;
        let filtered = TrayState::from_monitor(&m);
        assert_eq!(filtered.preview_size(true), (Framed(3 * DEFAULT_ROW), true));
        assert_eq!(hover_target(), None);
        assert_eq!(m.tray_meter().0, Some(58));
        assert_eq!(filtered.slots.len(), 1);
        assert_eq!(filtered.slots[0].key, None);
        assert_eq!(filtered.slots[0].hover_size, Framed(3 * DEFAULT_ROW));
        assert!(!filtered.badges.contains_key(key));
        m.devices[2].asleep = false;
        let awake = TrayState::from_monitor(&m);
        assert_eq!(m.tray_meter().0, Some(18));
        assert_eq!(awake.list_height, 4 * DEFAULT_ROW);
        assert_eq!(awake.badges[key], DEFAULT_HOVER);
        BADGES.take();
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
        m.settings.device_tray_style = "number".into();
        m.settings.edit(&d.key).alias = "Desk mouse".into();
        m.settings.edit(&d.key).levels = Some([50, 44, 10]);
        let live = Slot::device(&d, &m.settings, 16);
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
        let offline = Slot::device(&d, &m.settings, 16);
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
        m.settings.language = Some("zh-CN".into());
        let named = Slot::device(&d, &m.settings, 16);
        assert!(!named.tooltip.contains("43"));
        assert_eq!(named.tooltip, "Desk mouse · 正常");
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
        assert_ne!(slots(&m, None)[ID].face, named.face);
        m.settings.tray_mode = "device".into();
        assert_eq!(slots(&m, None)[ID].face, named.face);
    }

    #[test]
    fn hover_targets_track_source_identity_and_fall_back_to_the_list_on_pin_or_disable() {
        let _guard = TARGET_TEST.lock().unwrap();
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let key = "demo:keyboard";
        let dock_only = "demo:mouse";
        m.settings.edit(key).display_location = DisplayLocation::Both;
        m.settings.edit(dock_only).display_location = DisplayLocation::Taskbar;
        m.settings.card_layouts = json!({"version":1, "byDevice":{
            "demo:mouse":{"tray":{"height":157, "items":[]}}
        }})
        .to_string();
        let state = TrayState::from_monitor(&m);
        let list_height = 3 * DEFAULT_ROW;
        assert_eq!(state.list_height, list_height);
        BADGES.set(state.badges.clone());
        ICONS.set(slots(&m, None));
        let id = format!("{ID}:{key}");
        clear_focus();
        assert_eq!(device_key(ID), None);
        assert_eq!(focus(Source::Tray(ID)), Some((Framed(list_height), true)));
        assert_eq!(hover_target(), None);
        m.settings.tray_mode = "device".into();
        let state = TrayState::from_monitor(&m);
        ICONS.set(slots(&m, None));
        assert_eq!(device_key(&id).as_deref(), Some(key));
        assert_eq!(focus(Source::Tray(&id)), Some((DEFAULT_HOVER, true)));
        assert_eq!(focus(Source::Tray(&id)), Some((DEFAULT_HOVER, false)));
        assert_eq!(hover_target().as_deref(), Some(key));
        assert_eq!(focus(Source::Taskbar(key)), Some((DEFAULT_HOVER, true)));
        assert!(over_badge(Some(key)));
        assert_eq!(
            focus(Source::Taskbar(dock_only)),
            Some((hover_canvas(165 + DETAIL_HEIGHT), true))
        );
        assert!(!over_badge(Some(key)));
        assert_eq!(hover_target().as_deref(), Some(dock_only));
        assert_eq!(
            state.preview_size(true),
            (hover_canvas(165 + DETAIL_HEIGHT), false)
        );
        assert_eq!(state.preview_size(false), (Framed(list_height), false));
        assert_eq!(hover_target(), None);
        focus(Source::Taskbar(dock_only));
        m.settings.pinned = true;
        assert_eq!(
            TrayState::from_monitor(&m).preview_size(true),
            (Framed(list_height), false)
        );
        assert_eq!(hover_target(), None);
        m.settings.pinned = false;
        focus(Source::Tray(&id));
        m.settings.tray_mode = "single".into();
        m.settings.edit(key).display_location = DisplayLocation::Default;
        let grouped = TrayState::from_monitor(&m);
        assert_eq!(grouped.preview_size(true), (Framed(list_height), true));
        assert_eq!(hover_target(), None);
        assert_eq!(focus(Source::Taskbar("unknown")), None);
        ICONS.take();
        BADGES.take();
    }

    #[test]
    fn popup_sizes_follow_independent_local_and_inherited_battery_rules() {
        let raw = r#"{"version":1,
            "tray":{"height":70,"items":[],"rules":[
                {"condition":{"kind":"range","min":0,"max":10},"design":{"height":120,"items":[]}}]},
            "byDevice":{"k":{"hover":{"width":100,"height":60,"items":[],"rules":[
                {"condition":{"kind":"range","min":0,"max":10},"design":{"width":222,"height":155,"items":[]}},
                {"condition":{"kind":"charging"},"design":{"width":200,"height":50,"items":[]}}
            ]}}}}"#;
        let pair = Layouts::read(raw);
        let global = ConditionalSizes::read(&pair);
        let sizes = |d: &Device| pair.for_device(d, &global);
        let mut device = Device {
            connected: true,
            key: "k".into(),
            percent: 10,
            ..Device::default()
        };
        assert_eq!(sizes(&device).row(), 128);
        assert_eq!(
            sizes(&device).detail(true),
            PopupSize::Canvas {
                width: 222,
                height: 155
            }
        );
        device.charging = true;
        assert_eq!(
            sizes(&device).detail(true),
            PopupSize::Canvas {
                width: 200,
                height: 50
            }
        );
        device.charging = false;
        device.percent = 11;
        assert_eq!(
            sizes(&device).detail(true),
            PopupSize::Canvas {
                width: 100,
                height: 60
            }
        );
        assert_eq!(sizes(&device).row(), 78);
        device.key = "no-override".into();
        device.percent = 0;
        assert_eq!(
            sizes(&device).detail(true),
            hover_canvas(128 + DETAIL_HEIGHT)
        );
    }

    #[test]
    fn custom_tray_layout_is_bounded_and_independent_of_overview() {
        let row_height = |raw: &str| Layouts::read(raw).sizes().row();
        assert_eq!(row_height(""), 62);
        assert_eq!(row_height("broken"), 62);
        assert_eq!(row_height(r#"{"version":1,"overview":{"height":204}}"#), 62);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":96.5}}"#), 105);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":10000}}"#), 228);
        assert_eq!(row_height(r#"{"version":1,"tray":{"height":-50}}"#), 56);
        assert_eq!(row_height(r#"{"version":2,"tray":{"height":96}}"#), 62);
    }

    #[test]
    fn hover_canvas_is_bounded_and_an_empty_layer_list_remains_a_design() {
        let size = |raw: &str| Layouts::read(raw).sizes().detail(true);
        assert_eq!(size(""), DEFAULT_HOVER);
        assert_eq!(size("").logical(), (344, 348));
        assert_eq!(
            Layouts::read("").sizes().detail(false).logical(),
            (344, 216)
        );
        assert_eq!(size("").fit(144, 172, 480), (172, 174));
        assert_eq!(size("not JSON"), DEFAULT_HOVER);
        assert_eq!(
            size(r#"{"version":2,"hover":{"height":96,"items":[]}}"#),
            DEFAULT_HOVER
        );
        assert_eq!(
            size(r#"{"version":1,"tray":{"height":68,"items":[]}}"#),
            DEFAULT_HOVER
        );
        assert_eq!(
            size(r#"{"version":1,"tray":{"height":54,"items":[]}}"#),
            hover_canvas(62 + DETAIL_HEIGHT)
        );
        for (design, expected) in [
            (json!({"height": 247.5,"items":[]}), 256),
            (json!({"height": 421,"items":[]}), 428),
            (json!({"height": -1,"items":[]}), 56),
            (json!({"items":[]}), 56),
            (json!({"height": "bad","items":[]}), 56),
            (json!({"height": 320,"items":null}), 86 + DETAIL_HEIGHT),
            (json!({"height": 320}), 86 + DETAIL_HEIGHT),
        ] {
            let raw = json!({
                "version": 1,
                "tray": {"height":78, "items":[]},
                "hover": design
            })
            .to_string();
            let popup = if design["items"].is_array() {
                Framed(expected)
            } else {
                hover_canvas(expected)
            };
            assert_eq!(size(&raw), popup, "{raw}");
            assert_eq!(Layouts::read(&raw).sizes().row(), 86);
        }
    }

    #[test]
    fn only_finite_widths_with_a_layer_array_opt_into_a_full_window() {
        let resolve = |design: serde_json::Value| {
            let raw = json!({"version":1, "hover":design}).to_string();
            Layouts::read(&raw).sizes().detail(true)
        };
        for (design, width, height) in [
            (json!({"width":315.5,"height":120.3,"items":[]}), 316, 120),
            (
                json!({"width":1280,"height":960,"items":[{"kind":"name"}]}),
                1280,
                960,
            ),
            (json!({"width":2000,"height":10000,"items":[]}), 1280, 960),
            (json!({"width":-5,"height":0,"items":[]}), 64, 32),
            (json!({"width":340,"items":[]}), 340, 32),
            (json!({"width":64,"height":"65","items":[]}), 64, 32),
        ] {
            assert_eq!(resolve(design), PopupSize::Canvas { width, height });
        }
        for width in [
            json!(null),
            json!(false),
            json!("600"),
            json!({}),
            json!([]),
        ] {
            assert_eq!(
                resolve(json!({"width":width,"height":101,"items":[]})),
                Framed(109)
            );
        }
        assert_eq!(resolve(json!({"width":800,"height":90})), DEFAULT_HOVER);
        assert_eq!(resolve(json!({"width":800,"items":{}})), DEFAULT_HOVER);
    }

    #[test]
    fn independent_canvas_follows_tray_and_floating_badges_but_pin_restores_the_list() {
        let _guard = TARGET_TEST.lock().unwrap();
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let key = "demo:keyboard";
        let mouse = "demo:mouse";
        m.settings.edit(key).display_location = DisplayLocation::Both;
        m.settings.edit(mouse).display_location = DisplayLocation::Taskbar;
        m.settings.edit(mouse).dock_floating = true;
        let mut raw = json!({
            "version":1,
            "hover":{"width":680, "height":128, "items":[]},
            "byDevice":{"demo:keyboard":{"hover":{"width":240, "height":112, "items":[]}}}
        });
        m.settings.card_layouts = raw.to_string();
        let state = TrayState::from_monitor(&m);
        let list = Framed(3 * DEFAULT_ROW);
        let shared = PopupSize::Canvas {
            width: 680,
            height: 128,
        };
        let own = PopupSize::Canvas {
            width: 240,
            height: 112,
        };
        BADGES.set(state.badges);
        ICONS.set(slots(&m, None));
        clear_focus();
        assert_eq!(focus(Source::Tray(ID)), Some((list, true)));
        m.settings.tray_mode = "device".into();
        ICONS.set(slots(&m, None));
        assert_eq!(focus(Source::Taskbar(mouse)), Some((shared, true)));
        assert_eq!(
            focus(Source::Tray(&format!("{ID}:{key}"))),
            Some((own, true))
        );
        assert_eq!(focus(Source::Taskbar(key)), Some((own, true)));
        raw["byDevice"][key]["hover"]["width"] = json!(540);
        m.settings.card_layouts = raw.to_string();
        let next = TrayState::from_monitor(&m);
        let resized = PopupSize::Canvas {
            width: 540,
            height: 112,
        };
        assert_eq!(next.preview_size(true), (resized, false));
        assert_eq!(next.size_for(&Target::Tray(key.into())), Some(resized));
        raw["byDevice"][key]["hover"] = json!({"height":94,"items":[]});
        m.settings.card_layouts = raw.to_string();
        assert_eq!(
            TrayState::from_monitor(&m).preview_size(true),
            (Framed(102), false)
        );
        raw["byDevice"][key]["hover"] = json!(null);
        m.settings.card_layouts = raw.to_string();
        assert_eq!(
            TrayState::from_monitor(&m).preview_size(true),
            (shared, false)
        );
        m.settings.pinned = true;
        assert_eq!(
            TrayState::from_monitor(&m).preview_size(true),
            (list, false)
        );
        assert_eq!(hover_target(), None);
        BADGES.take();
        ICONS.take();
    }

    #[test]
    fn hover_canvas_updates_on_the_active_device_and_falls_back_without_changing_the_list() {
        let _guard = TARGET_TEST.lock().unwrap();
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let keyboard = "demo:keyboard";
        let mouse = "demo:mouse";
        m.settings.edit(keyboard).display_location = DisplayLocation::Both;
        m.settings.edit(mouse).display_location = DisplayLocation::Taskbar;
        m.settings.edit(mouse).dock_floating = true;
        let mut raw = json!({
            "version":1,
            "tray":{"height":72, "items":[]},
            "hover":{"height":284, "items":[]},
            "byDevice":{
                "demo:keyboard":{
                    "tray":{"height":105,"items":[]},
                    "hover":{"height":380, "items":[{"kind":"runtime"}]}
                },
                "demo:mouse":{"tray":{"height":157,"items":[]}}
            }
        });
        m.settings.card_layouts = raw.to_string();
        let state = TrayState::from_monitor(&m);
        let list = 2 * 80 + 113;
        assert_eq!(state.size_for(&Target::Group), Some(Framed(list)));
        assert_eq!(state.size_for(&Target::Tray(keyboard.into())), None);
        m.settings.tray_mode = "device".into();
        let state = TrayState::from_monitor(&m);
        assert_eq!(state.size_for(&Target::Group), None);
        assert_eq!(
            state.size_for(&Target::Tray(keyboard.into())),
            Some(Framed(388))
        );
        assert_eq!(
            state.size_for(&Target::Taskbar(keyboard.into())),
            Some(Framed(388))
        );
        assert_eq!(
            state.size_for(&Target::Taskbar(mouse.into())),
            Some(Framed(292))
        );
        BADGES.set(state.badges.clone());
        clear_focus();
        assert_eq!(focus(Source::Taskbar(mouse)), Some((Framed(292), true)));
        assert_eq!(focus(Source::Taskbar(keyboard)), Some((Framed(388), true)));
        let mut check = |layouts: &serde_json::Value, expected| {
            m.settings.card_layouts = layouts.to_string();
            let next = TrayState::from_monitor(&m);
            assert_eq!(next.preview_size(true), (expected, false));
            assert_eq!(hover_target().as_deref(), Some(keyboard));
            assert_eq!(
                next.size_for(&Target::Tray(keyboard.into())),
                Some(expected)
            );
        };
        raw["byDevice"][keyboard]["hover"] = json!({"height": 91, "items":[]});
        check(&raw, Framed(99));
        raw["byDevice"][keyboard]["hover"] = json!(null);
        check(&raw, Framed(292));
        raw["hover"] = json!(null);
        check(&raw, hover_canvas(113 + DETAIL_HEIGHT));
        raw["byDevice"][keyboard]["tray"] = json!(null);
        check(&raw, hover_canvas(80 + DETAIL_HEIGHT));
        raw["tray"] = json!(null);
        check(&raw, hover_canvas(76 + DETAIL_HEIGHT));
        clear_focus();
        BADGES.take();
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
        assert_eq!(state.list_height, 109 + 3 * 78);
        assert_eq!(state.slots[0].hover_size, hover_canvas(109 + DETAIL_HEIGHT));
        assert!(
            state.slots[1..]
                .iter()
                .all(|s| s.hover_size == hover_canvas(78 + DETAIL_HEIGHT))
        );
        m.devices.clear();
        assert_eq!(TrayState::from_monitor(&m).list_height, DEFAULT_ROW);
    }

    #[test]
    fn off_page_details_show_only_the_selected_card_but_group_and_pin_keep_seven_rows() {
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
        assert_eq!(state.list_height, head + 108);
        assert_eq!(state.size_for(&Target::Tray("row0".into())), None);
        assert_eq!(
            state.size_for(&Target::Tray("row8".into())),
            Some(hover_canvas(228 + DETAIL_HEIGHT))
        );
        assert_eq!(
            state.size_for(&Target::Tray("row9".into())),
            Some(DEFAULT_HOVER)
        );
        // Rebinding the primary icon must not change the snapshot order.
        let assigned: BTreeMap<_, _> = state.assign(Some("row8")).collect();
        assert_eq!(assigned[ID].hover_size, hover_canvas(228 + DETAIL_HEIGHT));
        assert_eq!(assigned[&format!("{ID}:row1")].hover_size, DEFAULT_HOVER);
        m.settings.pinned = true;
        assert_eq!(TrayState::from_monitor(&m).list_height, head + 108);
        m.settings.pinned = false;
        m.settings.edit("row7").display_location = DisplayLocation::Taskbar;
        let filtered = TrayState::from_monitor(&m);
        assert_eq!(filtered.list_height, head + 228);
        assert_eq!(filtered.size_for(&Target::Tray("row7".into())), None);
        assert_eq!(
            filtered.size_for(&Target::Taskbar("row7".into())),
            Some(hover_canvas(108 + DETAIL_HEIGHT))
        );
        m.settings.edit("row7").display_location = DisplayLocation::Both;
        m.settings.tray_mode = "single".into();
        assert_eq!(
            TrayState::from_monitor(&m).size_for(&Target::Group),
            Some(Framed(head + 108))
        );
        m.settings.edit("row8").tray_style = Some("glyph".into());
        let mixed = slots(&m, Some("row8"));
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[ID].key, None);
        assert_eq!(mixed[ID].hover_size, Framed(head + 108));
        m.settings.tray_mode = "device".into();
        let mixed = slots(&m, None);
        assert_eq!(
            mixed[&format!("{ID}:row7")].hover_size,
            hover_canvas(108 + DETAIL_HEIGHT)
        );
        assert_eq!(
            mixed[&format!("{ID}:row8")].hover_size,
            hover_canvas(228 + DETAIL_HEIGHT)
        );
    }
}
