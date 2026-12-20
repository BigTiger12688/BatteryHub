//! Notification rules adapted from BatteryHub's `alert_rules.h`.
//! Keep latches in memory, independently of whether history is enabled.

use crate::Device;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Low,
    Critical,
    Emergency,
    Full,
    ChargeLimit,
    Today,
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

impl Severity {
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
struct State {
    previous: Option<i32>,
    severity: Severity,
    full: bool,
    limit: bool,
}

#[derive(Default)]
pub struct Alerts {
    states: BTreeMap<String, State>,
}

impl Alerts {
    /// A jump across multiple levels only emits the most urgent one.
    pub fn evaluate(
        &mut self,
        device: &Device,
        levels: [i32; 3],
        low_enabled: bool,
        full: bool,
        charge_limit: i32,
        hidden: bool,
    ) -> Option<Alert> {
        if device.key.is_empty() {
            return None;
        }
        if self.states.len() >= 256 && !self.states.contains_key(&device.key) {
            self.states.pop_first();
        }
        let state = self.states.entry(device.key.clone()).or_default();
        let limit_enabled = (1..100).contains(&charge_limit);
        if !low_enabled {
            state.severity = Severity::Normal;
        }
        if !limit_enabled {
            state.limit = false;
        }

        let level = device.percent;
        if device.asleep || !device.connected || !(0..=100).contains(&level) {
            // A missing reading cannot establish a charge crossing or re-arm a warning.
            state.previous = None;
            return None;
        }
        let previous = state.previous.replace(level);
        if hidden {
            return None;
        }
        if device.charging {
            state.severity = Severity::Normal;
            if level == 100 {
                // A device already full on startup stays quiet until unplugged.
                let notify = full && !state.full && previous.is_some_and(|p| p < 100);
                state.full = true;
                return notify.then_some(Alert::Full);
            }
            if limit_enabled {
                if level < charge_limit - 5 {
                    state.limit = false;
                }
                if !state.limit
                    && level >= charge_limit
                    && previous.is_some_and(|p| p < charge_limit)
                {
                    state.limit = true;
                    return Some(Alert::ChargeLimit);
                }
            }
            return None;
        }

        state.full = false;
        state.limit = false;
        if !low_enabled || level > levels[0] + 10 {
            state.severity = Severity::Normal;
            return None;
        }
        let severity = Severity::at(level, levels);
        let alert = match severity {
            Severity::Normal => return None,
            Severity::Low => Alert::Low,
            Severity::Critical => Alert::Critical,
            Severity::Emergency => Alert::Emergency,
        };
        if severity > state.severity {
            state.severity = severity;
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
        assert_eq!(at(100, true), Some(Alert::Full));
        assert_eq!(at(100, true), None);
        assert_eq!(at(75, false), None);
        assert_eq!(at(100, true), Some(Alert::Full));
    }
}
