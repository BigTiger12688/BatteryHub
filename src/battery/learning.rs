//! Compact, local observations. Decisions never feed back into the input statistics.
mod charge;
use super::{SESSION, calibration::Profile};
use charge::ChargeRun;
pub(super) use charge::Phase;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Window(VecDeque<u16>);
impl Window {
    fn push(&mut self, x: u16) {
        while self.0.len() >= 17 {
            self.0.pop_front();
        }
        self.0.push_back(x);
    }
    fn median(&self, min: usize) -> Option<i64> {
        if self.0.len() < min {
            return None;
        }
        let mut data = self.0.clone();
        let mid = data.len() / 2;
        Some(i64::from(
            *data.make_contiguous().select_nth_unstable(mid).1,
        ))
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sample {
    pub time: i64,
    pub raw: i32,
    pub mv: i32,
    pub charging: bool,
    pub candidate: i32,
    pub display: i32,
    pub reason: Reason,
    #[serde(default)]
    pub phase: Phase,
    #[serde(default)]
    pub calibrated: bool,
    #[serde(default)]
    pub voltage_only: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(flatten)]
    sample: Sample,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    raw_level: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    level: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reason {
    Initial,
    Report,
    Calibration,
    ConfirmRise,
    ConfirmDip,
    PlugTransition,
    Reacquired,
    ExplicitFull,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Stats {
    last_seen: i64,
    scale: String,
    intervals: Window,
    steps: Window,
    rebounds: Window,
    wake_rises: Window,
    plug_jumps: Window,
    voltage_changes: Window,
    samples: u64,
    raw_rises: u64,
    candidate_rises: u64,
    voltage_dips: u64,
    wake_samples: u64,
    correction_count: u64,
    charge_stops: Window,
    displayed_rises: u64,
    charge_edges: u64,
    unplug_edges: u64,
    held: u64,
    max_raw_jump: u8,
    max_display_jump: u8,
    recent: VecDeque<Entry>,
    charge_steps: Window,
    step_times: Window,
    false_tops: Window,
    fallbacks: u64,
    has_full_signal: bool,
    #[serde(skip)]
    run: Option<ChargeRun>,
    #[serde(skip)]
    previous: Option<Sample>,
    #[serde(skip)]
    before: Option<Sample>,
    #[serde(skip)]
    asleep: bool,
}
#[derive(Default)]
pub(super) struct Policy {
    pub cadence: i64,
    pub step: i32,
    pub noise: i32,
    pub voltage_noise: i32,
    pub plug_jump: i32,
    pub has_signal: bool,
    pub charge_step: Option<i32>,
    pub step_seconds: i64,
    pub top_delay: i64,
}
impl Stats {
    pub fn policy(&self, p: &Profile) -> Policy {
        let estimate = |w: &Window| w.median(4).unwrap_or(0) as i32;
        Policy {
            cadence: self
                .intervals
                .median(5)
                .or(p.sample_seconds.map(i64::from))
                .unwrap_or(0)
                .clamp(0, 600),
            step: self
                .steps
                .median(4)
                .or(p.step_percent.map(i64::from))
                .unwrap_or(1)
                .clamp(1, 50) as i32,
            noise: estimate(&self.rebounds)
                .max(estimate(&self.wake_rises))
                .clamp(0, 4),
            voltage_noise: estimate(&self.voltage_changes).clamp(0, 50),
            plug_jump: estimate(&self.plug_jumps).clamp(0, 25),
            step_seconds: self.step_times.median(4).unwrap_or(0),
            charge_step: self.charge_steps.median(4).map(|v| v.clamp(1, 20) as i32),
            top_delay: self
                .false_tops
                .0
                .iter()
                .max()
                .map_or(30, |v| (i64::from(*v) + 10).clamp(30, 180)),
            has_signal: p
                .charge_signal
                .unwrap_or(self.charge_edges > 0 && self.unplug_edges > 0),
        }
    }
    pub fn record(&mut self, s: Sample, raw_level: String, level: String) {
        if self.previous.is_some_and(|old| s.time == old.time) {
            return;
        }
        self.samples = self.samples.saturating_add(1);
        self.last_seen = s.time;
        match s.reason {
            Reason::Reacquired => self.correction_count = self.correction_count.saturating_add(1),
            Reason::ConfirmDip => self.voltage_dips = self.voltage_dips.saturating_add(1),
            _ => {}
        }
        if s.display != s.candidate {
            self.held = self.held.saturating_add(1);
        }
        let old = self.previous.replace(s);
        let wake = std::mem::take(&mut self.asleep);
        if let Some(o) = old.filter(|o| (1..SESSION).contains(&s.time.saturating_sub(o.time))) {
            let change = s.raw - o.raw;
            let show = s.display - o.display;
            if wake {
                self.wake_samples = self.wake_samples.saturating_add(1);
                if !o.charging && !s.charging {
                    self.wake_rises.push(change.max(0) as u16);
                }
            } else {
                self.intervals.push((s.time - o.time) as u16);
                if s.charging && !o.charging {
                    self.charge_edges = self.charge_edges.saturating_add(1);
                    self.plug_jumps.push(change.max(0) as u16);
                } else if !s.charging && o.charging {
                    self.unplug_edges = self.unplug_edges.saturating_add(1);
                    self.charge_stops.push(change.unsigned_abs() as u16);
                } else if !s.charging {
                    // The return from a transient rise is not a discharge step.
                    if (-50..0).contains(&change)
                        && !self
                            .before
                            .is_some_and(|b| !b.charging && o.raw > b.raw && s.raw <= b.raw)
                    {
                        self.steps.push((-change) as u16);
                    }
                    if s.mv > 0 && o.mv > 0 && change == 0 {
                        self.voltage_changes
                            .push(s.mv.abs_diff(o.mv).min(500) as u16);
                    }
                    if let Some(b) = self.before
                        && !b.charging
                        && o.raw > b.raw
                        && s.raw <= b.raw
                    {
                        self.rebounds.push((o.raw - b.raw) as u16);
                    }
                }
            }
            if !o.charging && !s.charging {
                if change > 0 {
                    self.raw_rises = self.raw_rises.saturating_add(1);
                }
                if s.candidate > o.candidate {
                    self.candidate_rises = self.candidate_rises.saturating_add(1);
                }
                if show > 0 {
                    self.displayed_rises = self.displayed_rises.saturating_add(1);
                }
                self.max_raw_jump = self.max_raw_jump.max(change.unsigned_abs() as u8);
                self.max_display_jump = self.max_display_jump.max(show.unsigned_abs() as u8);
            }
            self.before = if wake { None } else { Some(o) };
        } else {
            self.before = None;
        }
        while self.recent.len() >= 32 {
            self.recent.pop_front();
        }
        self.recent.push_back(Entry {
            sample: s,
            raw_level,
            level,
        });
    }
    fn reset(&mut self) {
        self.run = None;
        self.previous = None;
        self.before = None;
        self.asleep = false;
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Study(BTreeMap<String, BTreeMap<String, Stats>>);
impl Study {
    pub fn clear(&mut self, key: Option<&str>) {
        if let Some(k) = key {
            self.0.remove(k);
        } else {
            self.0.clear();
        }
    }
    pub fn reset_part(&mut self, key: &str, name: &str) {
        if let Some(stats) = self.0.get_mut(key).and_then(|parts| parts.get_mut(name)) {
            stats.reset();
        }
    }
    pub fn pause(&mut self, key: &str, sleeping: bool) {
        if let Some(parts) = self.0.get_mut(key) {
            for stats in parts.values_mut() {
                if sleeping {
                    stats.run = None;
                    stats.asleep = true;
                } else {
                    stats.reset();
                }
            }
        }
    }
    pub(super) fn stats(&mut self, key: &str, part: &str, scale: &str, now: i64) -> &mut Stats {
        if self.0.len() >= 512
            && !self.0.contains_key(key)
            && let Some(k) = self
                .0
                .iter()
                .min_by_key(|(_, v)| v.values().map(|s| s.last_seen).max())
                .map(|(k, _)| k.clone())
        {
            self.0.remove(&k);
        }
        let parts = self.0.entry(key.to_owned()).or_default();
        if parts.len() >= 16 && !parts.contains_key(part) {
            parts.clear();
        }
        let stats = parts.entry(part.to_owned()).or_default();
        if stats.scale != scale || !(0..30 * 86400).contains(&now.saturating_sub(stats.last_seen)) {
            *stats = Stats {
                scale: scale.into(),
                ..Default::default()
            };
        }
        stats
    }
    pub fn prune(&mut self, now: i64) {
        self.0.retain(|_, parts| {
            for s in parts.values_mut() {
                s.recent
                    .retain(|v| (0..30 * 86400).contains(&now.saturating_sub(v.sample.time)));
            }
            parts.retain(|_, s| (0..30 * 86400).contains(&now.saturating_sub(s.last_seen)));
            !parts.is_empty()
        });
    }
    pub fn report(&self) -> serde_json::Value {
        self.select(None)
    }
    pub fn select(&self, filter: Option<&str>) -> serde_json::Value {
        let mut rows = Vec::new();
        for (key, parts) in &self.0 {
            if filter.is_some_and(|k| k != key) {
                continue;
            }
            for (part, s) in parts {
                rows.push(serde_json::json!({"device":key,"part":part,"scale":s.scale,"samples":s.samples,
                "medianSampleSec":s.intervals.median(5),"medianDrop":s.steps.median(4),
                "medianRebound":s.rebounds.median(4),"medianWakeRise":s.wake_rises.median(4),
                "medianPlugJump":s.plug_jumps.median(4),"medianVoltageChangeMv":s.voltage_changes.median(4),
                "medianUnplugShift":s.charge_stops.median(4),"wakeSamples":s.wake_samples,"reacquired":s.correction_count,"voltageDipsHeld":s.voltage_dips,"lastSeen":s.last_seen,"plugged":s.charge_edges,"unplugged":s.unplug_edges,
                "nonCharging":{"rawRises":s.raw_rises,"candidateRises":s.candidate_rises,"displayedRises":s.displayed_rises,"maxRawJump":s.max_raw_jump,"maxDisplayJump":s.max_display_jump},
                "chargeStep":s.charge_steps.median(4),"stepSeconds":s.step_times.median(4),"plateauSec":s.plateau_secs(),"falseTops":s.fallbacks,"fullSignal":s.has_full_signal,"held":s.held,"recent":s.recent}));
            }
        }
        serde_json::json!({"batteries":rows})
    }
}
