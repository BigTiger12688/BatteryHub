//! Stabilize live measurements before the cache, history, alerts and tray.
//! One session per device, and one independent reading per named battery.
#[cfg(test)]
mod tests;
use crate::{Component, Device, hid::charge};
use std::collections::BTreeMap;

const SESSION: i64 = 1800;
// Display policy, not a battery chemistry model. A small shift needs more
// evidence than a changed bar, a replacement or a large correction.
const CONFIRM_SEC: i64 = 30;
const SMALL_SHIFT_SEC: i64 = 600;
const LARGE_SHIFT: i32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatterySummary {
    #[default]
    Lowest,
    FirstLowest,
    Buds,
    DischargingBuds,
    Pair,
}

impl BatterySummary {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
impl Device {
    /// Reuse the source's selection policy after stabilizing each cell. A
    /// different active cell is allowed to raise the displayed aggregate.
    pub(crate) fn summarize_batteries(&mut self) {
        use BatterySummary::*;
        let valid = || {
            self.batteries
                .iter()
                .filter(|c| c.online && (0..=100).contains(&c.percent))
        };
        let selected = match self.battery_summary {
            Lowest => valid().min_by_key(|c| (c.percent, c.charging)),
            FirstLowest | Pair => valid().min_by_key(|c| c.percent),
            Buds => valid()
                .filter(|c| c.name != "Case")
                .min_by_key(|c| c.percent),
            DischargingBuds => valid().min_by_key(|c| (c.name == "Case", c.charging, c.percent)),
        };
        self.percent = selected.map_or(-1, |c| c.percent);
        self.level = selected.map_or_else(String::new, |c| c.level.clone());
        self.charging = selected.is_some_and(|c| c.charging);
        match self.battery_summary {
            Buds | Pair => {
                self.detail = valid()
                    .map(|c| format!("{} {}%", c.name, c.percent))
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
            DischargingBuds => {
                self.detail = valid()
                    .map(|c| {
                        let label = match c.name.as_str() {
                            "Left" => "L",
                            "Right" => "R",
                            "Case" => "case",
                            other => other,
                        };
                        format!(
                            "{label} {}%{}",
                            c.percent,
                            if c.charging { " ⚡" } else { "" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            _ => {}
        }
    }
}

#[derive(PartialEq, Eq)]
enum Unit {
    Percent,
    Estimate,
    Bars(u16),
    State,
}
fn unit(label: &str) -> Unit {
    if label.is_empty() {
        Unit::Percent
    } else if label.starts_with('~') && label.ends_with('%') {
        Unit::Estimate
    } else if let Some(n) = label.split_once('/').and_then(|(_, n)| n.parse().ok()) {
        Unit::Bars(n)
    } else {
        Unit::State
    }
}

// Never average different scales or invent a value between two hardware
// states. Keep the level text and inferred full flag with their observation.
struct Value {
    percent: i32,
    level: String,
    full: bool,
}
impl Value {
    fn read(cell: &Component) -> Self {
        Self {
            percent: cell.percent,
            level: cell.level.clone(),
            full: cell.full,
        }
    }
    fn apply(&self, cell: &mut Component) {
        cell.percent = self.percent;
        cell.level.clone_from(&self.level);
        cell.full = self.full;
    }
}

struct Rise {
    start: i64,
    last: i64,
    count: u8,
    floor: Value,
}

impl Rise {
    /// Only the common increase is supported by all observations. A spike
    /// in the final packet must not be promoted on confirmation.
    fn observe(slot: &mut Option<Self>, cell: &Component, now: i64, delay: i64) -> Option<Value> {
        let rise = slot.get_or_insert_with(|| Self {
            start: now,
            last: now,
            count: 1,
            floor: Value::read(cell),
        });
        if now != rise.last {
            rise.count = rise.count.saturating_add(1);
            rise.last = now;
        }
        if cell.percent < rise.floor.percent {
            rise.floor = Value::read(cell);
        }
        if rise.count >= 3 && now - rise.start >= delay {
            slot.take().map(|r| r.floor)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Pending {
    sustained: Option<Rise>,
    large: Option<Rise>,
}

struct Reading {
    time: i64,
    saw_charging: bool,
    value: Value,
    pending: Pending,
}

impl Reading {
    fn update(&mut self, cell: &mut Component, now: i64) {
        let scale = unit(&cell.level);
        let compatible =
            scale == unit(&self.value.level) && (0..SESSION).contains(&(now - self.time));
        self.time = now;
        self.saw_charging = (compatible && self.saw_charging) || cell.charging;
        if !compatible
            || cell.charging
            || cell.status == "full"
            || cell.percent <= self.value.percent
        {
            // Never delay a low warning, a charge transition or a new session.
            self.value = Value::read(cell);
            self.pending = Pending::default();
            return;
        }

        // No positive charge signal can mean either discharging or missing
        // telemetry. Require both elapsed time and distinct sample times.
        let large = matches!(scale, Unit::Bars(_) | Unit::State)
            || cell.percent - self.value.percent >= LARGE_SHIFT
            || cell.percent == 100;
        let confirmed = if large {
            Rise::observe(&mut self.pending.large, cell, now, CONFIRM_SEC)
        } else {
            self.pending.large = None;
            None
        };
        // A separate window avoids indefinite lock if a steady reading
        // fluctuates across the large-change threshold. Do not promote tiny
        // rebounds after a known charge cycle or an explicit normal state.
        let confirmed = confirmed.or_else(|| {
            if self.saw_charging || cell.status == "normal" {
                self.pending.sustained = None;
                None
            } else {
                Rise::observe(&mut self.pending.sustained, cell, now, SMALL_SHIFT_SEC)
            }
        });
        if let Some(value) = confirmed {
            self.value = value;
            self.pending = Pending::default();
        }
        self.value.apply(cell);
    }
    fn new(cell: &Component, now: i64) -> Self {
        Self {
            time: now,
            value: Value::read(cell),
            saw_charging: cell.charging,
            pending: Pending::default(),
        }
    }
}

#[derive(Default)]
struct DeviceState {
    single: Option<Reading>,
    parts: BTreeMap<String, Reading>,
}

#[derive(Default)]
pub(crate) struct Tracker {
    voltage: charge::Tracker,
    sessions: BTreeMap<String, DeviceState>,
}

impl Tracker {
    pub fn restore(&mut self, key: &str, percent: i32, seen: i64) {
        if !(0..=100).contains(&percent) {
            return;
        }
        self.voltage.restore(key, percent, seen);
        self.sessions.entry(key.into()).or_default().single = Some(Reading {
            value: Value {
                percent,
                level: String::new(),
                full: false,
            },
            time: seen,
            saw_charging: false,
            pending: Pending::default(),
        });
    }
    pub fn forget(&mut self, key: &str) {
        self.voltage.forget(key);
        self.sessions.remove(key);
    }
    pub fn prune(&mut self, now: i64) {
        self.sessions.retain(|_, s| {
            let fresh = |r: &Reading| (0..SESSION).contains(&(now - r.time));
            if s.single.as_ref().is_some_and(|v| !fresh(v)) {
                s.single = None;
            }
            s.parts.retain(|_, v| fresh(v));
            s.single.is_some() || !s.parts.is_empty()
        });
    }
    pub fn adjust(&mut self, d: &mut Device, now: i64) {
        if !d.live() || d.key.is_empty() {
            return;
        }
        // The CLI may see the same scheduler result on several --watch
        // scans. Reuse the filtered result without advancing the evidence.
        if d.replayed {
            if let Some(state) = self.sessions.get(&d.key) {
                if d.batteries.is_empty() {
                    if let Some(r) = &state.single {
                        d.percent = r.value.percent;
                        d.level.clone_from(&r.value.level);
                    }
                } else {
                    for c in &mut d.batteries {
                        if c.online
                            && c.percent >= 0
                            && let Some(r) = state.parts.get(&c.name)
                        {
                            r.value.apply(c);
                        }
                    }
                    d.summarize_batteries();
                }
            }
            return;
        }
        // The calibrated path already handles charge transitions and dips.
        // Never smooth its output twice or apply its curve to other models.
        if self.voltage.adjust(d, now) {
            self.sessions.remove(&d.key);
            return;
        }
        let state = self.sessions.entry(d.key.clone()).or_default();
        if d.batteries.is_empty() {
            state.parts.clear();
            let mut scalar = Component {
                percent: d.percent,
                charging: d.charging,
                level: std::mem::take(&mut d.level),
                ..Default::default()
            };
            if let Some(r) = &mut state.single {
                r.update(&mut scalar, now);
            } else {
                state.single = Some(Reading::new(&scalar, now));
            }
            d.percent = scalar.percent;
            d.level = scalar.level;
            return;
        }
        state.single = None;
        state
            .parts
            .retain(|name, _| d.batteries.iter().any(|c| c.online && c.name == *name));
        for c in &mut d.batteries {
            if !c.online
                || !(0..=100).contains(&c.percent)
                || matches!(c.status.as_str(), "unknown" | "sleeping" | "error")
            {
                continue;
            }
            if let Some(r) = state.parts.get_mut(&c.name) {
                r.update(c, now);
            } else {
                state.parts.insert(c.name.clone(), Reading::new(c, now));
            }
        }
        d.summarize_batteries();
    }
}
