//! Read-only desktop battery view. The tray, taskbar and this surface all
//! use the same monitored samples; none of the island's interactions poll HID.
mod events;
use events::Observations;
pub(crate) use events::{LinkHistory, Pulse};
mod layout;
mod paint;
mod presentation;

use super::{composition::single_line, dock::GamePalette, icons};
use batteryhub::{
    Device, DeviceIcon,
    alerts::{Severity, part_reading},
    localize::{component_name, translate},
    monitor::{BatteryIsland, Monitor, Settings},
};
pub(crate) use layout::{Geometry, Hit, Placement};
pub(crate) use paint::Artwork;
use std::cmp::Reverse;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    key: String,
    name: String,
    icon: DeviceIcon,
    value: String,
    subtitle: String,
    parts: bool,
    live: bool,
    connected: bool,
    charging: bool,
    // Only exact percentage readings can draw a proportional arc.
    gauge: Option<u8>,
    severity: Severity,
    muted: bool,
}

fn value(locale: &str, d: &Device) -> String {
    if d.level.is_empty() {
        return format!("{}%", d.percent);
    }
    let shown = d.localized_level(locale);
    single_line(shown.trim_start_matches("⚡ ").trim_start_matches("✓ "))
}

fn status(locale: &str, d: &Device, live: bool, valid: bool) -> String {
    let offline = translate(locale, "未连接", "Offline");
    let asleep = translate(locale, "休眠", "Asleep");
    let previous = translate(locale, "上次电量", "Last known");
    if !live {
        let state = if d.radio_silent && !d.connected {
            translate(locale, "等待设备连接", "Waiting for device")
        } else if !d.connected {
            offline
        } else if d.sleeping_for_display() {
            asleep
        } else if valid {
            return previous.into();
        } else {
            return translate(locale, "等待读数", "Waiting for a battery reading").into();
        };
        return if valid {
            format!("{state} · {previous}")
        } else {
            state.into()
        };
    }
    if !d.batteries.is_empty() {
        // A long receiver list can start with several unused slots. Make
        // room for reporting cells first without reordering short lists.
        let overflow = d.batteries.len() > 3;
        let cells = d.batteries.iter();
        let mut parts = cells
            .clone()
            .filter(|cell| !overflow || cell.reporting())
            .chain(cells.filter(|cell| overflow && !cell.reporting()))
            .take(3)
            .map(|part| {
                let label = component_name(locale, &d.kind, &part.name);
                let reading = if part.reporting() {
                    if part.level.is_empty() {
                        format!(
                            "{}%{}",
                            part.percent,
                            if part.charging && !part.full {
                                "↑"
                            } else {
                                ""
                            }
                        )
                    } else {
                        value(locale, &part_reading(d, part))
                    }
                } else if part.status == "sleeping" {
                    asleep.to_owned()
                } else if part.status == "error" {
                    translate(locale, "设备异常", "Device error").to_owned()
                } else if part.status == "unknown" {
                    translate(locale, "未知", "Unknown").to_owned()
                } else if !part.online || part.status == "offline" {
                    translate(locale, "离线", "Offline").to_owned()
                } else if part.full {
                    translate(locale, "已充满", "Fully charged").to_owned()
                } else if part.inferred_full {
                    translate(locale, "可能已充满", "Likely fully charged").to_owned()
                } else if part.charging {
                    translate(locale, "充电中", "Charging").to_owned()
                } else {
                    translate(locale, "暂无读数", "No readings").to_owned()
                };
                format!("{} {reading}", single_line(label))
            })
            .collect::<Vec<_>>();
        if d.batteries.len() > parts.len() {
            parts.push(format!("+{}", d.batteries.len() - parts.len()));
        }
        return single_line(&parts.join("   "));
    }
    if d.reported_full() == Some(true) {
        translate(locale, "已充满", "Fully charged")
    } else if d.inferred_full {
        translate(locale, "可能已充满", "Likely fully charged")
    } else if d.charging || d.level == "Charging" {
        translate(locale, "充电中", "Charging")
    } else {
        translate(locale, "已连接", "Connected")
    }
    .to_owned()
}

impl Row {
    // Single-line layouts don't have a separate status field. A cable
    // signal can be shown here without exposing a retained percentage.
    fn compact_value(&self) -> &str {
        if self.charging && self.value.is_empty() {
            &self.subtitle
        } else {
            &self.value
        }
    }

    fn matches_condition(&self, mode: &str) -> bool {
        self.live
            && match mode {
                "charging" => self.charging,
                "low" => self.severity != Severity::Normal,
                _ => false,
            }
    }

    // A headset may report the lower discharging bud while the other one
    // charges. Use the actual matching part, not a parent percentage paired
    // with a charging flag from another battery.
    fn for_island(d: &Device, settings: &Settings, locale: &str, mode: &str) -> (Self, i32) {
        if matches!(mode, "low" | "charging") && !d.batteries.is_empty() {
            let levels = settings.display_levels(&d.key);
            let selected = d
                .current_batteries()
                .filter_map(|reading| {
                    let (_, part) = reading.component?;
                    let severity = reading.low_severity(levels);
                    let matches = if mode == "charging" {
                        reading.charging && !part.full && !part.inferred_full
                    } else {
                        severity != Severity::Normal
                    };
                    matches.then_some((severity, part))
                })
                // The numeric weight of a named level may be lower than a
                // different cell's emergency percentage. Rank urgency first.
                .min_by_key(|(severity, part)| (std::cmp::Reverse(*severity), part.percent));
            if let Some((_, part)) = selected {
                let mut part_value = part_reading(d, part);
                part_value.icon = d.icon;
                return (Self::capture(&part_value, settings, locale), part.percent);
            }
            // No cell matches. Keep the aggregate visible in the expanded
            // list, but do not reapply a threshold to the receiver's minimum
            // or pair its charging bit with a different cell.
            let mut row = Self::capture(d, settings, locale);
            if mode == "low" {
                row.severity = Severity::Normal;
            } else {
                row.charging = false;
            }
            return (row, d.percent);
        }
        (Self::capture(d, settings, locale), d.percent)
    }

    fn capture(d: &Device, settings: &Settings, locale: &str) -> Self {
        let charge_only = d.fresh_charge_only();
        let live = d.live() || charge_only;
        let valid = !charge_only && (0..=100).contains(&d.percent);
        let reported = d.current_battery_report();
        // The aggregate policy may omit the only active component. Show
        // it by name in details without inventing a primary gauge.
        let parts = (live || reported) && !d.batteries.is_empty();
        let charging = charge_only
            || (live
                && reported
                && d.reported_full() != Some(true)
                && !d.inferred_full
                && (d.charging || d.level == "Charging"));
        let value = if !valid {
            String::new()
        } else if !live && !d.level.is_empty() {
            // Format a remembered qualitative level, never its sort weight and
            // never a stale charge flag or component list.
            value(
                locale,
                &Device {
                    level: d.level.clone(),
                    percent: d.percent,
                    ..Default::default()
                },
            )
        } else {
            value(locale, d)
        };
        let severity = if live && !charging && d.reported_full() != Some(true) {
            d.low_severity(settings.display_levels(&d.key))
        } else {
            Severity::Normal
        };
        Self {
            key: d.key.clone(),
            name: single_line(settings.name(d)),
            icon: settings
                .devices
                .get(&d.key)
                .and_then(|p| p.display_icon)
                .or(d.icon)
                .unwrap_or_else(|| icons::symbol(&d.kind)),
            value,
            subtitle: status(locale, d, live || parts, valid),
            parts,
            live,
            connected: d.connected,
            charging,
            gauge: (live && valid && d.level.is_empty()).then_some(d.percent as u8),
            severity,
            muted: settings
                .devices
                .get(&d.key)
                .is_some_and(|p| p.levels == Some([0; 3])),
        }
    }
}

// No image resources or platform handles are kept under the monitor lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Content {
    pub config: BatteryIsland,
    pub welcome: bool,
    pub motion: String,
    theme: (Option<bool>, String, String),
    empty: String,
    unavailable: String,
    locale: String,
    observations: Observations,
    full_alerts: bool,
    condition_met: bool,
    featured: Option<usize>,
    rows: Vec<Row>,
}

impl Content {
    pub(crate) fn capture(m: &Monitor, locale: &str) -> Self {
        Self::capture_for(m, locale, &m.settings.island)
    }

    fn capture_for(m: &Monitor, locale: &str, config: &BatteryIsland) -> Self {
        let settings = &m.settings;
        let selected = config.devices.as_ref().map(|keys| {
            keys.iter()
                .map(String::as_str)
                .collect::<std::collections::HashSet<_>>()
        });
        let mut best = None;
        let mut condition_met = false;
        let mut featured = None;
        let mut rows = Vec::new();
        let mut observations = Observations::default();
        for d in m
            .visible()
            .filter(|d| selected.as_ref().is_none_or(|v| v.contains(d.key.as_str())))
        {
            // Visibility in the expanded list must not suppress the transition.
            observations.capture(d, settings, locale);
            if !d.connected && !config.show_offline {
                continue;
            }
            // A skipped query keeps the previous row and focus. Only actual
            // reports can open a conditional island or produce transitions.
            let (row, percent) =
                Row::for_island(d.presentation(), settings, locale, &config.visibility);
            if row.live {
                let matches = !d.poll_deferred && row.matches_condition(&config.visibility);
                condition_met |= matches;
                let score = (
                    !matches,
                    config.focus.as_ref() != Some(&d.key),
                    // A charging status alone has no rank as a percentage.
                    if row.value.is_empty() {
                        i32::MAX
                    } else {
                        percent
                    },
                    Reverse(row.severity),
                );
                if best.is_none_or(|old| score < old) {
                    best = Some(score);
                    featured = Some(d.key.as_str());
                }
            }
            rows.push(row);
        }
        rows.sort_by_key(|r| (!r.live, !r.connected));
        let featured = featured.and_then(|key| rows.iter().position(|r| r.key == key));
        Self {
            config: config.clone(),
            welcome: false,
            motion: settings.motion.clone(),
            theme: (
                settings.dark,
                settings.theme_light.clone(),
                settings.theme_dark.clone(),
            ),
            empty: translate(locale, "暂无设备", "No devices").into(),
            unavailable: translate(locale, "暂无读数", "No readings").into(),
            locale: locale.into(),
            observations,
            full_alerts: settings.full,
            condition_met,
            featured,
            rows,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// An optional pulse or shortcut can still be shown when the compact
    /// surface is hidden. No timer is needed to wait for the next reading.
    pub(crate) fn transient(&self) -> bool {
        let mode = self.config.visibility.as_str();
        match mode {
            "events" => true,
            "low" | "charging" => !self.condition_met,
            _ => false,
        }
    }

    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.rows.iter().any(|row| row.key == key)
    }

    pub(crate) fn same_compact(&self, next: &Self) -> bool {
        self.welcome == next.welcome
            && (!self.welcome || self.locale == next.locale)
            && self.theme == next.theme
            && self.config.appearance == next.config.appearance
            && self.empty == next.empty
            && self.unavailable == next.unavailable
            && self.rows.is_empty() == next.rows.is_empty()
            && self.featured.and_then(|i| self.rows.get(i))
                == next.featured.and_then(|i| next.rows.get(i))
    }

    fn palette(&self) -> GamePalette {
        match self.config.appearance.as_str() {
            "light" => GamePalette::desktop(Some(false), "snow", "onyx"),
            "dark" => GamePalette {
                paper: [0, 0, 0],
                ink: [250, 250, 252],
                accent: [74, 231, 133],
                light: false,
            },
            _ => GamePalette::desktop(self.theme.0, &self.theme.1, &self.theme.2),
        }
    }
}

#[cfg(test)]
mod tests;
