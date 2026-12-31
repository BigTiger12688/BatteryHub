//! Shared contract with batteryRules.ts. A status can override a percentage,
//! but a named level's sort weight is never a battery measurement.
use super::hardware_warning;
use crate::Device;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Condition {
    Range { min: u8, max: u8 },
    Charging,
    Full,
    Low,
    Medium,
    High,
    Sleep,
    Offline,
    Unknown,
}

impl Condition {
    fn status(d: &Device) -> Option<Self> {
        if !d.connected {
            return Some(Self::Offline);
        }
        if d.asleep && !d.holding() {
            return Some(Self::Sleep);
        }
        if !d.live() && !d.holding() {
            return Some(Self::Unknown);
        }
        if d.reported_full() == Some(true) || d.level == "Full" {
            return Some(Self::Full);
        }
        if d.charging || d.level == "Charging" {
            return Some(Self::Charging);
        }
        if hardware_warning(d) {
            return Some(Self::Low);
        }
        match d.level.as_str() {
            "Empty" | "Critical" | "Low" => Some(Self::Low),
            "Normal" | "Medium" => Some(Self::Medium),
            "High" | "Good" => Some(Self::High),
            "" => None,
            _ => Some(Self::Unknown),
        }
    }
}

pub fn valid(conditions: impl IntoIterator<Item = Condition>) -> bool {
    let mut used = 0u128;
    let mut states = Vec::new();
    for condition in conditions {
        if let Condition::Range { min, max } = condition {
            if max > 100 || min > max {
                return false;
            }
            let bits = ((1u128 << (max - min + 1)) - 1) << min;
            if used & bits != 0 {
                return false;
            }
            used |= bits;
        } else if states.contains(&condition) {
            return false;
        } else {
            states.push(condition);
        }
    }
    true
}

pub fn select<'a, T>(
    device: &Device,
    rules: &'a [T],
    condition: impl Fn(&T) -> Condition,
) -> Option<&'a T> {
    if rules.is_empty() {
        return None;
    }
    let device = device.presentation();
    if let Some(state) = Condition::status(device)
        && let Some(rule) = rules.iter().find(|rule| condition(rule) == state)
    {
        return Some(rule);
    }
    if !device.level.is_empty() || !(device.live() || device.holding()) {
        return None;
    }
    let pct = u8::try_from(device.percent).ok()?;
    rules.iter().find(|rule| {
        matches!(condition(rule), Condition::Range { min, max } if (min..=max).contains(&pct))
    })
}

#[cfg(test)]
mod tests {
    use super::{Condition::*, *};

    #[test]
    fn ranges_are_closed_and_cannot_shadow_other_rules() {
        let bottom = Range { min: 0, max: 10 };
        let top = Range { min: 11, max: 100 };
        assert!(valid([bottom, top, Full, Charging]));
        assert!(valid((0..=100).map(|i| Range { min: i, max: i })));
        assert!(!valid([bottom, Range { min: 10, max: 30 }]));
        assert!(!valid([Range { min: 100, max: 101 }]));
        assert!(!valid([Range { min: 65, max: 64 }]));
        assert!(!valid([top, Sleep, bottom, Sleep]));
    }

    #[test]
    fn explicit_status_beats_only_a_real_percentage() {
        let bottom = Range { min: 0, max: 10 };
        let top = Range { min: 11, max: 100 };
        let rules = [bottom, top, Full, Low, Charging, Sleep, Offline, Unknown];
        let sample = |d: &Device| select(d, &rules, |&rule| rule).copied();
        let mut d = Device {
            connected: true,
            ..Device::default()
        };
        for pct in 0..=100 {
            d.percent = pct;
            assert_eq!(sample(&d), Some(if pct <= 10 { bottom } else { top }));
        }
        d.charging = true;
        assert_eq!(sample(&d), Some(Charging));
        assert_eq!(select(&d, &[top], |&rule| rule), Some(&top));
        d.full = true;
        assert_eq!(sample(&d), Some(Full));
        d.full = false;
        d.charging = false;
        d.low_signal = true;
        assert_eq!(sample(&d), Some(Low));
        d.low_signal = false;
        d.level = "Low".into();
        assert_eq!(sample(&d), Some(Low));
        assert!(select(&d, &rules[..2], |&rule| rule).is_none());
        d.level.clear();
        d.cached_at = Some(1);
        assert_eq!(sample(&d), Some(Unknown));
        d.asleep = true;
        assert_eq!(sample(&d), Some(Sleep));
        d.sleep_hold_until = Some(3);
        assert_eq!(sample(&d), Some(top));
        d.connected = false;
        assert_eq!(sample(&d), Some(Offline));
        assert!(select(&d, &rules[..2], |&rule| rule).is_none());
    }
}
