//! Capture a device's presentation data without doing any drawing under the
//! monitor lock. Native taskbar and notification icons share the same rules.
use super::{Severity, canvas::Composition, icons::symbol};
use batteryhub::{
    Device, DeviceIcon, localize,
    monitor::{IconLayout, Settings, battery_rules, hardware_warning, valid_icon_image},
};
use std::sync::Arc;

pub(super) fn single_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(96).collect()
}

pub(super) fn labeled_level(d: &Device, s: &Settings) -> String {
    if d.level.is_empty() {
        return d.display_level();
    }
    match &s.language {
        Some(locale) => d.localized_level(locale),
        None => d.localized_level(&localize::system()),
    }
}

pub(super) fn reading(d: &Device, s: &Settings) -> String {
    let d = d.presentation();
    if !d.connected && !d.radio_silent {
        return "×".into();
    }
    if !d.live() && !d.holding() {
        return "—".into();
    }
    let text = labeled_level(d, s);
    // The preset dock draws its own charge indicator. The editor receives
    // just the reading, including the approximation marker for held values.
    single_line(text.trim_start_matches("⚡ ").trim_start_matches("✓ "))
}

/// Show a dated observation while the gauge sleeps and while a returning
/// input device waits for a gauge. Only an actual sleep report earns the moon.
pub(super) fn taskbar_cache_signal(d: &Device) -> Option<super::icons::Signal> {
    use super::icons::Signal;
    let d = d.presentation();
    // A retained presentation already supplies the original gauge. Only
    // fall back to a dated value for sleep, idle or the gap after Raw Input.
    // Never replace a fresh component or charge.
    let awaiting_gauge =
        d.input_id.is_some() && !d.charging && !d.cached_property && d.batteries.is_empty();
    (d.connected
        && (d.asleep || awaiting_gauge)
        && !d.holding()
        && !d.receiver_only
        && (!d.poll_deferred || d.idle_retained())
        && !d.inventory_incomplete
        && d.pending_until.is_none()
        && d.level != "Charging"
        && (0..=100).contains(&d.percent)
        && d.cached_at
            .is_some_and(|at| at > 0 && at <= chrono::Utc::now().timestamp()))
    .then_some(if d.sleeping_for_display() {
        Signal::Sleeping
    } else {
        Signal::Held
    })
}

impl Composition {
    pub(crate) fn draft(
        layout: Arc<IconLayout>,
        image: Option<Arc<str>>,
        icon: DeviceIcon,
        name: &str,
    ) -> Self {
        Self {
            layout,
            image,
            icon,
            name: single_line(name),
            reading: "—".into(),
            available: false,
            signal: super::icons::Signal::Normal,
            pct: None,
            severity: Severity::Normal,
            charts: Default::default(),
        }
    }

    pub(crate) fn use_device(&mut self, d: &Device, s: &Settings) {
        self.use_device_at_levels(d, s, s.display_levels(&d.key));
    }

    pub(crate) fn use_taskbar_cache(&mut self, d: &Device, s: &Settings) {
        if let Some(signal) = taskbar_cache_signal(d) {
            self.reading = single_line(&labeled_level(d, s));
            self.pct = d.level.is_empty().then_some(d.percent as u8);
            self.signal = signal;
            // Leave available=false and severity neutral for historical data.
        }
    }

    pub(crate) fn use_device_at_levels(&mut self, d: &Device, s: &Settings, levels: [i32; 3]) {
        let d = d.presentation();
        self.available = d.live() || d.holding();
        self.signal = super::icons::Signal::of(d);
        self.reading = reading(d, s);
        // A named level can be a current, meaningful reading but its sort
        // weight is never a measurable percentage for bars or numbers.
        self.pct = (self.available && d.level.is_empty()).then_some(d.percent as u8);
        self.severity = if self.available {
            Severity::measured(&d.level, d.percent, levels, hardware_warning(d))
        } else {
            Severity::Normal
        };
    }

    pub(crate) fn load_charts(&mut self, m: &batteryhub::monitor::Monitor, key: &str) {
        self.charts.clear();
        for chart in self
            .layout
            .items
            .iter()
            .filter(|l| l.opacity > 0)
            .filter_map(|l| l.chart.as_ref())
        {
            self.charts
                .entry(chart.hours)
                .or_insert_with(|| m.chart(key, chart.hours));
        }
    }

    pub(super) fn from_group(d: &Device, s: &Settings) -> Option<Self> {
        Self::compose(
            d,
            s,
            false,
            &s.single_tray_layout,
            &s.single_tray_image,
            None,
        )
    }

    pub(super) fn from_device(d: &Device, s: &Settings, dock: bool) -> Option<Self> {
        if !dock && s.devices.get(&d.key).is_none_or(|p| !p.has_tray_design()) {
            return Self::compose(
                d,
                s,
                false,
                &s.device_tray_layout,
                &s.device_tray_image,
                None,
            );
        }
        let pref = s.devices.get(&d.key)?;
        let (layout, artwork, icon) = if dock {
            (&pref.dock_layout, &pref.dock_image, pref.dock_icon)
        } else {
            (&pref.tray_layout, &pref.tray_image, pref.tray_icon)
        };
        Self::compose(d, s, dock, layout, artwork, icon)
    }

    fn compose(
        d: &Device,
        s: &Settings,
        dock: bool,
        layout: &Option<Arc<IconLayout>>,
        artwork: &Option<Arc<str>>,
        icon: Option<DeviceIcon>,
    ) -> Option<Self> {
        let layout = layout.as_ref().filter(|layout| layout.valid(dock))?;
        let (layout, artwork) = battery_rules::select(d, &layout.rules, |r| r.condition)
            .map_or((layout, artwork), |r| (&r.design, &r.image));
        let image = if layout.needs_image() {
            Some(
                artwork
                    .as_ref()
                    .filter(|raw| valid_icon_image(raw))?
                    .clone(),
            )
        } else {
            None
        };
        let icon = icon
            .or_else(|| s.devices.get(&d.key).and_then(|p| p.display_icon))
            .or(d.icon)
            .unwrap_or_else(|| symbol(&d.kind));
        let mut composition = Self::draft(layout.clone(), image, icon, s.name(d));
        composition.use_device(d, s);
        if dock {
            composition.use_taskbar_cache(d, s);
        }
        Some(composition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_tray::dock::example_layout;
    use batteryhub::DeviceIcon;

    #[test]
    fn designs_use_channel_specific_art_and_fall_back_on_invalid_settings() {
        let d = &batteryhub::demo()[0];
        let mut s = Settings::default();
        let pref = s.edit(&d.key);
        pref.alias = "Desk\nmouse".into();
        pref.display_icon = Some(DeviceIcon::Keyboard);
        pref.tray_icon = Some(DeviceIcon::Microphone);
        pref.tray_layout = Some(example_layout(64, 64, "image"));
        pref.dock_layout = Some(example_layout(86, 30, "icon"));
        pref.dock_image = Some("0055ddff".repeat(4096).into());
        assert!(Composition::from_device(d, &s, false).is_none());
        let dock = Composition::from_device(d, &s, true).unwrap();
        assert!(dock.image.is_none());
        assert_eq!(dock.icon, DeviceIcon::Keyboard);
        assert_eq!(dock.name, "Deskmouse");
        s.edit(&d.key).tray_image = Some("not an image".into());
        assert!(Composition::from_device(d, &s, false).is_none());
        let source: std::sync::Arc<str> = "33ff99ff".repeat(4096).into();
        s.edit(&d.key).tray_image = Some(source.clone());
        let tray = Composition::from_device(d, &s, false).unwrap();
        assert_eq!(tray.image, Some(source));
        assert_eq!(tray.icon, DeviceIcon::Microphone);
        s.edit(&d.key).dock_layout = Some(example_layout(64, 64, "image"));
        assert!(Composition::from_device(d, &s, true).is_none());
    }

    #[test]
    fn battery_rules_swap_artwork_across_all_icon_surfaces_and_restore_defaults() {
        use batteryhub::monitor::{IconRule, battery_rules::Condition};
        let mut s = Settings::default();
        let mut d = Device {
            key: "device-a".into(),
            connected: true,
            percent: 10,
            ..Default::default()
        };
        let artwork: Arc<str> = "ff2222ff".repeat(4096).into();
        let design = |dock| {
            let mut layout = if dock {
                example_layout(84, 28, "bar")
            } else {
                example_layout(64, 64, "bar")
            };
            Arc::make_mut(&mut layout).rules = vec![
                IconRule {
                    condition: Condition::Range { min: 0, max: 10 },
                    design: if dock {
                        example_layout(130, 34, "image")
                    } else {
                        example_layout(64, 64, "image")
                    },
                    image: Some(artwork.clone()),
                },
                IconRule {
                    condition: Condition::Charging,
                    design: if dock {
                        example_layout(120, 24, "reading")
                    } else {
                        example_layout(64, 64, "reading")
                    },
                    image: None,
                },
            ];
            layout
        };
        s.single_tray_layout = Some(design(false));
        s.device_tray_layout = Some(design(false));
        s.edit(&d.key).dock_layout = Some(design(true));
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        let all = |d: &Device, s: &Settings| {
            [
                Composition::from_group(d, s).unwrap(),
                Composition::from_device(d, s, false).unwrap(),
                Composition::from_device(d, s, true).unwrap(),
            ]
        };
        let low = all(&d, &s);
        assert_eq!(low[2].layout.width, 130);
        assert!(low.iter().all(|c| c.image.as_ref() == Some(&artwork)));
        d.charging = true;
        let charging = all(&d, &s);
        let skipped = Device {
            charging: false,
            poll_deferred: true,
            cached_at: Some(100),
            retained_display: Some(Arc::new(d.clone())),
            ..d.clone()
        };
        assert_eq!(all(&skipped, &s), charging);
        assert_eq!(reading(&skipped, &s), "10%");
        assert!(!skipped.live() && !skipped.charging);
        assert!(
            charging
                .iter()
                .all(|c| c.image.is_none() && c.layout.items[0].kind == "reading")
        );
        d.charging = false;
        d.percent = 11;
        assert!(
            all(&d, &s)
                .iter()
                .all(|c| c.image.is_none() && c.layout.items[0].kind == "bar")
        );
        d.percent = 0;
        s.edit(&d.key).tray_layout = Some(example_layout(64, 64, "icon"));
        let independent = all(&d, &s);
        assert_eq!(independent[1].layout.items[0].kind, "icon");
        assert_eq!(independent[0].layout.items[0].kind, "image");
        assert_eq!(independent[2].layout.items[0].kind, "image");
    }

    #[test]
    fn named_offline_and_stale_readings_never_become_fake_percentages() {
        let mut d = batteryhub::demo().remove(0);
        let mut s = Settings {
            language: Some("zh-CN".into()),
            ..Default::default()
        };
        let p = s.edit(&d.key);
        p.tray_layout = Some(example_layout(64, 64, "reading"));
        p.dock_layout = Some(example_layout(88, 32, "reading"));
        p.levels = Some([60, 45, 20]);
        let check = |d: &Device, text: &str, pct: Option<u8>, severity: Severity| {
            for dock in [false, true] {
                let c = Composition::from_device(d, &s, dock).unwrap();
                assert_eq!(c.reading, text);
                assert_eq!(c.available, !matches!(text, "×" | "—"));
                assert_eq!(c.pct, pct);
                assert_eq!(c.severity, severity);
            }
        };
        d.percent = 42;
        check(&d, "42%", Some(42), Severity::Critical);
        d.level = "Medium".into();
        check(&d, "电量适中", None, Severity::Normal);
        d.level = "Low".into();
        check(&d, "电量低", None, Severity::Low);
        d.level.clear();
        d.cached_at = Some(10);
        d.sleep_hold_until = Some(40);
        check(&d, "~42%", Some(42), Severity::Critical);
        d.sleep_hold_until = None;
        check(&d, "—", None, Severity::Normal);
        d.connected = false;
        check(&d, "×", None, Severity::Normal);
    }
}
