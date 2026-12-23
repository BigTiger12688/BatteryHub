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
            && self.transactions.len() <= 8
            && self.reports.len() <= 8
    }
    pub fn compatible(&self, b: &Self) -> bool {
        self.valid()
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
    pub channels: Vec<Channel>,
    pub id: String,
    pub name: String,
    pub adapter: String,
    pub config: Config,
    pub shared: Option<String>,
    pub pair: Option<Pairing>,
}
#[derive(Default, Clone)]
pub(super) struct Snapshot {
    pub adapters: BTreeMap<String, Adapter>,
    pub configs: BTreeMap<String, Config>,
    pub shared: BTreeMap<String, String>,
    pub protocols: Protocols,
}
impl Snapshot {
    pub fn insert(&mut self, id: &str, c: Config, shared: Option<String>) -> Result<(), String> {
        if let Some(f) = shared {
            self.shared.insert(id.to_string(), f);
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
                        && v.channels == a.channels
                        && !v.name.trim().is_empty()
                        && v.name.chars().count() <= 96
                        && !v.name.chars().any(char::is_control)
                })
            })
            && self.configs.iter().all(|(k, c)| {
                c.reports.iter().all(|t| self.protocols.contains_key(t))
                    && base
                        .configs
                        .get(k)
                        .map_or(c.reports.is_empty() && c.transactions.is_empty(), |b| {
                            c.compatible(b)
                        })
            })
    }
}
static BASE: LazyLock<Arc<Snapshot>> = LazyLock::new(|| {
    let doc: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../device-library/library.json")).unwrap();
    let mut s = Snapshot {
        protocols: serde_json::from_value(doc["protocols"].clone()).unwrap(),
        ..Default::default()
    };
    for row in doc["rules"].as_array().unwrap() {
        if row.get("adapter").is_some() {
            let a: Adapter = serde_json::from_value(row.clone()).unwrap();
            s.insert(&a.id, a.config.clone(), a.shared.clone()).unwrap();
            s.adapters.insert(a.id.clone(), a);
        } else if let Some(id) = row["product"].as_str() {
            s.insert(
                id,
                serde_json::from_value(row["config"].clone()).unwrap_or_default(),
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
        .filter(|c| c.compatible(base))
        .unwrap_or_else(|| base.clone())
}
pub(super) fn report(pair: (u16, u16), name: &str) -> Wire {
    let snapshot = snapshot();
    let base = &snapshot.protocols[name];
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
