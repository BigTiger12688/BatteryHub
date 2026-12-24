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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wireless: Option<Box<super::mice::Wireless>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radio: Option<Box<super::vendor::Radio>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub endpoints: Vec<super::endpoints::Endpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification: Option<Box<super::rapoo::Notification>>,
    pub icon: Option<DeviceIcon>,
    pub reports: Vec<String>,
    pub transactions: Vec<u8>,
    pub raw_max: Option<u8>,
    pub charging_value: Option<u8>,
    pub grace_sec: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibration: Option<crate::battery::options::Options>,
    pub step_percent: Option<u8>,
    pub sample_seconds: Option<u16>,
    pub charge_signal: Option<bool>,
    pub interval_sec: Option<u16>,
    pub timeout_ms: Option<u16>,
}
impl Config {
    pub fn valid(&self) -> bool {
        self.calibration.as_ref().is_none_or(|p| p.valid())
            && !matches!(self.raw_max, Some(0))
            && !matches!(self.grace_sec, Some(86401..))
            && !matches!(self.step_percent, Some(0 | 51..))
            && !matches!(self.sample_seconds, Some(0 | 1800..))
            && !matches!(self.interval_sec, Some(0 | 3601..))
            && !matches!(self.timeout_ms, Some(0..=49 | 5001..))
            && self.wireless.as_ref().is_none_or(|w| {
                w.valid()
                    && w.references()
                        .iter()
                        .all(|s| self.reports.iter().any(|t| t == s))
            })
            && self
                .radio
                .as_ref()
                .is_none_or(|r| r.valid() && r.valid_for(self))
            && self
                .notification
                .as_ref()
                .is_none_or(|n| n.valid(&self.reports))
            && self.endpoints.len() <= 16
            && self.endpoints.iter().all(|e| e.valid(&self.reports))
            && self.flows.len() <= 8
            && self.flows.iter().all(super::flow::Flow::valid)
            && self.transactions.len() <= 8
            && self.reports.len() <= 8
    }
    pub fn compatible(&self, b: &Self) -> bool {
        self.valid()
            && match (&self.wireless, &b.wireless) {
                (Some(a), Some(b)) => a.compatible(b),
                (None, None) => true,
                _ => false,
            }
            && match (&self.radio, &b.radio) {
                (Some(a), Some(b)) => a.compatible(b),
                (None, None) => true,
                _ => false,
            }
            && match (&self.notification, &b.notification) {
                (Some(a), Some(b)) => a.compatible(b),
                (None, None) => true,
                _ => false,
            }
            && self
                .endpoints
                .iter()
                .all(|e| b.endpoints.iter().any(|base| e.compatible(base)))
            && self.endpoints.is_empty() == b.endpoints.is_empty()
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
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Adapter {
    #[serde(
        default,
        rename = "powerPolicy",
        skip_serializing_if = "Option::is_none"
    )]
    pub power_policy: Option<crate::energy::PowerPolicy>,
    #[serde(default)]
    pub templates: Protocols,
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
    pub power_policies: BTreeMap<String, crate::energy::PowerPolicy>,
    pub adapters: BTreeMap<String, Adapter>,
    pub configs: BTreeMap<String, Config>,
    pub discovery: Vec<String>,
    pub serial_index: BTreeMap<u16, String>,
    pub audio_index: BTreeMap<u8, String>,
    pub shared: BTreeMap<String, String>,
    // Fallback for discovery probes without a known hardware ID.
    pub protocols: Protocols,
    pub per_device: BTreeMap<String, Protocols>,
}
impl Snapshot {
    pub fn register_policy(&mut self, id: &str, policy: Option<crate::energy::PowerPolicy>) {
        if let Some(value) = policy {
            self.power_policies.insert(id.to_owned(), value);
        }
    }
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
        if c.wireless.as_ref().is_some_and(|w| w.discovery.is_some()) {
            self.discovery.push(id.to_owned());
        }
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
    fn extension(&self, id: &str, c: &Config) -> bool {
        let Some(pair) = super::models::pair(id) else {
            return false;
        };
        if matches!(pair.0, 0 | 65535)
            || matches!(pair.1, 0 | 65535)
            || super::safety::blocked_product(pair)
            || c.radio.is_some()
            || c.notification.is_some()
            || !c.transactions.is_empty()
        {
            return false;
        }
        if let Some(a) = self.adapters.get(id) {
            return matches!(
                a.adapter.as_str(),
                "Vendor" | "Receiver" | "Keyboard" | "Headset"
            ) && !a.name.trim().is_empty()
                && a.name.chars().count() <= 96
                && !a.name.chars().any(char::is_control)
                && a.shared.is_none()
                && a.pair.is_none()
                && a.poll.is_none()
                && c.wireless.is_none()
                && c.endpoints.is_empty()
                && c.reports.is_empty()
                && !c.flows.is_empty()
                && c.flows.iter().all(super::flow::Flow::exact_hid);
        }
        // Model extensions are additionally checked in models::validate.
        // A bare product ID is not an executable rule.
        !c.reports.is_empty()
            && c.flows.is_empty()
            && (!c.endpoints.is_empty()
                || c.wireless
                    .as_ref()
                    .is_some_and(|w| w.discovery.is_none() && !w.routes.is_empty()))
            && c.reports.iter().all(|k| {
                self.wire(id, k).is_some_and(|w| {
                    !w.frames.is_empty()
                        && w.frames.len() <= 24
                        && w.frames.iter().all(|f| f.valid())
                        && w.request.len() <= 1024
                        && w.collection.0 >= 0xff00
                })
            })
    }
    pub fn check(&self) -> bool {
        let base = &*BASE;
        self.adapters
            .keys()
            .all(|id| base.adapters.contains_key(id) || !base.configs.contains_key(id))
            && self.shared == base.shared
            && base.adapters.iter().all(|(id, a)| {
                self.adapters.get(id).is_some_and(|v| {
                    v.adapter == a.adapter
                        && v.pair == a.pair
                        && v.poll == a.poll
                        && !v.name.trim().is_empty()
                        && v.name.chars().count() <= 96
                        && !v.name.chars().any(char::is_control)
                })
            })
            && self.configs.iter().all(|(k, c)| {
                c.reports.len() == self.per_device.get(k).map_or(0, BTreeMap::len)
                    && base.configs.get(k).map_or_else(
                        || self.extension(k, c),
                        |b| {
                            c.compatible(b)
                                && c.reports.iter().all(|t| {
                                    self.wire(k, t)
                                        .zip(base.wire(k, t))
                                        .is_some_and(|(w, b)| w.same_layout(b))
                                })
                        },
                    )
            })
    }
}
pub(super) static BASE: LazyLock<Arc<Snapshot>> = LazyLock::new(|| {
    let doc: serde_json::Value = serde_json::from_slice(crate::library_files::bundled()).unwrap();
    let mut s = Snapshot::default();
    for row in doc["rules"].as_array().unwrap() {
        if let Some(policy) = row.get("powerPolicy") {
            let id = row["id"].as_str().or(row["product"].as_str()).unwrap();
            s.register_policy(
                id,
                serde_json::from_value(policy.clone()).expect("power policy"),
            );
        } else if let Some(policy) = row.pointer("/profile/powerPolicy") {
            let id = format!("official-{}", row["id"].as_str().unwrap());
            s.register_policy(
                &id,
                serde_json::from_value(policy.clone()).expect("power policy"),
            );
        }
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
    super::events::invalidate();
}
pub(super) fn snapshot() -> Arc<Snapshot> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}
pub(super) fn key((v, p): (u16, u16)) -> String {
    format!("{v:04X}:{p:04X}")
}
impl Config {
    pub(crate) fn inherit(mut self, base: &Self) -> Self {
        // Existing display and timing overrides predate per-product transactions.
        if self.flows.is_empty() {
            self.flows.clone_from(&base.flows);
        }
        if (self.endpoints.is_empty() && !base.endpoints.is_empty())
            || (self.wireless.is_none() && base.wireless.is_some())
        {
            if self.reports.iter().all(|k| base.reports.contains(k)) {
                self.reports.clone_from(&base.reports);
            }
            if self.endpoints.is_empty() {
                self.endpoints.clone_from(&base.endpoints)
            }
        }
        for (f, old) in self.flows.iter_mut().zip(&base.flows) {
            f.inherit_system(old);
            f.inherit_peer_layout(old);
            f.inherit_records(old);
        }
        if self.notification.is_none() {
            self.notification.clone_from(&base.notification)
        }
        if self.radio.is_none() {
            self.radio.clone_from(&base.radio)
        }
        if self.wireless.is_none() {
            self.wireless.clone_from(&base.wireless)
        }
        self
    }
}
// A hit in the immutable library borrows its config. Only personal overrides
// require a merge. Do not hold the registry lock during an HID operation.
pub(super) fn with_config<R>(id: &str, read: impl FnOnce(&Config) -> R) -> R {
    let snapshot = snapshot();
    let Some(base) = snapshot.configs.get(id) else {
        return read(&Config::default());
    };
    if let Some(c) = native::options(id)
        .map(|c| c.inherit(base))
        .filter(|c| c.compatible(base))
    {
        read(&c)
    } else {
        read(base)
    }
}
pub(super) fn config(id: &str) -> Config {
    with_config(id, Clone::clone)
}
pub(super) fn report_by_id(id: &str, name: &str) -> Option<Wire> {
    let s = snapshot();
    let base = s.wire(id, name)?;
    Some(
        native::report(id, name)
            .filter(|w| w.compatible(base))
            .unwrap_or_else(|| base.clone()),
    )
}
#[cfg(test)]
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
    with_config(&key(pair), |c| c.timeout_ms)
        .map(u64::from)
        .unwrap_or(fallback)
}
