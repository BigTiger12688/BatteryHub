//! Notification rules adapted from BatteryHub's `alert_rules.h`.
//! Keep latches in memory, independently of whether history is enabled.

use crate::localize::translate;
use crate::{Component, Device};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Low,
    Critical,
    Emergency,
    Full,
    LikelyFull,
    ChargeLimit,
    Today,
}

impl Alert {
    pub fn priority(self) -> u8 {
        match self {
            Self::Emergency => 0,
            Self::Critical => 1,
            Self::Low => 2,
            Self::Full | Self::LikelyFull => 3,
            Self::ChargeLimit => 4,
            Self::Today => 5,
        }
    }

    /// Translate fixed status labels only. The user's alias and hardware name
    /// are data and must never be interpreted as language-pack keys.
    pub fn notification(self, locale: &str, name: &str, device: &Device) -> (&'static str, String) {
        let title = match self {
            Self::Low if device.low_signal => {
                translate(locale, "硬件低电信号", "Hardware low signal")
            }
            Self::Low => translate(locale, "电量偏低", "Low battery"),
            Self::Critical => translate(locale, "电量不足", "Battery critical"),
            Self::Emergency => translate(locale, "即将耗尽", "Almost empty"),
            Self::Today => translate(
                locale,
                "预计续航不足 8 小时",
                "Less than 8 hours of battery life remaining",
            ),
            Self::LikelyFull => translate(locale, "可能已充满", "Likely fully charged"),
            Self::Full => translate(locale, "已充满", "Fully charged"),
            Self::ChargeLimit => translate(locale, "已达到充电目标", "Charge target reached"),
        };
        let value = self.reading(locale, device);
        (title, format!("{name} · {value}"))
    }

    pub fn reading(self, locale: &str, device: &Device) -> String {
        device.localized_level(locale)
    }
}

pub const DEFAULT_LEVELS: [i32; 3] = [20, 10, 5];

pub fn validate_levels([a, b, c]: [i32; 3]) -> Result<(), &'static str> {
    if 100 >= a && a > b && b > c && c >= 1 {
        Ok(())
    } else {
        Err("三级电量必须在 1% 至 100% 之间，且一级大于二级、二级大于三级")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    #[default]
    Normal,
    Low,
    Critical,
    Emergency,
}

impl Component {
    /// A hardware low bit can stay asserted during charging or after a
    /// full signal. Preserve it on the reading without raising an alert.
    pub fn can_warn_low(&self) -> bool {
        self.reporting()
            && !self.charging
            && self.level != "Charging"
            && !self.full
            && !self.inferred_full
    }
}

/// A real battery in the current report, with its own charge and low flags.
/// The index addresses the matching component in the same snapshot. Never
/// combine a receiver's summary percentage with a different cell's state.
#[derive(Clone, Copy)]
pub struct BatteryReading<'a> {
    pub component: Option<(usize, &'a Component)>,
    pub level: &'a str,
    pub percent: i32,
    pub charging: bool,
    pub hardware_low: bool,
    can_warn: bool,
}

impl BatteryReading<'_> {
    pub fn low_severity(&self, levels: [i32; 3]) -> Severity {
        if self.can_warn {
            Severity::measured(self.level, self.percent, levels, self.hardware_low)
        } else {
            Severity::Normal
        }
    }
}

impl Device {
    /// Share freshness and component selection between alerts, the island,
    /// the game preflight list and session summaries. No aggregate row is
    /// synthesized when a receiver publishes several independent cells.
    pub fn current_batteries(&self) -> impl Iterator<Item = BatteryReading<'_>> {
        let current = self.current_battery_report();
        let charging = self.charging || self.level == "Charging";
        let can_warn = !charging && !self.full && !self.inferred_full;
        (current && self.batteries.is_empty())
            .then_some(BatteryReading {
                component: None,
                level: &self.level,
                percent: self.percent,
                charging,
                hardware_low: can_warn && self.low_signal,
                can_warn,
            })
            .into_iter()
            .chain(
                self.batteries
                    .iter()
                    .enumerate()
                    .filter(move |(_, c)| current && c.reporting())
                    .map(|(i, c)| {
                        let can_warn = c.can_warn_low();
                        BatteryReading {
                            component: Some((i, c)),
                            level: &c.level,
                            percent: c.percent,
                            charging: c.charging || c.level == "Charging",
                            hardware_low: can_warn && c.low_signal,
                            can_warn,
                        }
                    }),
            )
    }

    /// Current severity, independent of each output's mute and selection.
    pub fn low_severity(&self, levels: [i32; 3]) -> Severity {
        self.current_batteries()
            .map(|reading| reading.low_severity(levels))
            .max()
            .unwrap_or_default()
    }
}

impl Severity {
    /// For a named state the device already made the low-battery decision.
    /// Its internal sorting weight must not override that decision.
    pub fn reading(level: &str, percent: i32, thresholds: [i32; 3]) -> Self {
        match level {
            "Empty" => Self::Emergency,
            "Critical" => Self::Critical,
            "Low" => Self::Low,
            "Normal" | "Medium" | "High" | "Good" | "Full" | "Charging" => Self::Normal,
            _ => Self::at(percent, thresholds),
        }
    }

    /// A separate low bit sets a minimum severity, never a made-up percentage.
    pub fn measured(level: &str, percent: i32, thresholds: [i32; 3], low: bool) -> Self {
        let numeric = Self::reading(level, percent, thresholds);
        if low && (0..=100).contains(&percent) {
            numeric.max(Self::Low)
        } else {
            numeric
        }
    }

    /// Compare the most urgent limit first, including its exact boundary.
    pub fn at(percent: i32, [a, b, c]: [i32; 3]) -> Self {
        match percent {
            0..=100 if percent <= c => Self::Emergency,
            0..=100 if percent <= b => Self::Critical,
            0..=100 if percent <= a => Self::Low,
            _ => Self::Normal,
        }
    }
}

#[derive(Default)]
enum Completion {
    #[default]
    None,
    Unscaled,
    Percent(i32),
}

#[derive(Default)]
struct State {
    // A sorting weight for a state or bar gauge cannot establish a
    // percentage crossing, but is valid presence for a hardware full bit.
    previous: Option<(i32, bool)>,
    severity: Severity,
    completion: Completion,
    notified_limit: Option<i32>,
}

#[derive(Default)]
struct DeviceState {
    main: State,
    parts: BTreeMap<String, State>,
}

#[derive(Default)]
pub struct Alerts {
    states: BTreeMap<String, DeviceState>,
}

/// Select a single component for both threshold checks and the notification.
/// Keep the parent's key so aliases, settings and clicks still address it.
pub fn part_reading(device: &Device, cell: &Component) -> Device {
    Device {
        key: device.key.clone(),
        name: device.name.clone(),
        kind: device.kind.clone(),
        via: device.via.clone(),
        connected: device.connected && cell.reporting(),
        asleep: device.asleep,
        cached_at: device.cached_at,
        cached_property: device.cached_property,
        replayed: device.replayed,
        radio_silent: device.radio_silent,
        no_response: device.no_response,
        poll_deferred: device.poll_deferred,
        inventory_incomplete: device.inventory_incomplete,
        full: cell.full,
        full_signal: cell.full_signal,
        percent: cell.percent,
        level: cell.level.clone(),
        charging: cell.charging,
        low_signal: cell.low_signal,
        inferred_full: cell.inferred_full,
        batteries: vec![cell.clone()],
        ..Device::default()
    }
}

/// Some devices drop the charging flag as soon as they finish charging.
pub fn fully_charged(reading: &Device) -> bool {
    reading.live() && reading.reported_full() == Some(true)
}

impl Alerts {
    pub(crate) fn observe_power(&mut self, d: &Device) {
        if d.fresh_charge_only()
            && let Some(group) = self.states.get_mut(&d.key)
        {
            group.main.severity = Severity::Normal;
            group.main.previous = None;
        }
    }
    pub(crate) fn forget(&mut self, key: &str) {
        self.states.remove(key);
    }

    pub fn evaluate(
        &mut self,
        device: &Device,
        levels: [i32; 3],
        low_enabled: bool,
        full: bool,
        charge_limit: i32,
        hidden: bool,
    ) -> Option<Alert> {
        self.evaluate_notice(device, levels, low_enabled, full, charge_limit, hidden)
            .map(|(_, event)| event)
    }

    /// When several batteries cross a threshold in one poll, update every
    /// latch but send only the most urgent notification for the receiver.
    pub fn evaluate_notice(
        &mut self,
        device: &Device,
        levels: [i32; 3],
        low_enabled: bool,
        full: bool,
        charge_limit: i32,
        hidden: bool,
    ) -> Option<(Device, Alert)> {
        if device.key.is_empty()
            || device.replayed
            || device.poll_deferred
            || device.inventory_incomplete
        {
            return None;
        }
        self.observe_power(device);
        if !self.states.contains_key(&device.key) {
            // Restored offline rows have no transitions to remember. They
            // must not evict an active device's once-per-discharge latch.
            let has_reading = device.current_battery_report();
            if !has_reading {
                return None;
            }
            if self.states.len() >= 512 {
                self.states.pop_first();
            }
        }
        let group = self.states.entry(device.key.clone()).or_default();
        // Bluetooth reports can omit a sleeping bud. A later return must
        // neither manufacture a charge crossing nor re-arm a low warning.
        for (name, state) in &mut group.parts {
            if !device.batteries.iter().any(|cell| cell.name == *name) {
                state.previous = None;
            }
        }
        let check = |state: &mut State, reading: &Device| {
            state.evaluate(reading, levels, low_enabled, full, charge_limit, hidden)
        };
        if device.batteries.is_empty() {
            return check(&mut group.main, device).map(|event| (device.clone(), event));
        }
        group.main.previous = None;
        // Bound stale names after repeated custom profile edits.
        if group.parts.len() > 8 {
            group
                .parts
                .retain(|name, _| device.batteries.iter().any(|c| &c.name == name));
        }
        device
            .batteries
            .iter()
            .filter_map(|cell| {
                let part = part_reading(device, cell);
                let state = group.parts.entry(cell.name.clone()).or_default();
                check(state, &part).map(|event| (part, event))
            })
            .min_by_key(|(part, event)| (event.priority(), part.percent))
    }
}

impl State {
    fn evaluate(
        &mut self,
        device: &Device,
        levels: [i32; 3],
        low_enabled: bool,
        full: bool,
        charge_limit: i32,
        hidden: bool,
    ) -> Option<Alert> {
        let limit_enabled = device.level.is_empty() && (1..100).contains(&charge_limit);
        if !low_enabled {
            self.severity = Severity::Normal;
        }
        // A temporarily non-numeric gauge cannot establish a crossing or
        // prove a discharge. Only a changed setting invalidates the latch here.
        if self.notified_limit != Some(charge_limit) {
            self.notified_limit = None;
        }

        let level = device.percent;
        if !device.live() {
            // A missing reading cannot establish a charge crossing or re-arm a warning.
            self.previous = None;
            return None;
        }
        let previous = self.previous.replace((level, device.level.is_empty()));
        // Hidden readings still establish physical charge transitions.
        // Suppress their notices without replaying them when unhidden.
        let charged = fully_charged(device);
        if device.charging || device.level == "Charging" || charged || device.inferred_full {
            self.severity = Severity::Normal;
            if charged || device.inferred_full {
                // An explicit full signal can arrive after a long plateau at
                // the top bar or 100%. Stay quiet on startup and reconnection.
                let first = matches!(self.completion, Completion::None);
                let notify = !hidden && full && first && previous.is_some();
                if device.level.is_empty() {
                    self.completion = Completion::Percent(level);
                } else if first {
                    self.completion = Completion::Unscaled;
                }
                return notify.then_some(if charged {
                    Alert::Full
                } else {
                    Alert::LikelyFull
                });
            }
            // A device can discharge while disconnected and reconnect already
            // charging. Require an observed drop beyond top-off jitter.
            if device.level.is_empty()
                && matches!(self.completion, Completion::Percent(at) if level < at - 5)
            {
                self.completion = Completion::None;
            }
            if limit_enabled {
                if level < charge_limit - 5 {
                    self.notified_limit = None;
                }
                if self.notified_limit.is_none()
                    && level >= charge_limit
                    && previous.is_some_and(|(p, exact)| exact && p < charge_limit)
                {
                    self.notified_limit = Some(charge_limit);
                    return (!hidden).then_some(Alert::ChargeLimit);
                }
            }
            return None;
        }

        self.completion = Completion::None;
        self.notified_limit = None;
        let severity = device.low_severity(levels);
        // Estimates oscillate at the same thresholds as measured percentages.
        // A named hardware state can instead report recovery directly.
        let estimate = device.level.starts_with('~') && device.level.ends_with('%');
        let ordinal = !device.level.is_empty() && !estimate;
        if !low_enabled || (severity == Severity::Normal && (level > levels[0] + 10 || ordinal)) {
            self.severity = Severity::Normal;
            return None;
        }
        let alert = match severity {
            Severity::Normal => return None,
            Severity::Low => Alert::Low,
            Severity::Critical => Alert::Critical,
            Severity::Emergency => Alert::Emergency,
        };
        if !hidden && severity > self.severity {
            self.severity = severity;
            Some(alert)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(percent: i32, charging: bool) -> Device {
        Device {
            key: "mouse".into(),
            percent,
            charging,
            connected: true,
            ..Device::default()
        }
    }

    #[test]
    fn named_states_use_the_hardware_warning_not_the_sorting_weight() {
        let mut alerts = Alerts::default();
        let mut check = |label: &str, percent, charging, full| {
            let mut d = reading(percent, charging);
            d.batteries = vec![Component {
                name: "Headset".into(),
                percent,
                charging,
                full,
                level: label.into(),
                ..Default::default()
            }];
            alerts.evaluate_notice(&d, [7, 5, 2], true, true, 40, false)
        };
        assert!(check("Normal", 50, false, false).is_none());
        let (part, event) = check("Low", 15, false, false).unwrap();
        assert_eq!(event, Alert::Low);
        assert_eq!(part.level, "Low");
        assert_eq!(event.reading("zh-CN", &part), "电量低");
        assert!(check("Low", 15, false, false).is_none());
        assert_eq!(
            check("Critical", 5, false, false).unwrap().1,
            Alert::Critical
        );
        assert!(check("Normal", 50, false, false).is_none());
        assert_eq!(check("Low", 15, false, false).unwrap().1, Alert::Low);
        assert!(check("2/4", 50, true, false).is_none());
        assert!(check("4/4", 100, true, false).is_none());
        assert_eq!(
            Severity::reading("Normal", 50, [90, 70, 60]),
            Severity::Normal
        );
    }

    #[test]
    fn full_bars_are_distinct_from_finished_charging_in_every_language() {
        for &(locale, _) in crate::localize::builtin_languages() {
            let mut d = reading(100, false);
            d.level = "Full".into();
            let bars = translate(locale, "满格", "Full bars");
            let charged = translate(locale, "已充满", "Fully charged");
            let likely = translate(locale, "可能已充满", "Likely fully charged");
            assert_ne!(bars, charged, "{locale}");
            assert_ne!(bars, likely, "{locale}");
            assert_ne!(charged, likely, "{locale}");
            assert_eq!(d.localized_level(locale), bars, "{locale}");
            d.inferred_full = true;
            assert_eq!(Alert::LikelyFull.notification(locale, "A", &d).0, likely);
            assert_eq!(d.localized_level(locale), bars);
            d.inferred_full = false;
            d.full = true;
            let (title, message) = Alert::Full.notification(locale, "A", &d);
            assert_eq!(title, charged);
            assert_eq!(message, format!("A · ✓ {charged}"), "{locale}");
            d.level = "4/4".into();
            assert_eq!(d.localized_level(locale), "✓ 4/4");
            d.level.clear();
            assert_eq!(d.localized_level(locale), "✓ 100%");
        }
    }

    #[test]
    fn localized_notifications_preserve_device_names_and_coarse_levels() {
        let mut d = reading(4, false);
        let event = Alert::Emergency;
        assert_eq!(
            event.notification("en", "设置", &d),
            ("Almost empty", "设置 · 4%".into())
        );
        d.level = "Critical".into();
        assert_eq!(
            event.notification("zh-CN", "Settings", &d),
            ("即将耗尽", "Settings · 电量极低".into())
        );
        assert_eq!(
            Alert::ChargeLimit.notification("en", "test", &d).0,
            "Charge target reached"
        );
        d.charging = true;
        d.percent = 100;
        d.level = "Full".into();
        d.full = true;
        assert_eq!(
            Alert::Full.notification("zh-CN", "test", &d).1,
            "test · ✓ 已充满"
        );
    }

    #[test]
    fn levels_are_once_per_discharge_and_skip_lower_priorities() {
        let mut alerts = Alerts::default();
        let mut at = |percent| {
            alerts.evaluate(
                &reading(percent, false),
                DEFAULT_LEVELS,
                true,
                true,
                80,
                false,
            )
        };
        assert_eq!(at(21), None);
        assert_eq!(at(20), Some(Alert::Low));
        assert_eq!(at(30), None);
        assert_eq!(at(19), None);
        assert_eq!(at(10), Some(Alert::Critical));
        assert_eq!(at(5), Some(Alert::Emergency));
        assert_eq!(at(0), None);
        assert_eq!(at(31), None);
        assert_eq!(at(3), Some(Alert::Emergency));
        assert_eq!(at(10), None);
        assert_eq!(at(20), None);
    }

    #[test]
    fn only_a_fresh_charge_signal_rearms_without_a_level() {
        let mut a = Alerts::default();
        let mut run = |d: Device| a.evaluate(&d, DEFAULT_LEVELS, true, true, 80, false);
        assert_eq!(run(reading(1, false)), Some(Alert::Emergency));
        for d in [
            Device {
                via: "USB cable".into(),
                ..reading(-1, false)
            },
            Device {
                cached_at: Some(20),
                ..reading(-1, true)
            },
            Device {
                replayed: true,
                ..reading(-1, true)
            },
            Device {
                asleep: true,
                ..reading(-1, true)
            },
            Device {
                poll_deferred: true,
                ..reading(-1, true)
            },
        ] {
            assert_eq!(run(d), None);
            assert_eq!(run(reading(1, false)), None);
        }
        assert_eq!(run(reading(-1, true)), None);
        assert_eq!(run(reading(1, false)), Some(Alert::Emergency));
    }
    #[test]
    fn invalid_and_missing_readings_cannot_trigger_or_rearm() {
        let mut alerts = Alerts::default();
        let mut evaluate = |d: Device| alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 80, false);
        assert_eq!(evaluate(reading(-1, false)), None);
        assert_eq!(evaluate(reading(0, false)), Some(Alert::Emergency));
        assert_eq!(evaluate(reading(105, false)), None);
        let mut stale = reading(100, true);
        stale.connected = false;
        assert_eq!(evaluate(stale.clone()), None);
        stale.asleep = true;
        stale.connected = true;
        assert_eq!(evaluate(stale), None);
        assert_eq!(evaluate(reading(3, false)), None);
        assert_eq!(evaluate(reading(4, true)), None);
        assert_eq!(evaluate(reading(4, false)), Some(Alert::Emergency));
    }

    #[test]
    fn hidden_disabled_and_independent_device_rules() {
        let mut alerts = Alerts::default();
        let mut d = reading(10, false);
        assert_eq!(alerts.evaluate(&d, [10, 8, 2], true, false, 0, true), None);
        assert_eq!(
            alerts.evaluate(&d, [10, 8, 2], true, false, 0, false),
            Some(Alert::Low)
        );
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, false, false, 0, false),
            None
        );
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, false, 0, false),
            Some(Alert::Critical)
        );
        d.key = "headset".into();
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, false, 0, false),
            Some(Alert::Critical)
        );
    }

    #[test]
    fn custom_boundaries_are_inclusive_and_do_not_repeat_when_bouncing() {
        let mut alerts = Alerts::default();
        let mut at =
            |percent| alerts.evaluate(&reading(percent, false), [43, 17, 2], true, false, 0, false);
        assert_eq!(at(44), None);
        assert_eq!(at(43), Some(Alert::Low));
        assert_eq!(at(43), None);
        assert_eq!(at(18), None);
        assert_eq!(at(17), Some(Alert::Critical));
        assert_eq!(at(24), None);
        assert_eq!(at(16), None);
        assert_eq!(at(2), Some(Alert::Emergency));
        assert_eq!(at(1), None);
        assert_eq!(at(0), None);
        assert_eq!(Severity::at(-1, DEFAULT_LEVELS), Severity::Normal);
        assert_eq!(Severity::at(100, [100, 99, 98]), Severity::Low);
    }

    fn multi(left: i32, right: i32) -> Device {
        Device {
            key: "custom:a".to_owned(),
            percent: left.min(right),
            batteries: ["Left", "Right"]
                .into_iter()
                .zip([left, right])
                .map(|(name, percent)| Component {
                    name: name.to_string(),
                    percent,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn switching_to_a_coarse_charging_gauge_does_not_rearm_full() {
        for label in ["2/4", "Medium", "~50%"] {
            let mut alerts = Alerts::default();
            let mut poll = |pct, level: &str, full| {
                let d = Device {
                    full,
                    level: level.into(),
                    ..reading(pct, true)
                };
                alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false)
            };
            assert_eq!(poll(90, "", false), None);
            assert_eq!(poll(100, "", true), Some(Alert::Full));
            assert_eq!(poll(50, label, false), None);
            assert_eq!(poll(100, "", true), None);
            assert_eq!(poll(75, "", false), None);
            assert_eq!(poll(100, "", true), Some(Alert::Full));
        }
    }

    #[test]
    fn ordinal_full_refresh_cannot_erase_a_numeric_discharge_reference() {
        let mut alerts = Alerts::default();
        let mut poll = |pct, level: &str, full| {
            let mut d = multi(pct, 40);
            let cell = &mut d.batteries[0];
            cell.level = level.into();
            cell.charging = true;
            cell.full = full;
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false)
        };
        assert_eq!(poll(98, "", true), None);
        assert_eq!(poll(75, "High", true), None);
        assert_eq!(poll(89, "", false), None);
        assert_eq!(poll(98, "", true), Some(Alert::Full));
    }

    #[test]
    fn estimated_percentage_noise_uses_the_same_low_warning_hysteresis() {
        let mut alerts = Alerts::default();
        let mut poll = |p| {
            let d = Device {
                level: format!("~{p}%"),
                ..reading(p, false)
            };
            alerts.evaluate(&d, [20, 10, 5], true, true, 0, false)
        };
        assert_eq!(poll(20), Some(Alert::Low));
        for p in [21, 20, 30, 19] {
            assert_eq!(poll(p), None);
        }
        assert_eq!(poll(31), None);
        assert_eq!(poll(20), Some(Alert::Low));
        assert_eq!(poll(10), Some(Alert::Critical));
    }

    #[test]
    fn restored_offline_rows_do_not_displace_active_low_warnings() {
        let mut alerts = Alerts::default();
        let d = reading(8, false);
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false),
            Some(Alert::Critical)
        );
        for i in 0..600 {
            let mut offline = reading(0, false);
            offline.key = format!("z:{i}");
            offline.connected = false;
            assert!(
                alerts
                    .evaluate(&offline, DEFAULT_LEVELS, true, true, 0, false)
                    .is_none()
            );
        }
        assert_eq!(alerts.states.len(), 1);
        assert!(
            alerts
                .evaluate(&d, DEFAULT_LEVELS, true, true, 0, false)
                .is_none()
        );
    }

    #[test]
    fn origin_of_a_component_cannot_rearm_or_trigger_a_warning() {
        let low = multi(1, 70);
        for stale in [
            Device {
                radio_silent: true,
                ..low.clone()
            },
            Device {
                no_response: true,
                ..low.clone()
            },
            Device {
                poll_deferred: true,
                ..low.clone()
            },
            Device {
                inventory_incomplete: true,
                ..low.clone()
            },
            Device {
                replayed: true,
                ..low.clone()
            },
            Device {
                cached_property: true,
                ..low.clone()
            },
            Device {
                cached_at: Some(10),
                ..low.clone()
            },
        ] {
            let mut alerts = Alerts::default();
            let mut poll = |d: &Device| alerts.evaluate(d, DEFAULT_LEVELS, true, true, 0, false);
            assert_eq!(poll(&stale), None, "{stale:?}");
            assert_eq!(poll(&low), Some(Alert::Emergency));
            let mut plugged = stale;
            plugged.batteries[0].charging = true;
            assert_eq!(poll(&plugged), None);
            assert_eq!(poll(&low), None);
        }
    }

    #[test]
    fn named_charging_and_independent_low_do_not_fire_at_the_same_time() {
        for parts in [false, true] {
            let mut d = if parts {
                multi(50, 72)
            } else {
                reading(50, false)
            };
            let mut alerts = Alerts::default();
            let mut poll = |d: &Device| alerts.evaluate(d, DEFAULT_LEVELS, true, true, 0, false);
            if parts {
                d.batteries[0].level = "Charging".into();
                d.batteries[0].low_signal = true;
            } else {
                d.level = "Charging".into();
                d.low_signal = true;
            }
            assert_eq!(poll(&d), None);
            d.level.clear();
            if parts {
                d.batteries[0].level.clear();
            }
            assert_eq!(poll(&d), Some(Alert::Low));
        }
    }

    #[test]
    fn cached_property_cannot_become_live_by_selecting_a_component() {
        let mut alerts = Alerts::default();
        let mut poll = |d: &Device| alerts.evaluate(d, DEFAULT_LEVELS, true, true, 80, false);
        assert_eq!(poll(&multi(75, 70)), None);
        let mut cached = multi(2, 100);
        cached.cached_property = true;
        cached.batteries[1].full = true;
        assert!(!part_reading(&cached, &cached.batteries[1]).live());
        assert_eq!(poll(&cached), None);
        cached.cached_property = false;
        assert_eq!(poll(&cached), Some(Alert::Emergency));
        assert_eq!(poll(&cached), None);
    }

    #[test]
    fn missing_component_rows_cannot_evict_active_alerts_but_valid_parts_still_warn() {
        let mut alerts = Alerts::default();
        let mut poll = |d: &Device| alerts.evaluate(d, DEFAULT_LEVELS, true, true, 80, false);
        let active = reading(7, false);
        assert_eq!(poll(&active), Some(Alert::Critical));
        let mut d = multi(-1, -1);
        for i in 0..520 {
            d.key = format!("waiting:{i}");
            assert_eq!(poll(&d), None);
        }
        assert_eq!(poll(&active), None);
        d.batteries[0].percent = 4;
        assert_eq!(poll(&d), Some(Alert::Emergency));
    }

    #[test]
    fn replayed_reports_do_not_create_or_rearm_alerts() {
        let mut alerts = Alerts::default();
        let mut poll = |d: &Device| alerts.evaluate(d, DEFAULT_LEVELS, true, true, 80, false);
        let low = reading(6, false);
        assert_eq!(poll(&low), Some(Alert::Critical));
        let mut replay = reading(90, true);
        replay.replayed = true;
        assert_eq!(poll(&replay), None);
        assert_eq!(poll(&low), None);
        let mut pair = multi(1, 90);
        pair.replayed = true;
        assert_eq!(poll(&pair), None);
        pair.replayed = false;
        assert_eq!(poll(&pair), Some(Alert::Emergency));
    }

    #[test]
    fn hidden_charging_rearms_low_but_unhiding_is_not_a_charge_transition() {
        for parts in [false, true] {
            let mut alerts = Alerts::default();
            let mut poll = |p, charging, full, hidden| {
                let mut d = if parts {
                    multi(p, 60)
                } else {
                    reading(p, charging)
                };
                if parts {
                    d.batteries[0].charging = charging;
                    d.batteries[0].full = full;
                } else {
                    d.full = full;
                }
                alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 80, hidden)
            };
            assert_eq!(poll(9, false, false, false), Some(Alert::Critical));
            assert_eq!(poll(50, true, false, true), None);
            assert_eq!(poll(9, false, false, false), Some(Alert::Critical));
            assert_eq!(poll(81, true, false, true), None);
            assert_eq!(poll(81, true, false, false), None);
            assert_eq!(poll(100, false, true, true), None);
            assert_eq!(poll(100, false, true, false), None);
            assert_eq!(poll(61, true, false, false), None);
            assert_eq!(poll(82, true, false, false), Some(Alert::ChargeLimit));
            assert_eq!(poll(100, false, true, false), Some(Alert::Full));
        }
    }
    #[test]
    fn simultaneous_warnings_collapse_once_and_rearm_independently() {
        let mut alerts = Alerts::default();
        let mut poll = |d: Device| {
            alerts
                .evaluate_notice(&d, DEFAULT_LEVELS, true, true, 80, false)
                .map(|(d, event)| (d.batteries[0].name.clone(), d.percent, event))
        };
        assert_eq!(
            poll(multi(5, 2)),
            Some(("Right".into(), 2, Alert::Emergency))
        );
        assert_eq!(poll(multi(5, 2)), None);
        let mut removed = multi(5, 2);
        removed.batteries.remove(1);
        assert_eq!(poll(removed), None);
        assert_eq!(poll(multi(5, 2)), None);
        assert_eq!(poll(multi(70, 2)), None);
        assert_eq!(poll(multi(16, 2)), Some(("Left".into(), 16, Alert::Low)));
        let mut cached = multi(4, 2);
        cached.cached_at = Some(5);
        assert_eq!(poll(cached), None);
        assert_eq!(
            poll(multi(4, 2)),
            Some(("Left".into(), 4, Alert::Emergency))
        );
    }

    #[test]
    fn full_and_target_are_per_part_even_if_a_different_part_is_lowest() {
        let mut alerts = Alerts::default();
        let mut poll = |d: &Device| {
            alerts
                .evaluate_notice(d, DEFAULT_LEVELS, true, true, 80, false)
                .map(|(d, event)| (d.batteries[0].name.clone(), d.percent, event))
        };
        let mut d = multi(42, 78);
        d.batteries[1].charging = true;
        assert_eq!(poll(&d), None);
        d.batteries[1].percent = 80;
        assert_eq!(poll(&d), Some(("Right".into(), 80, Alert::ChargeLimit)));
        d.batteries[1].percent = 99;
        d.batteries[1].charging = false;
        d.batteries[1].full = true;
        assert_eq!(poll(&d), Some(("Right".into(), 99, Alert::Full)));
        assert_eq!(poll(&d), None);
        d.batteries[0].percent = 1;
        d.batteries[0].online = false;
        assert_eq!(poll(&d), None);
        d.batteries[0].online = true;
        d.batteries[0].percent = -1;
        assert_eq!(poll(&d), None);
        d.batteries[0].percent = 100;
        d.batteries[0].full = true;
        assert_eq!(poll(&d), None);
    }

    #[test]
    fn an_explicit_full_signal_after_a_plateau_alerts_once_per_part() {
        for (level, status) in [
            ("", "charging"),
            ("4/4", "charging"),
            ("~100%", "charging"),
            ("Full", "charging"),
            ("4/4", ""),
        ] {
            let mut alerts = Alerts::default();
            let mut poll = |full: bool| {
                // The other battery stays lower than this one throughout.
                let mut d = multi(45, 100);
                let c = &mut d.batteries[1];
                c.level = level.into();
                c.charging = !full;
                c.full = full;
                c.status = if full && !status.is_empty() {
                    "full"
                } else {
                    status
                }
                .into();
                alerts.evaluate_notice(&d, DEFAULT_LEVELS, true, true, 80, false)
            };
            assert!(poll(false).is_none());
            assert!(poll(false).is_none());
            let (part, event) = poll(true).unwrap();
            assert_eq!(event, Alert::Full);
            assert_eq!(part.batteries[0].name, "Right");
            assert_eq!(part.level, level);
            assert!(poll(true).is_none());
        }
    }

    #[test]
    fn startup_and_reconnection_do_not_create_a_full_transition() {
        let mut alerts = Alerts::default();
        let mut poll = |status: &str| {
            let mut d = multi(45, 100);
            let c = &mut d.batteries[1];
            c.status = status.into();
            c.full = status == "full";
            c.online = status != "offline";
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 80, false)
        };
        assert_eq!(poll("full"), None);
        assert_eq!(poll("normal"), None);
        assert_eq!(poll("offline"), None);
        assert_eq!(poll("full"), None);
        assert_eq!(poll("normal"), None);
        assert_eq!(poll("full"), Some(Alert::Full));

        let mut d = reading(100, true);
        for level in ["~100%", "4/4", "Charging"] {
            d.level = level.into();
            assert!(!fully_charged(&d));
        }
    }

    #[test]
    fn reconnecting_mid_charge_rearms_completion_but_a_top_off_does_not() {
        let mut alerts = Alerts::default();
        let mut poll = |p, full: bool| {
            let mut d = reading(p, !full);
            d.full = full;
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false)
        };
        assert_eq!(poll(92, true), None);
        assert_eq!(poll(-1, false), None);
        assert_eq!(poll(91, false), None);
        assert_eq!(poll(92, true), None);
        assert_eq!(poll(-1, false), None);
        assert_eq!(poll(35, false), None);
        assert_eq!(poll(92, true), Some(Alert::Full));
        assert_eq!(poll(92, true), None);
    }

    #[test]
    fn percentage_plateau_is_not_a_completion_signal() {
        let mut a = Alerts::default();
        let mut poll = |d: &Device| a.evaluate(d, DEFAULT_LEVELS, true, true, 0, false);
        for (pct, charging) in [
            (75, true),
            (100, true),
            (100, false),
            (100, true),
            (95, true),
            (100, true),
        ] {
            let d = reading(pct, charging);
            assert!(!fully_charged(&d));
            assert!(!d.display_level().contains('✓'));
            assert_eq!(poll(&d), None);
        }
        let mut d = reading(100, false);
        d.full = true;
        assert_eq!(poll(&d), Some(Alert::Full));
        assert_eq!(poll(&d), None);
        d.cached_at = Some(1);
        assert!(!fully_charged(&d));
    }

    #[test]
    fn a_changed_charge_target_has_its_own_latch_and_requires_numeric_evidence() {
        let mut alerts = Alerts::default();
        let mut poll = |p, scale: &str, limit| {
            let mut d = reading(p, true);
            d.level = scale.into();
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, limit, false)
        };
        for scale in ["2/4", "Medium", "~50%"] {
            assert_eq!(poll(50, scale, 80), None);
            assert_eq!(poll(81, "", 80), None);
        }
        assert_eq!(poll(78, "", 80), None);
        assert_eq!(poll(80, "", 80), Some(Alert::ChargeLimit));
        assert_eq!(poll(81, "", 82), None);
        assert_eq!(poll(82, "", 82), Some(Alert::ChargeLimit));
        assert_eq!(poll(81, "", 82), None);
        assert_eq!(poll(83, "", 82), None);
        assert_eq!(poll(84, "", 70), None);
    }
    #[test]
    fn charge_crossings_require_a_previous_value() {
        let mut alerts = Alerts::default();
        let mut at = |p, charging| {
            alerts.evaluate(&reading(p, charging), DEFAULT_LEVELS, true, true, 80, false)
        };
        assert_eq!(at(100, true), None);
        assert_eq!(at(99, true), None);
        assert_eq!(at(100, true), None);
        assert_eq!(at(72, false), None);
        assert_eq!(at(80, true), Some(Alert::ChargeLimit));
        assert_eq!(at(75, true), None);
        assert_eq!(at(81, true), None);
        assert_eq!(at(74, true), None);
        assert_eq!(at(85, true), Some(Alert::ChargeLimit));
        assert_eq!(at(100, true), None);
        assert_eq!(at(100, true), None);
        assert_eq!(at(75, false), None);
        assert_eq!(at(100, true), Some(Alert::ChargeLimit));
    }

    #[test]
    fn temporary_ordinal_reports_do_not_rearm_an_already_reached_target() {
        let mut alerts = Alerts::default();
        let mut poll = |percent, label: &str| {
            let mut d = reading(percent, true);
            d.level = label.into();
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 80, false)
        };
        assert_eq!(poll(79, ""), None);
        assert_eq!(poll(80, ""), Some(Alert::ChargeLimit));
        assert_eq!(poll(50, "2/4"), None);
        assert_eq!(poll(79, ""), None);
        assert_eq!(poll(82, ""), None);
        assert_eq!(poll(74, ""), None);
        assert_eq!(poll(80, ""), Some(Alert::ChargeLimit));
    }
}

#[test]
fn unavailable_cells_never_send_a_low_or_full_alert() {
    for status in ["sleeping", "unknown", "error", "offline"] {
        let mut alerts = Alerts::default();
        let mut d = Device {
            key: "dual".into(),
            percent: 80,
            batteries: vec![
                crate::Component {
                    name: "a".into(),
                    percent: 80,
                    ..Default::default()
                },
                crate::Component {
                    name: "b".into(),
                    percent: 85,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false),
            None
        );
        d.batteries[0].status = status.into();
        d.batteries[0].percent = 0;
        d.summarize_batteries();
        assert_eq!(d.percent, 85);
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false),
            None
        );
        d.batteries[0].full = true;
        d.batteries[0].percent = 100;
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false),
            None
        );
    }
}
