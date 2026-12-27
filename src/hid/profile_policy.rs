//! Immutable transport boundaries for scheduled vendor collections.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Schedule {
    pub identity: String,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub report_id: u8,
    pub length: u16,
    pub prefix: Vec<u8>,
    #[serde(rename = "payloadLengthBE")]
    pub payload_length_be: Option<[usize; 3]>,
    #[serde(default)]
    pub limits: Vec<(usize, u8)>,
    pub detail: Option<(String, usize, u8)>,
}

pub(super) struct SharedInput {
    pub product: (u16, u16),
    pub collection: (u16, u16),
    pub report: (u8, u16),
    pub output: Vec<u8>,
    pub prefix: Vec<u8>,
    pub interval_sec: u16,
    pub via: &'static str,
    pub spec: Schedule,
    pub name: String,
    pub kind: String,
    pub template: String,
}

impl SharedInput {
    pub fn valid_frame(&self, r: &[u8]) -> bool {
        if r.len() != usize::from(self.report.1)
            || r.first() != Some(&self.report.0)
            || !r[1..].starts_with(&self.prefix)
        {
            return false;
        }
        if let Some([offset, start, min]) = self.spec.payload_length_be {
            let Some([hi, lo]) = r.get(offset..).and_then(|b| b.first_chunk::<2>()) else {
                return false;
            };
            if start > r.len()
                || !(min..=r.len() - start).contains(&usize::from(u16::from_be_bytes([*hi, *lo])))
            {
                return false;
            }
        }
        self.spec
            .limits
            .iter()
            .all(|(i, max)| r.get(*i).is_some_and(|value| value <= max))
    }
}

type Pair = (u16, u16);

impl Schedule {
    pub fn fits(&self, config: &super::engine::Config, wire: &super::models::Wire) -> bool {
        let n = usize::from(self.length);
        config.interval_sec.is_some()
            && config.reports.len() == 1
            && (2..=1024).contains(&n)
            && (1..=1024).contains(&wire.request.len())
            && (1..=24).contains(&wire.frames.len())
            && wire
                .frames
                .iter()
                .all(|f| f.valid() && f.label.is_some() && usize::from(f.length) == n)
            && self.prefix.len() < n
            && self.limits.iter().all(|&(i, _)| i < n)
            && self
                .payload_length_be
                .is_none_or(|[i, start, min]| i < n - 1 && start <= n && min <= n - start)
            && self.detail.as_ref().is_none_or(|(name, i, _)| {
                *i < n && name.chars().count() <= 128 && !name.chars().any(char::is_control)
            })
            && self.identity.len() <= 128
            && !self.identity.trim().is_empty()
            && !self.identity.chars().any(char::is_control)
    }
}

#[derive(Default)]
pub(super) struct Registry {
    pub inputs: BTreeMap<Pair, Arc<SharedInput>>,
    excluded: BTreeSet<Pair>,
}

impl Registry {
    pub(super) fn build(snapshot: &super::engine::Snapshot) -> Self {
        let mut index = Self::default();
        // Exclusions belong to the application's transport policy. Replacing
        // a receiver with a personal reader cannot enable its firmware port.
        for spec in super::engine::BASE
            .adapters
            .values()
            .filter_map(|a| a.poll.as_ref())
        {
            index
                .excluded
                .extend(spec.exclude.iter().filter_map(|s| super::models::pair(s)));
        }
        for a in snapshot.adapters.values() {
            let Some(mut spec) = a.poll.clone() else {
                continue;
            };
            let Some(template) = a.config.reports.first() else {
                continue;
            };
            let Some(wire) = snapshot.wire(&a.id, template) else {
                continue;
            };
            let Some(product) = super::models::pair(&a.id) else {
                continue;
            };
            if !spec.fits(&a.config, &wire) {
                continue;
            }
            // External prefixes like "hid:" must not classify unrelated
            // devices as part of this polling schedule.
            if snapshot.local.contains_key(&a.id)
                || !super::engine::BASE.adapters.contains_key(&a.id)
            {
                spec.identity = format!("local-schedule:{}:{}", a.id, spec.identity);
            }
            index.inputs.insert(
                product,
                Arc::new(SharedInput {
                    product,
                    collection: wire.collection,
                    report: (spec.report_id, spec.length),
                    output: wire.request,
                    prefix: spec.prefix.clone(),
                    interval_sec: a.config.interval_sec.unwrap_or_default(),
                    via: super::WIRELESS,
                    spec,
                    name: a.name.clone(),
                    kind: serde_json::to_value(a.config.icon)
                        .ok()
                        .and_then(|s| s.as_str().map(str::to_owned))
                        .unwrap_or_else(|| "other".into()),
                    template: template.clone(),
                }),
            );
        }
        index
    }
}

pub(super) fn active() -> Arc<Registry> {
    super::engine::snapshot().schedules().clone()
}

pub(super) fn shared(pair: Pair) -> Option<Arc<SharedInput>> {
    super::engine::snapshot()
        .schedules()
        .inputs
        .get(&pair)
        .cloned()
}

// Catalog activation must not break mutual exclusion with an in-progress
// capture. The reservation belongs to the physical product across generations.
static BUSY: Mutex<BTreeSet<Pair>> = Mutex::new(BTreeSet::new());
pub(super) struct Reservation(Pair);
impl Drop for Reservation {
    fn drop(&mut self) {
        BUSY.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

pub(super) fn reserve(pair: Pair) -> Result<Reservation, String> {
    let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if !busy.insert(pair) {
        return Err("正在读取设备，请稍后重试".into());
    }
    Ok(Reservation(pair))
}

pub(super) fn pause(pair: Pair) -> Result<Option<Reservation>, String> {
    shared(pair).map(|_| reserve(pair)).transpose()
}

pub(super) fn reserved(pair: Pair) -> bool {
    super::safety::blocked_product(pair) || excluded(pair)
}
pub(super) fn excluded(pair: Pair) -> bool {
    super::engine::snapshot()
        .schedules()
        .excluded
        .contains(&pair)
}
pub(super) fn scheduled_or_excluded(pair: Pair) -> bool {
    let snapshot = super::engine::snapshot();
    let registry = snapshot.schedules();
    registry.inputs.contains_key(&pair) || registry.excluded.contains(&pair)
}

#[cfg(test)]
pub(super) static SHARED: std::sync::LazyLock<Vec<Arc<SharedInput>>> =
    std::sync::LazyLock::new(|| {
        super::engine::BASE
            .schedules()
            .inputs
            .values()
            .cloned()
            .collect()
    });
