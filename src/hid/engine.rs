//! One immutable snapshot for protocol templates, model parameters and system providers.
//! Personal changes are resolved by hardware key and never mutate a shared template.
use super::{
    custom::native,
    models::{Protocols, Wire},
};
use crate::DeviceIcon;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, RwLock},
};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<super::flow::Flow>,
    pub icon: Option<DeviceIcon>,
    pub reports: Vec<String>,
    pub transactions: Vec<u8>,
    pub raw_max: Option<u8>,
    pub charging_value: Option<u8>,
    pub grace_sec: Option<u32>,
    pub step_percent: Option<u8>,
    pub sample_seconds: Option<u16>,
    pub charge_signal: Option<bool>,
    pub interval_sec: Option<u16>,
    pub timeout_ms: Option<u16>,
}
impl Config {
    pub fn valid(&self) -> bool {
        !matches!(self.raw_max, Some(0))
            && !matches!(self.grace_sec, Some(86401..))
            && !matches!(self.step_percent, Some(0 | 51..))
            && !matches!(self.sample_seconds, Some(0 | 1800..))
            && !matches!(self.interval_sec, Some(0 | 3601..))
            && !matches!(self.timeout_ms, Some(0..=49 | 5001..))
            && self.flows.len() <= 8
            && self.flows.iter().all(super::flow::Flow::valid)
            && self.transactions.len() <= 8
            && self.reports.len() <= 8
    }
    pub fn compatible(&self, b: &Self) -> bool {
        self.valid()
            && self.flows.len() == b.flows.len()
            && self
                .flows
                .iter()
                .zip(&b.flows)
                .all(|(v, base)| v.compatible(base))
            && self.reports == b.reports
            && self.raw_max.is_some() == b.raw_max.is_some()
            && self.charging_value.is_some() == b.charging_value.is_some()
            && self.transactions.is_empty() == b.transactions.is_empty()
            && self.transactions.iter().all(|t| b.transactions.contains(t))
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pairing {
    pub receiver: String,
    pub cable: String,
    pub legacy: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Channel {
    pub name: String,
    pub kind: String,
    pub canonical: String,
    pub report: u8,
    pub interface: i32,
    pub scale: u16,
    pub template: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Adapter {
    #[serde(default)]
    pub templates: Protocols,
    #[serde(default)]
    pub channels: Vec<Channel>,
    pub id: String,
    pub name: String,
    pub adapter: String,
    pub config: Config,
    pub shared: Option<String>,
    pub pair: Option<Pairing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<super::profile_policy::Schedule>,
}
#[derive(Default, Clone)]
pub(super) struct Snapshot {
    pub adapters: BTreeMap<String, Adapter>,
    pub configs: BTreeMap<String, Config>,
    pub serial_index: BTreeMap<u16, String>,
    pub audio_index: BTreeMap<u8, String>,
    pub shared: BTreeMap<String, String>,
    // Fallback for discovery probes without a known hardware ID.
    pub protocols: Protocols,
    pub per_device: BTreeMap<String, Protocols>,
}
impl Snapshot {
    pub fn register(&mut self, id: &str, templates: Protocols) {
        for (name, wire) in &templates {
            self.protocols
                .entry(name.clone())
                .or_insert_with(|| wire.clone());
        }
        if !templates.is_empty() {
            self.per_device.insert(id.to_owned(), templates);
        }
    }
    pub fn wire(&self, id: &str, name: &str) -> Option<&Wire> {
        self.per_device.get(id)?.get(name)
    }
    pub fn insert(&mut self, id: &str, c: Config, shared: Option<String>) -> Result<(), String> {
        if let Some(f) = shared {
            self.shared.insert(id.to_string(), f);
        }
        for f in &c.flows {
            if let Some([_, pid]) = f.serial_product() {
                self.serial_index.entry(pid).or_insert_with(|| id.into());
            }
            if let Some(a) = f.source().and_then(|s| s.audio.as_ref()) {
                self.audio_index.insert(a.rank, id.into());
            }
        }
        if !c.valid() || self.configs.insert(id.to_string(), c).is_some() {
            return Err(format!("设备库规则无效 {id}"));
        }
        Ok(())
    }
    pub fn check(&self) -> bool {
        let base = &*BASE;
        self.adapters.len() == base.adapters.len()
            && self.shared == base.shared
            && base.adapters.iter().all(|(id, a)| {
                self.adapters.get(id).is_some_and(|v| {
                    v.adapter == a.adapter
                        && v.pair == a.pair
                        && v.poll == a.poll
                        && v.channels == a.channels
                        && !v.name.trim().is_empty()
                        && v.name.chars().count() <= 96
                        && !v.name.chars().any(char::is_control)
                })
            })
            && self.configs.iter().all(|(k, c)| {
                c.reports.len() == self.per_device.get(k).map_or(0, BTreeMap::len)
                    && c.reports.iter().all(|t| {
                        self.wire(k, t)
                            .zip(base.wire(k, t))
                            .is_some_and(|(w, b)| w.same_layout(b))
                    })
                    && base.configs.get(k).map_or(
                        c.flows.is_empty() && c.reports.is_empty() && c.transactions.is_empty(),
                        |b| c.compatible(b),
                    )
            })
    }
}
pub(super) static BASE: LazyLock<Arc<Snapshot>> = LazyLock::new(|| {
    let doc: serde_json::Value = serde_json::from_slice(crate::library_files::bundled()).unwrap();
    let mut s = Snapshot::default();
    for row in doc["rules"].as_array().unwrap() {
        if let Some(w) = row.get("templates") {
            let id = row["id"].as_str().or(row["product"].as_str()).unwrap();
            s.register(id, serde_json::from_value(w.clone()).unwrap());
        }
        if row.get("adapter").is_some() {
            let mut a: Adapter = serde_json::from_value(row.clone()).unwrap();
            a.templates.clear();
            s.insert(&a.id, a.config.clone(), a.shared.clone()).unwrap();
            s.adapters.insert(a.id.clone(), a);
        } else if let Some(id) = row["product"].as_str() {
            s.insert(
                id,
                serde_json::from_value(row["config"].clone()).expect("binding config"),
                row["shared"].as_str().map(str::to_owned),
            )
            .unwrap();
        }
    }
    Arc::new(s)
});
static ACTIVE: LazyLock<RwLock<Arc<Snapshot>>> = LazyLock::new(|| RwLock::new(BASE.clone()));
pub(super) fn install(s: Arc<Snapshot>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = s;
}
pub(super) fn snapshot() -> Arc<Snapshot> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}
pub(super) fn key((v, p): (u16, u16)) -> String {
    format!("{v:04X}:{p:04X}")
}
pub(super) fn config(id: &str) -> Config {
    let snapshot = snapshot();
    let Some(base) = snapshot.configs.get(id) else {
        return Config::default();
    };
    native::options(id)
        .map(|mut c| {
            // Existing display and timing overrides predate per-product transactions.
            if c.flows.is_empty() {
                c.flows.clone_from(&base.flows);
            }
            c
        })
        .filter(|c| c.compatible(base))
        .unwrap_or_else(|| base.clone())
}
pub(super) fn report(pair: (u16, u16), name: &str) -> Wire {
    let snapshot = snapshot();
    let base = snapshot
        .wire(&key(pair), name)
        .unwrap_or_else(|| &snapshot.protocols[name]);
    native::report(&key(pair), name)
        .filter(|w| w.compatible(base))
        .unwrap_or_else(|| base.clone())
}
pub(super) fn timeout(pair: (u16, u16), fallback: u64) -> u64 {
    config(&key(pair))
        .timeout_ms
        .map(u64::from)
        .unwrap_or(fallback)
}
