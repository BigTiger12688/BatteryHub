//! Device icon designs use logical coordinates. No paths, executable markup
//! or platform font handles are stored in the settings file.
use super::battery_rules;
use crate::DeviceIcon;
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

/// Only the built-in catalogue may supply curve commands. User-defined
/// polygons are plain vertices inside a 100 by 100 logical grid.
#[derive(Debug, Deserialize)]
pub struct ShapeSpec {
    #[serde(default)]
    pub path: Vec<Vec<f32>>,
    #[serde(default)]
    pub open: bool,
}

pub fn shapes() -> &'static BTreeMap<String, ShapeSpec> {
    static SHAPES: OnceLock<BTreeMap<String, ShapeSpec>> = OnceLock::new();
    SHAPES.get_or_init(|| {
        serde_json::from_str(include_str!("../../frontend/src/StudioShapes.json"))
            .expect("invalid built-in shape catalogue")
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Geometry {
    #[serde(rename = "type")]
    pub kind: String,
    pub turn: u8,
    pub width: u8,
    pub stroke: String,
    pub hollow: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertices: Option<Vec<[u8; 2]>>,
}

impl Geometry {
    fn valid(&self) -> bool {
        shapes().get(&self.kind).is_some_and(|spec| {
            self.turn <= 3
                && self.width <= 32
                && (self.width > 0 || (!spec.open && !self.hollow))
                && (self.stroke.is_empty() || color(&self.stroke))
                && self.vertices.as_ref().is_none_or(|points| {
                    (3..=16).contains(&points.len()) && points.iter().flatten().all(|v| *v <= 100)
                })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartStyle {
    pub hours: u16,
    pub mode: String,
    pub auto: bool,
    pub grid: bool,
    pub dots: bool,
    /// Empty means the entire line uses the layer's colour.
    pub charging: String,
    pub width: u8,
}

impl ChartStyle {
    fn valid(&self) -> bool {
        crate::history::CHART_WINDOWS.contains(&self.hours)
            && matches!(self.mode.as_str(), "line" | "step" | "area" | "bars")
            && (1..=16).contains(&self.width)
            && (self.charging.is_empty() || color(&self.charging))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GaugeStyle {
    pub vertical: bool,
    pub reverse: bool,
    /// Degrees clockwise from twelve o'clock.
    pub start: u16,
    pub span: u16,
    pub segments: u8,
    /// Percentage of each segment's pitch.
    pub gap: u8,
    pub markers: bool,
}

impl GaugeStyle {
    fn valid(&self) -> bool {
        self.start < 360
            && (15..=360).contains(&self.span)
            && (1..=40).contains(&self.segments)
            && self.gap <= 70
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconLayout {
    pub version: u8,
    pub width: u16,
    pub height: u16,
    /// Back to front in painting order.
    pub items: Vec<IconLayer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<IconRule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconRule {
    pub condition: battery_rules::Condition,
    pub design: Arc<IconLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconLayer {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauge: Option<GaugeStyle>,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub color: String,
    /// Absent on user-picked, literal colors, including existing designs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    pub track: String,
    #[serde(rename = "trackAuto", default, skip_serializing_if = "Option::is_none")]
    pub track_auto: Option<bool>,
    #[serde(
        rename = "trackOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub track_opacity: Option<u8>,
    pub font: String,
    #[serde(rename = "fitText", default, skip_serializing_if = "Option::is_none")]
    pub fit_text: Option<bool>,
    pub size: u16,
    pub bold: bool,
    pub percent: bool,
    pub align: String,
    pub radius: u16,
    pub opacity: u8,
    pub icon: Option<DeviceIcon>,
    #[serde(rename = "iconFit", default, skip_serializing_if = "Option::is_none")]
    pub icon_fit: Option<String>,
    #[serde(
        rename = "iconWeight",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub icon_weight: Option<u8>,
    #[serde(
        rename = "roundedIcon",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub rounded_icon: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pixel: bool,
    pub text: String,
    pub warning: bool,
}

pub(super) fn color(s: &str) -> bool {
    s.strip_prefix('#')
        .is_some_and(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn valid_icon_image(s: &str) -> bool {
    s.len() == 64 * 64 * 8
        && s.bytes().all(|b| b.is_ascii_hexdigit())
        && s.as_bytes()
            .as_chunks::<8>()
            .0
            .iter()
            .any(|pixel| &pixel[6..] != b"00")
}

impl IconLayout {
    pub fn needs_image(&self) -> bool {
        self.items.iter().any(|layer| layer.kind == "image")
    }

    /// Empty or temporarily invisible drafts may be previewed, never installed.
    pub fn valid_draft(&self, dock: bool) -> bool {
        self.valid_structure(dock)
            && self.rules.iter().all(|r| {
                r.image.is_some() == r.design.needs_image()
                    && r.image.as_deref().is_none_or(valid_icon_image)
            })
    }

    fn valid_structure(&self, dock: bool) -> bool {
        let size_ok = if dock {
            (24..=320).contains(&self.width) && (20..=48).contains(&self.height)
        } else {
            self.width == 64 && self.height == 64
        };
        self.version == 1
            && size_ok
            && self.items.len() <= 24
            && battery_rules::valid(self.rules.iter().map(|r| r.condition))
            && self
                .rules
                .iter()
                .all(|r| r.design.rules.is_empty() && r.design.valid(dock))
            && self.items.iter().enumerate().all(|(i, layer)| {
                matches!(
                    layer.kind.as_str(),
                    "icon"
                        | "reading"
                        | "bar"
                        | "ring"
                        | "name"
                        | "text"
                        | "shape"
                        | "image"
                        | "history"
                ) && (1..=64).contains(&layer.id.len())
                    && match &layer.chart {
                        Some(chart) => layer.kind == "history" && chart.valid(),
                        None => layer.kind != "history",
                    }
                    && layer
                        .gauge
                        .is_none_or(|g| matches!(layer.kind.as_str(), "bar" | "ring") && g.valid())
                    && layer
                        .geometry
                        .as_ref()
                        .is_none_or(|g| layer.kind == "shape" && g.valid())
                    && !self.items[..i].iter().any(|other| other.id == layer.id)
                    && layer.w > 0
                    && layer.h > 0
                    && u32::from(layer.x) + u32::from(layer.w) <= u32::from(self.width)
                    && u32::from(layer.y) + u32::from(layer.h) <= u32::from(self.height)
                    && (1..=128).contains(&layer.size)
                    && layer.opacity <= 100
                    && layer.radius <= 160
                    && matches!(layer.align.as_str(), "left" | "center" | "right")
                    && color(&layer.color)
                    && color(&layer.track)
                    && layer.tone.as_deref().is_none_or(|tone| {
                        layer.kind != "image"
                            && matches!(tone, "adaptive" | "foreground" | "contrast")
                    })
                    && (!layer.pixel || layer.kind == "icon")
                    && (layer.rounded_icon.is_none() || layer.kind == "icon")
                    && layer
                        .icon_weight
                        .is_none_or(|w| layer.kind == "icon" && (70..=150).contains(&w))
                    && layer
                        .icon_fit
                        .as_deref()
                        .is_none_or(|fit| layer.kind == "icon" && matches!(fit, "wide" | "stretch"))
                    && ((layer.track_auto.is_none() && layer.track_opacity.is_none())
                        || (matches!(layer.kind.as_str(), "bar" | "ring")
                            && layer.track_opacity.unwrap_or(100) <= 100))
                    && !layer.font.trim().is_empty()
                    && (layer.fit_text.is_none()
                        || matches!(layer.kind.as_str(), "reading" | "name" | "text"))
                    && layer.font.encode_utf16().count() <= 31
                    && !layer.font.chars().any(char::is_control)
                    && layer.text.chars().count() <= 64
                    && !layer.text.chars().any(char::is_control)
            })
    }

    pub fn valid(&self, dock: bool) -> bool {
        self.valid_draft(dock) && self.items.iter().any(visible)
    }
}

fn visible(item: &IconLayer) -> bool {
    item.opacity > 0 && (item.kind != "text" || !item.text.trim().is_empty())
}

// Only repair pictures while loading persisted settings. Keep strict validation
// for edits arriving over IPC. Old per-device icons may be a picture alone.
pub(super) fn restore_artwork(
    layout: &mut Option<Arc<IconLayout>>,
    image: &mut Option<Arc<str>>,
    standalone: bool,
) {
    fn canvas(layout: &mut IconLayout, image: &mut Option<Arc<str>>) {
        if !layout.needs_image() {
            *image = None;
        } else if !image.as_deref().is_some_and(valid_icon_image) {
            *image = None;
            // Keep the positions, stacking and conditions. A missing picture
            // must not leave an image-only design completely invisible.
            for item in layout.items.iter_mut().filter(|l| l.kind == "image") {
                item.kind = "icon".into();
                item.icon = None;
                item.tone = Some("foreground".into());
            }
        }
    }
    if let Some(layout) = layout {
        let design = Arc::make_mut(layout);
        canvas(design, image);
        for rule in &mut design.rules {
            canvas(Arc::make_mut(&mut rule.design), &mut rule.image);
        }
    } else if !standalone || !image.as_deref().is_none_or(valid_icon_image) {
        *image = None;
    }
}

// Legacy stock ring presets saved their colours and geometry, but had no
// outline selection. Upgrade only the automatic device symbol, never a
// manually positioned layer, custom artwork or an explicit classic choice.
fn restore_stock_outline(layout: &mut IconLayout) {
    if let [ring, mark] = layout.items.as_mut_slice()
        && (layout.width, layout.height) == (64, 64)
        && ring.kind == "ring"
        && ring.track_auto == Some(true)
        && ring.tone.as_deref() == Some("adaptive")
        && (ring.x, ring.y, ring.w, ring.h) == (0, 0, 64, 64)
        && mark.kind == "icon"
        && mark.icon.is_none()
        && !mark.pixel
        && mark.tone.as_deref() == Some("foreground")
        && mark.icon_fit.is_none()
        && mark.icon_weight.is_none()
        && (mark.x, mark.y, mark.w, mark.h) == (10, 10, 44, 44)
        && mark.rounded_icon.is_none()
    {
        mark.rounded_icon = Some(true);
    }
}

// Skip a broken or newer design on disk without losing the other channel,
// devices or monitor settings. Images are checked separately with their canvas.
fn load<'de, D: Deserializer<'de>>(de: D, dock: bool) -> Result<Option<Arc<IconLayout>>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(de)?;
    Ok(raw
        .and_then(|value| serde_json::from_value::<IconLayout>(value).ok())
        .filter(|layout| layout.valid_structure(dock) && layout.items.iter().any(visible))
        .map(|mut layout| {
            restore_stock_outline(&mut layout);
            for rule in &mut layout.rules {
                restore_stock_outline(Arc::make_mut(&mut rule.design));
            }
            Arc::new(layout)
        }))
}

pub(super) fn tray<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Arc<IconLayout>>, D::Error> {
    load(de, false)
}

pub(super) fn dock<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Arc<IconLayout>>, D::Error> {
    load(de, true)
}

#[cfg(test)]
mod tests {
    use super::{IconLayer, IconLayout, valid_icon_image};
    use crate::{
        Device, DeviceIcon,
        monitor::{self, Preference, Settings},
    };
    use serde_json::json;
    use std::sync::Arc;

    fn layout(width: u16, height: u16, kinds: &[&str]) -> IconLayout {
        let items = kinds
            .iter()
            .enumerate()
            .map(|(i, kind)| IconLayer {
                id: format!("layer-{i}"),
                kind: (*kind).into(),
                geometry: None,
                chart: None,
                gauge: None,
                x: 0,
                y: 0,
                w: width,
                h: height,
                color: "#CaB384".into(),
                tone: None,
                track: "#102030".into(),
                track_auto: None,
                track_opacity: None,
                font: "Microsoft YaHei UI".into(),
                fit_text: None,
                size: 16,
                bold: true,
                percent: false,
                align: "right".into(),
                radius: 6,
                opacity: 80,
                icon: Some(DeviceIcon::Headset),
                icon_fit: None,
                icon_weight: None,
                rounded_icon: None,
                pixel: false,
                text: "电量".into(),
                warning: true,
            })
            .collect();
        IconLayout {
            version: 1,
            rules: Vec::new(),
            width,
            height,
            items,
        }
    }

    #[test]
    fn old_stock_halo_uses_round_marks_without_overriding_custom_layers() {
        let mut old = layout(64, 64, &["ring", "icon"]);
        old.items[0].tone = Some("adaptive".into());
        old.items[0].track_auto = Some(true);
        old.items[0].size = 7;
        let mark = &mut old.items[1];
        mark.tone = Some("foreground".into());
        mark.icon = None;
        (mark.x, mark.y, mark.w, mark.h) = (10, 10, 44, 44);
        let restored = |design: &IconLayout| {
            serde_json::from_value::<Preference>(json!({"tray_layout":design}))
                .unwrap()
                .tray_layout
                .unwrap()
        };
        let new = restored(&old);
        assert_eq!(new.items[1].rounded_icon, Some(true));
        assert_eq!(new.items[0], old.items[0]);
        assert_eq!(restored(&new), new);
        for variant in 0..5 {
            let mut edited = old.clone();
            let mark = &mut edited.items[1];
            match variant {
                0 => mark.rounded_icon = Some(false),
                1 => mark.x = 11,
                2 => mark.icon = Some(DeviceIcon::Keyboard),
                3 => mark.pixel = true,
                _ => mark.icon_weight = Some(105),
            }
            assert_eq!(*restored(&edited), edited);
        }
    }

    #[test]
    fn battery_rules_require_distinct_conditions_and_usable_non_nested_artwork() {
        use super::{IconRule, battery_rules::Condition};
        let mut icon = layout(64, 64, &["bar"]);
        let low = IconRule {
            condition: Condition::Range { min: 0, max: 10 },
            design: Arc::new(layout(64, 64, &["image"])),
            image: None,
        };
        icon.rules.push(low);
        assert!(!icon.valid(false));
        icon.rules[0].image = Some("55aaffff".repeat(4096).into());
        assert!(icon.valid(false));
        let nested = icon.clone();
        icon.rules.push(icon.rules[0].clone());
        assert!(!icon.valid(false));
        icon.rules[1].condition = Condition::Charging;
        assert!(icon.valid(false));
        icon.rules[1].design = Arc::new(nested);
        assert!(!icon.valid(false));
    }

    #[test]
    fn gauges_validate_before_applying_and_round_trip_per_surface() {
        let style = super::GaugeStyle {
            vertical: true,
            reverse: true,
            start: 359,
            span: 320,
            segments: 13,
            gap: 35,
            markers: true,
        };
        for (w, h, dock) in [(64, 64, false), (124, 34, true)] {
            let mut layout = layout(w, h, &["bar", "ring", "reading"]);
            assert!(layout.valid(dock));
            layout.items[0].gauge = Some(style);
            layout.items[1].gauge = Some(super::GaugeStyle {
                markers: false,
                ..style
            });
            assert!(layout.valid(dock));
            let data = serde_json::to_value(&layout).unwrap();
            let restored: IconLayout = serde_json::from_value(data.clone()).unwrap();
            assert_eq!(restored, layout);
            layout.items[2].gauge = Some(style);
            assert!(!layout.valid_draft(dock));
            for (field, bad) in [
                ("gap", 71),
                ("start", 360),
                ("span", 14),
                ("span", 361),
                ("segments", 0),
                ("segments", 41),
            ] {
                let mut invalid = data.clone();
                invalid["items"][1]["gauge"][field] = bad.into();
                let wrong: IconLayout = serde_json::from_value(invalid).unwrap();
                assert!(!wrong.valid(dock), "{field}={bad}");
            }
        }
    }

    #[test]
    fn history_layouts_validate_windows_shapes_and_untrusted_paint() {
        let mut icon = layout(64, 64, &["history"]);
        assert!(!icon.valid(false));
        let chart = super::ChartStyle {
            hours: 24,
            mode: "step".into(),
            grid: true,
            dots: true,
            auto: false,
            width: 2,
            charging: "#3456af".into(),
        };
        icon.items[0].chart = Some(chart.clone());
        assert!(icon.valid(false));
        assert_eq!(
            serde_json::from_value::<IconLayout>(json!(icon)).unwrap(),
            icon
        );
        for patch in [
            json!({"hours":2}),
            json!({"hours":721}),
            json!({"mode":"custom"}),
            json!({"charging":"url(bad)"}),
            json!({"width":0}),
            json!({"width":17}),
        ] {
            let mut value = json!(chart);
            value
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            icon.items[0].chart = Some(serde_json::from_value(value).unwrap());
            assert!(!icon.valid_draft(false), "{patch}");
        }
    }

    #[test]
    fn stored_polygons_are_bounded_and_old_rectangles_remain_unchanged() {
        let mut icon = layout(64, 64, &["shape"]);
        let old = json!(icon);
        assert!(old["items"][0].get("geometry").is_none());
        assert_eq!(serde_json::from_value::<IconLayout>(old).unwrap(), icon);
        let good = super::Geometry {
            kind: "custom".into(),
            turn: 2,
            width: 4,
            stroke: "#224477".into(),
            hollow: true,
            vertices: Some(vec![[0, 0], [95, 4], [50, 96]]),
        };
        icon.items[0].geometry = Some(good.clone());
        assert!(icon.valid(false));
        assert_eq!(
            serde_json::from_value::<IconLayout>(json!(icon)).unwrap(),
            icon
        );
        for patch in [
            json!({"type":"path"}),
            json!({"stroke":"url(missing)"}),
            json!({"turn":4}),
            json!({"width":33}),
            json!({"width":0}),
            json!({"vertices":[[0,0],[0,101],[50,20]]}),
            json!({"vertices":[[1,1]]}),
            json!({"vertices":vec![[1,1];17]}),
        ] {
            let mut value = json!(good);
            value
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            icon.items[0].geometry = Some(serde_json::from_value(value).unwrap());
            assert!(!icon.valid_draft(false), "{patch}");
        }
        icon.items[0].kind = "bar".into();
        icon.items[0].geometry = Some(good);
        assert!(!icon.valid_draft(false));
    }

    #[test]
    fn settings_file_preserves_order_images_and_independent_device_channels() {
        let path = std::env::temp_dir().join(format!(
            "batteryhub-icons-{}-{}.json",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let mut settings = Settings::default();
        let a = settings.edit("mouse");
        a.tray_layout = Some(Arc::new(layout(64, 64, &["image", "ring", "reading"])));
        a.dock_layout = Some(Arc::new(layout(92, 32, &["image", "name", "bar"])));
        a.tray_image = Some("aaBBCCff".repeat(4096).into());
        a.dock_image = Some("11223380".repeat(4096).into());
        let b = settings.edit("keyboard");
        b.tray_layout = Some(Arc::new(layout(64, 64, &["icon"])));
        b.dock_layout = Some(Arc::new(layout(180, 42, &["shape", "text"])));
        assert!(settings.devices.values().all(Preference::valid_appearance));

        monitor::save(&path, &settings).unwrap();
        let mut loaded: Settings = monitor::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(json!(loaded), json!(settings));
        loaded.edit("mouse").tray_layout = None;
        loaded.edit("mouse").tray_image = None;
        assert_eq!(
            loaded.pref("mouse").dock_layout,
            settings.pref("mouse").dock_layout
        );
        assert_eq!(
            loaded.pref("mouse").dock_image,
            settings.pref("mouse").dock_image
        );
        assert_eq!(
            json!(loaded.pref("keyboard")),
            json!(settings.pref("keyboard"))
        );
    }

    #[test]
    fn copied_artwork_and_fonts_survive_restart_without_binding_other_channels() {
        use super::{IconRule, battery_rules::Condition};
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-copy-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let file = dir.join("settings.json");
        let mut template = layout(64, 64, &["image", "reading"]);
        let mut low = layout(64, 64, &["image", "reading"]);
        low.items[1].font = "Consolas".into();
        template.rules.push(IconRule {
            condition: Condition::Range { min: 0, max: 20 },
            design: Arc::new(low),
            image: Some("886699ff".repeat(4096).into()),
        });
        let mut original = Settings {
            device_tray_layout: Some(Arc::new(template)),
            device_tray_image: Some("55aaddff".repeat(4096).into()),
            ..Default::default()
        };
        let image = original.device_tray_image.clone();
        let design = original.device_tray_layout.clone();
        for key in ["mouse", "keyboard"] {
            let pref = original.edit(key);
            pref.tray_image = image.clone();
            pref.tray_layout = design.clone();
            pref.dock_layout = Some(Arc::new(layout(80, 34, &["image", "reading"])));
            pref.dock_image = Some("2244bbff".repeat(4096).into());
        }
        monitor::save(&file, &original).unwrap();
        let mut edited = Settings::read_from(&dir).unwrap();
        assert_eq!(json!(edited), json!(original));
        let target = edited.edit("keyboard");
        let rule = &mut Arc::make_mut(target.tray_layout.as_mut().unwrap()).rules[0];
        rule.image = Some("ee3355ff".repeat(4096).into());
        Arc::make_mut(&mut rule.design).items[1].font = "Arial".into();
        monitor::save(&file, &edited).unwrap();
        let loaded = Settings::read_from(&dir).unwrap();
        assert_eq!(json!(loaded), json!(edited));
        assert_eq!(loaded.device_tray_layout, original.device_tray_layout);
        assert_eq!(json!(loaded.pref("mouse")), json!(original.pref("mouse")));

        // A truncated base picture used to prevent *any* subsequent edit
        // to this device, including a sound or a different display surface.
        let mut broken = json!(loaded);
        broken["devices"]["keyboard"]["tray_image"] = json!("truncated");
        monitor::save(&file, &broken).unwrap();
        let recovered = Settings::read_from(&dir).unwrap();
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let keyboard = recovered.pref("keyboard");
        assert!(keyboard.valid_appearance());
        assert!(keyboard.tray_image.is_none());
        let restored = keyboard.tray_layout.unwrap();
        assert!(!restored.needs_image());
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.items[0].kind, "icon");
        let before = loaded.pref("keyboard");
        let tray = before.tray_layout.unwrap();
        assert_eq!(restored.items[1], tray.items[1]);
        assert_eq!(restored.rules, tray.rules);
        assert_eq!(keyboard.dock_layout, before.dock_layout);
        assert_eq!(keyboard.dock_image, before.dock_image);
        assert_eq!(
            json!(recovered.pref("mouse")),
            json!(original.pref("mouse"))
        );
    }

    #[test]
    fn only_stored_pictures_are_repaired_and_only_on_the_affected_canvas() {
        use super::{IconRule, battery_rules::Condition};
        let mut base = layout(64, 64, &["reading"]);
        let mut picture = layout(64, 64, &["image"]);
        picture.items[0].x = 11;
        picture.items[0].w = 40;
        let intact: Arc<str> = "44dd22ff".repeat(4096).into();
        for condition in [Condition::Charging, Condition::Sleep, Condition::Offline] {
            base.rules.push(IconRule {
                condition,
                design: Arc::new(picture.clone()),
                image: match condition {
                    Condition::Charging => Some("bad".into()),
                    Condition::Sleep => None,
                    _ => Some(intact.clone()),
                },
            });
        }
        let mut raw = json!(Settings::default());
        raw["single_tray_layout"] = json!(base);
        raw["devices"]["legacy"] = json!({"tray_image": intact});
        let mut settings: Settings = serde_json::from_value(raw).unwrap();
        assert!(settings.single_tray_layout.is_some());
        // Sending the same malformed design through the settings command
        // must fail validation instead of silently accepting partial edits.
        assert!(!settings.valid_tray_defaults());
        super::restore_artwork(
            &mut settings.single_tray_layout,
            &mut settings.single_tray_image,
            false,
        );
        assert!(settings.valid_tray_defaults());
        let fixed = settings.single_tray_layout.unwrap();
        assert_eq!(fixed.items, base.items);
        assert_eq!(fixed.rules.len(), 3);
        for r in &fixed.rules[..2] {
            let layer = &r.design.items[0];
            assert!(r.image.is_none() && layer.icon.is_none());
            assert_eq!(layer.kind, "icon");
            assert_eq!((layer.x, layer.w), (11, 40));
        }
        assert_eq!(fixed.rules[2], base.rules[2]);
        let legacy = settings.devices.get_mut("legacy").unwrap();
        super::restore_artwork(&mut legacy.tray_layout, &mut legacy.tray_image, true);
        assert_eq!(legacy.tray_image, Some(intact));
    }

    #[test]
    fn damaged_layout_is_discarded_without_resetting_other_preferences() {
        let tray = layout(64, 64, &["reading"]);
        let dock = layout(120, 32, &["name"]);
        let mut future = tray.clone();
        future.version = 2;
        let mut broken = json!(dock);
        broken["items"][0]["size"] = json!("large");
        let settings: Settings = serde_json::from_value(json!({
            "interval": 275,
            "devices": {
                "a": {"alias": "Desk", "tray_layout": future, "dock_layout": dock},
                "b": {"tray_layout": tray, "dock_layout": broken},
                "c": {"tray_layout": dock, "dock_layout": tray},
                "d": {"tray_layout": tray, "dock_layout": dock},
                "legacy": {"alias": "Old"}
            }
        }))
        .unwrap();
        assert_eq!(settings.interval, 275);
        assert_eq!(settings.pref("a").alias, "Desk");
        for key in ["a", "b", "c", "d", "legacy"] {
            let p = &settings.devices[key];
            assert_eq!(
                p.tray_layout.as_deref(),
                matches!(key, "b" | "d").then_some(&tray),
                "{key}"
            );
            assert_eq!(
                p.dock_layout.as_deref(),
                matches!(key, "a" | "d").then_some(&dock),
                "{key}"
            );
            assert!(p.valid_appearance());
        }
    }

    #[test]
    fn editing_either_layout_leaves_tray_membership_unchanged() {
        let mut settings = Settings::default();
        let mouse = Device {
            key: "mouse".into(),
            ..Default::default()
        };
        let board = Device {
            key: "keyboard".into(),
            ..Default::default()
        };
        let p = settings.edit(&mouse.key);
        p.display_icon = Some(DeviceIcon::Mouse);
        p.dock_layout = Some(Arc::new(layout(84, 32, &["name", "reading"])));
        assert!(settings.shares_tray_icon(&mouse));
        settings.edit(&mouse.key).tray_layout = Some(Arc::new(layout(64, 64, &["ring"])));
        assert!(settings.shares_tray_icon(&mouse));
        assert!(settings.shares_tray_icon(&board));
        settings.edit(&mouse.key).tray_layout = None;
        assert!(settings.shares_tray_icon(&mouse));
        settings.tray_mode = "device".into();
        assert!(!settings.shares_tray_icon(&mouse) && !settings.shares_tray_icon(&board));
    }

    #[test]
    fn draft_and_installed_layouts_have_distinct_visibility_rules() {
        let mut draft = layout(64, 64, &[]);
        assert!(draft.valid_draft(false) && !draft.valid(false));
        draft = layout(64, 64, &["shape", "text"]);
        draft.items[0].opacity = 0;
        draft.items[1].text = "  ".into();
        assert!(draft.valid_draft(false) && !draft.valid(false));
        draft.items[1].text = "A".into();
        assert!(draft.valid(false));
        let mut full = layout(64, 64, &["icon"; 24]);
        assert!(full.valid(false));
        full.items[1].id = full.items[0].id.clone();
        assert!(!full.valid_draft(false));
        assert!(!layout(64, 64, &["icon"; 25]).valid_draft(false));
    }

    #[test]
    fn device_dimensions_and_layer_edges_are_checked_without_wrapping() {
        for (w, h) in [(24, 20), (320, 48)] {
            assert!(layout(w, h, &["shape"]).valid(true));
        }
        for (w, h) in [(23, 20), (24, 19), (321, 48), (320, 49), (64, 64)] {
            assert!(!layout(w, h, &["shape"]).valid_draft(true));
        }
        assert!(!layout(63, 64, &["shape"]).valid_draft(false));
        assert!(!layout(64, 65, &["shape"]).valid_draft(false));
        let mut edge = layout(64, 64, &["shape"]);
        let last = &mut edge.items[0];
        last.x = 63;
        last.y = 63;
        last.w = 1;
        last.h = 1;
        last.size = 128;
        last.radius = 160;
        last.opacity = 100;
        last.id = "x".repeat(64);
        last.font = "界".repeat(31);
        last.text = "字".repeat(64);
        assert!(edge.valid(false));
        for (field, invalid) in [
            ("x", json!(64)),
            ("y", json!(64)),
            ("w", json!(0)),
            ("h", json!(0)),
            ("w", json!(u16::MAX)),
            ("h", json!(u16::MAX)),
            ("size", json!(0)),
            ("size", json!(129)),
            ("radius", json!(161)),
            ("opacity", json!(101)),
            ("id", json!("")),
            ("id", json!("x".repeat(65))),
            ("kind", json!("svg")),
            ("align", json!("start")),
            ("color", json!("aabbcc")),
            ("track", json!("#gg0000")),
            ("font", json!("  ")),
            ("font", json!("A\0B")),
            ("font", json!("🖱".repeat(16))),
            ("text", json!("A\nB")),
            ("text", json!("字".repeat(65))),
        ] {
            let mut bad = json!(edge);
            bad["items"][0][field] = invalid;
            let layout: IconLayout = serde_json::from_value(bad).unwrap();
            assert!(!layout.valid_draft(false), "{field}");
        }
    }

    #[test]
    fn color_and_track_overrides_are_optional_and_specific_to_the_layer() {
        let mut design = layout(64, 64, &["icon", "bar", "image"]);
        let old = json!(design);
        for key in ["tone", "trackAuto", "trackOpacity", "iconFit"] {
            assert!(old["items"][0].get(key).is_none());
        }
        design.items[0].icon_fit = Some("wide".into());
        design.items[0].tone = Some("foreground".into());
        design.items[1].track_auto = Some(true);
        design.items[1].track_opacity = Some(0);
        design.items[1].tone = Some("adaptive".into());
        let stored = json!(design);
        assert!(design.valid(false));
        assert_eq!(
            serde_json::from_value::<IconLayout>(stored.clone()).unwrap(),
            design
        );
        for (idx, field, value) in [
            (0, "tone", json!("unknown")),
            (0, "iconFit", json!("raw")),
            (0, "iconWeight", json!(69)),
            (1, "iconWeight", json!(100)),
            (1, "roundedIcon", json!(true)),
            (0, "trackAuto", json!(true)),
            (1, "iconFit", json!("wide")),
            (1, "trackOpacity", json!(101)),
            (2, "tone", json!("contrast")),
        ] {
            let mut bad = stored.clone();
            bad["items"][idx][field] = value;
            let draft: IconLayout = serde_json::from_value(bad).unwrap();
            assert!(!draft.valid_draft(false), "{field}");
        }
    }

    #[test]
    fn image_layers_require_visible_rgba_data_on_the_same_channel() {
        let pixels = "aBcDeF00".repeat(4095) + "01234501";
        assert!(valid_icon_image(&pixels));
        for bad in [
            "ffffffff".repeat(4095),
            "ffeedd00".repeat(4096),
            "abcdegff".repeat(4096),
            format!("#{pixels}"),
        ] {
            assert!(!valid_icon_image(&bad));
        }
        let mut pref = Preference {
            tray_layout: Some(Arc::new(layout(64, 64, &["shape", "image"]))),
            dock_image: Some(pixels.into()),
            ..Default::default()
        };
        assert!(!pref.valid_appearance());
        pref.tray_image = pref.dock_image.take();
        assert!(pref.valid_appearance());
        pref.dock_layout = Some(Arc::new(layout(96, 32, &["image"])));
        assert!(!pref.valid_appearance());
        pref.dock_image = pref.tray_image.clone();
        assert!(pref.valid_appearance());
    }
}
