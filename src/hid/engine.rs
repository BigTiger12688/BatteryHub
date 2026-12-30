//! One immutable snapshot for protocol templates, model parameters and system providers.
//! Personal changes are resolved by hardware key and never mutate a shared template.
mod extensions;

use super::{
    custom::native,
    models::{Protocols, Wire},
};
use crate::DeviceIcon;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, LazyLock, Mutex, RwLock},
};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<super::flow::Flow>,
    // Present only in the routing index. Use ConfigIndex::load to access
    // complete plans, including for validation, overrides and exports.
    #[serde(skip)]
    pub(super) deferred: Option<Arc<Deferred>>,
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
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Deferred {
    source: PlanSource,
    count: usize,
}
#[derive(Debug, PartialEq, Eq)]
enum PlanSource {
    Inline(std::borrow::Cow<'static, str>),
    File,
}
#[derive(Default, Deserialize)]
struct Decoded {
    #[serde(default)]
    config: Arc<Config>,
    #[serde(default)]
    templates: Protocols,
}
impl Config {
    pub fn defer_file(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.deferred = Some(Arc::new(Deferred {
            source: PlanSource::File,
            count,
        }));
    }
    pub fn compact(&mut self, raw: std::borrow::Cow<'static, str>) {
        self.deferred = Some(Arc::new(Deferred {
            source: PlanSource::Inline(raw),
            count: self.flows.len(),
        }));
        self.flows = Vec::new();
    }
    pub fn has_flows(&self) -> bool {
        self.flow_count() != 0
    }
    pub fn flow_count(&self) -> usize {
        self.deferred.as_ref().map_or(self.flows.len(), |d| d.count)
    }
    pub fn valid(&self) -> bool {
        self.deferred.is_none()
            && self.calibration.as_ref().is_none_or(|p| p.valid())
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
    fn same_endpoints(&self, base: &Self) -> bool {
        if self.endpoints.len() != base.endpoints.len() {
            return false;
        }
        // One physical collection cannot stand in for a missing sibling.
        // Keep independent endpoint order irrelevant to compatibility.
        let mut remaining: Vec<_> = base.endpoints.iter().collect();
        for endpoint in &self.endpoints {
            let Some(index) = remaining.iter().position(|e| endpoint.compatible(e)) else {
                return false;
            };
            remaining.swap_remove(index);
        }
        true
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
            && self.same_endpoints(b)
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
    pub config: Arc<Config>,
    pub shared: Option<String>,
    pub pair: Option<Pairing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<super::profile_policy::Schedule>,
}
/// The discovery index, adapters and hardware bindings refer to the same
/// immutable settings. Keep callers borrowing Config, including on hot paths.
#[derive(Clone, Default)]
pub(super) struct ConfigIndex {
    entries: BTreeMap<String, Arc<Config>>,
    // A template can be lazy even if the whole config is already present.
    // Keep offsets out of editable configs and their equality semantics.
    files: BTreeMap<String, usize>,
    decoded: Cache<Config, Arc<Decoded>>,
}

impl std::ops::Deref for ConfigIndex {
    type Target = BTreeMap<String, Arc<Config>>;
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}
impl ConfigIndex {
    pub fn load(&self, id: &str) -> Option<Arc<Config>> {
        let entry = self.entries.get(id)?;
        if entry.deferred.is_none() && !self.files.contains_key(id) {
            return Some(entry.clone());
        }
        Some(self.decode(id, entry)?.config.clone())
    }
    fn decode(&self, id: &str, entry: &Arc<Config>) -> Option<Arc<Decoded>> {
        self.decoded.read(entry, || {
            let decoded = match entry.deferred.as_ref().map(|d| &d.source) {
                Some(PlanSource::Inline(raw)) => {
                    let mut cfg = (**entry).clone();
                    cfg.flows = serde_json::from_str(raw).ok()?;
                    cfg.deferred = None;
                    Decoded {
                        config: Arc::new(cfg),
                        ..Default::default()
                    }
                }
                Some(PlanSource::File) | None => {
                    let offset = self.files.get(id)?;
                    let raw = crate::library_files::part(*offset).ok()?;
                    let decoded: Decoded = serde_json::from_str(&raw).ok()?;
                    if !decoded.config.valid()
                        || decoded.config.flows.len() != entry.flow_count()
                        || decoded.config.reports.len() != decoded.templates.len()
                        || !decoded
                            .config
                            .reports
                            .iter()
                            .all(|k| decoded.templates.contains_key(k))
                    {
                        return None;
                    }
                    decoded
                }
            };
            Some(Arc::new(decoded))
        })
    }
    pub fn shared(&self, id: &str) -> Option<&Arc<Config>> {
        self.entries.get(id)
    }
    pub fn get(&self, id: &str) -> Option<&Config> {
        self.entries.get(id).map(Arc::as_ref)
    }
}
impl std::ops::Index<&str> for ConfigIndex {
    type Output = Config;
    fn index(&self, id: &str) -> &Config {
        &self.entries[id]
    }
}
#[cfg(test)]
impl<'a> IntoIterator for &'a ConfigIndex {
    type Item = (&'a String, &'a Arc<Config>);
    type IntoIter = std::collections::btree_map::Iter<'a, String, Arc<Config>>;
    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

#[derive(Clone)]
pub(super) struct WireSource {
    pub collection: (u16, u16),
    encoded: Arc<[u8]>,
}
const CACHE_LIMIT: usize = 16;
type CacheEntries<K, V> = VecDeque<(Arc<K>, V)>;
struct Cache<K: ?Sized, V>(Mutex<CacheEntries<K, V>>);
// A local import reuses the immutable plans and offsets, never decoded data
// from another generation (a newly imported template can have the same key).
impl<K: ?Sized, V> Clone for Cache<K, V> {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl<K: ?Sized, V> Default for Cache<K, V> {
    fn default() -> Self {
        Self(Mutex::new(VecDeque::new()))
    }
}
impl<K: ?Sized, V: Clone> Cache<K, V> {
    fn read(&self, key: &Arc<K>, decode: impl FnOnce() -> Option<V>) -> Option<V> {
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(k, _)| Arc::ptr_eq(k, key)) {
            if i != 0 {
                let item = cache.remove(i).unwrap();
                cache.push_front(item);
            }
            return Some(cache[0].1.clone());
        }
        drop(cache);
        let value = decode()?;
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !cache.iter().any(|(k, _)| Arc::ptr_eq(k, key)) {
            if cache.len() == CACHE_LIMIT {
                cache.pop_back();
            }
            cache.push_front((key.clone(), value.clone()));
        }
        Some(value)
    }
}
#[derive(Clone, Default)]
struct WireCache {
    // The same template name may represent different bytes on two devices.
    // Keys are interned per snapshot. No cache entry survives activation.
    sources: BTreeSet<Arc<[u8]>>,
    decoded: Cache<[u8], Wire>,
}
impl WireCache {
    fn intern(&mut self, wire: Wire) -> WireSource {
        let bytes = serde_json::to_vec(&wire).expect("protocol serialization");
        let encoded = self
            .sources
            .get(bytes.as_slice())
            .cloned()
            .unwrap_or_else(|| {
                let bytes: Arc<[u8]> = bytes.into();
                self.sources.insert(bytes.clone());
                bytes
            });
        WireSource {
            collection: wire.collection,
            encoded,
        }
    }
    fn load(&self, source: &WireSource) -> Wire {
        self.decoded
            .read(&source.encoded, || {
                serde_json::from_slice(&source.encoded).ok()
            })
            .expect("serialized protocol")
    }
}

#[derive(Clone)]
pub(super) struct LocalOrigin {
    pub name: String,
    pub icon: Option<DeviceIcon>,
    pub override_key: String,
    pub also_supplied: bool,
}

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    schedules: std::sync::OnceLock<Arc<super::profile_policy::Registry>>,
    pub local: BTreeMap<String, LocalOrigin>,
    pub power_policies: BTreeMap<String, crate::energy::PowerPolicy>,
    pub adapters: BTreeMap<String, Adapter>,
    pub configs: ConfigIndex,
    pub discovery: Vec<String>,
    pub serial_index: BTreeMap<u16, String>,
    pub audio_index: BTreeMap<u8, String>,
    // New exact BLE routes are looked up by name. Only the small set of
    // existing prefix routes needs to be considered for every controller.
    pub controller_names: BTreeMap<String, String>,
    controller_prefixes: BTreeMap<String, String>,
    pub shared: BTreeMap<String, String>,
    // Fallback for discovery probes without a known hardware ID.
    pub protocols: BTreeMap<String, WireSource>,
    pub per_device: BTreeMap<String, BTreeMap<String, WireSource>>,
    wires: WireCache,
}
impl Snapshot {
    pub(super) fn schedules(&self) -> &Arc<super::profile_policy::Registry> {
        self.schedules
            .get_or_init(|| Arc::new(super::profile_policy::Registry::build(self)))
    }
    pub fn override_key<'a>(&'a self, id: &'a str) -> &'a str {
        self.local.get(id).map_or(id, |origin| &origin.override_key)
    }

    // A local rule only installs the selected ID. It must never become a
    // fallback protocol or supply a global discovery route for another ID.
    pub fn install_local(
        &mut self,
        id: &str,
        origin: LocalOrigin,
        config: Arc<Config>,
        templates: &Protocols,
        policy: Option<crate::energy::PowerPolicy>,
        shared: Option<&String>,
    ) {
        self.schedules.take();
        self.adapters.remove(id);
        self.configs.files.remove(id);
        self.configs.entries.insert(id.to_owned(), config);
        self.power_policies.remove(id);
        self.register_policy(id, policy);
        self.shared.remove(id);
        if let Some(group) = shared {
            self.shared.insert(id.to_owned(), group.clone());
        }
        self.per_device.remove(id);
        if !templates.is_empty() {
            self.per_device.insert(
                id.to_owned(),
                templates
                    .iter()
                    .map(|(name, wire)| (name.clone(), self.wires.intern(wire.clone())))
                    .collect(),
            );
        }
        self.local.insert(id.to_owned(), origin);
    }
    pub fn declares_collection(&self, id: &str, collection: (u16, u16)) -> bool {
        self.per_device
            .get(id)
            .is_some_and(|wires| wires.values().any(|w| w.collection == collection))
            || (self.configs.get(id).is_some_and(|cfg| cfg.has_flows())
                && self.configs.load(id).is_some_and(|cfg| {
                    cfg.flows
                        .iter()
                        .any(|flow| flow.declares_collection(collection.0, collection.1))
                }))
    }
    pub fn register_policy(&mut self, id: &str, policy: Option<crate::energy::PowerPolicy>) {
        if let Some(value) = policy {
            self.power_policies.insert(id.to_owned(), value);
        }
    }
    pub fn register(&mut self, id: &str, templates: Protocols) {
        let mut refs = BTreeMap::new();
        for (name, wire) in templates {
            let source = self.wires.intern(wire);
            self.protocols
                .entry(name.clone())
                .or_insert_with(|| source.clone());
            refs.insert(name, source);
        }
        if !refs.is_empty() {
            self.per_device.insert(id.to_owned(), refs);
        }
    }
    pub fn register_headers(
        &mut self,
        id: &str,
        collections: BTreeMap<String, String>,
        offset: usize,
    ) -> Result<(), String> {
        self.configs.files.insert(id.to_owned(), offset);
        let mut refs = BTreeMap::new();
        for (name, pair) in collections {
            let source = WireSource {
                collection: super::models::pair(&pair).ok_or("设备库格式无效")?,
                encoded: Arc::from([]),
            };
            self.protocols
                .entry(name.clone())
                .or_insert_with(|| source.clone());
            refs.insert(name, source);
        }
        if !refs.is_empty() {
            self.per_device.insert(id.to_owned(), refs);
        }
        Ok(())
    }
    pub fn wire(&self, id: &str, name: &str) -> Option<Wire> {
        let source = self.per_device.get(id)?.get(name)?;
        if source.encoded.is_empty() {
            let entry = self.configs.shared(id)?;
            let data = self.configs.decode(id, entry)?;
            return data
                .templates
                .get(name)
                .filter(|w| w.collection == source.collection)
                .cloned();
        }
        Some(self.wires.load(source))
    }
    #[cfg(test)]
    pub fn fallback(&self, name: &str) -> Wire {
        let src = &self.protocols[name];
        let (id, _) = self
            .per_device
            .iter()
            .find(|(_, m)| {
                m.get(name)
                    .is_some_and(|v| Arc::ptr_eq(&v.encoded, &src.encoded))
            })
            .unwrap();
        self.wire(id, name).unwrap()
    }
    pub fn insert(
        &mut self,
        id: &str,
        c: &mut Arc<Config>,
        shared: Option<String>,
        compact: impl FnOnce(&mut Arc<Config>) -> Result<(), String>,
    ) -> Result<(), String> {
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
            if let Some(src) = f.source()
                && src.transport == "gatt"
                && src.audio.is_none()
            {
                if src.named_controller() {
                    for name in &src.names {
                        if self
                            .controller_names
                            .insert(name.clone(), id.to_owned())
                            .is_some()
                        {
                            return Err(format!("设备库蓝牙名称重复 {id}"));
                        }
                    }
                } else if !src.prefix.trim().is_empty() {
                    self.controller_prefixes
                        .insert(id.to_owned(), src.prefix.clone());
                }
            }
            if let Some(a) = f.source().and_then(|s| s.audio.as_ref()) {
                let std::collections::btree_map::Entry::Vacant(slot) =
                    self.audio_index.entry(a.rank)
                else {
                    return Err(format!("设备库音频规则优先级重复 {id}"));
                };
                slot.insert(id.into());
            }
        }
        if !c.valid() || self.configs.contains_key(id) {
            return Err(format!("设备库规则无效 {id}"));
        }
        compact(c)?;
        self.configs.entries.insert(id.to_string(), c.clone());
        Ok(())
    }
    #[cfg(test)]
    fn check_against(&self, base: &Self) -> bool {
        self.admit(base, &BTreeSet::new(), &BTreeSet::new())
    }
    // Probe an individual newly declared route without opening its device
    // or modifying the active snapshot. Global collisions still fail closed.
    pub(super) fn supports_route(
        id: &str,
        mut cfg: Arc<Config>,
        templates: Protocols,
        shared: Option<String>,
        adapter: Option<Adapter>,
    ) -> bool {
        let mut candidate = Self::default();
        candidate.register(id, templates);
        if candidate.insert(id, &mut cfg, shared, |_| Ok(())).is_err() {
            return false;
        }
        if let Some(a) = adapter {
            candidate.adapters.insert(id.to_string(), a);
        }
        candidate.extension(id, &cfg, &BASE)
    }
    pub fn check_update(&self, changes: &BTreeSet<String>, withdrawn: &BTreeSet<String>) -> bool {
        self.admit(&BASE, changes, withdrawn)
    }
    fn admit(&self, base: &Self, changes: &BTreeSet<String>, withdrawn: &BTreeSet<String>) -> bool {
        let revised = |id: &String| {
            changes.contains(id)
                && self
                    .configs
                    .load(id)
                    .is_some_and(|c| self.extension(id, &c, base))
        };
        self.bluetooth_routes_preserved(base) && self.adapters
            .keys()
            .all(|id| base.adapters.contains_key(id) || !base.configs.contains_key(id) || revised(id))
            // An additional exact receiver may join a group, but cannot
            // change the grouping of any previously shipped product.
            && base.shared.iter().all(|(id, group)| withdrawn.contains(id) || self.shared.get(id) == Some(group))
            && self.shared.iter().all(|(id, name)| {
                base.shared.contains_key(id)
                    || (!base.configs.contains_key(id)
                        && self.adapters.get(id).and_then(|a| a.shared.as_ref()) == Some(name))
            })
            && base.adapters.iter().all(|(id, a)| {
                withdrawn.contains(id) || revised(id) || self.adapters.get(id).is_some_and(|v| {
                    v.adapter == a.adapter
                        && v.pair == a.pair
                        && v.poll == a.poll
                        && !v.name.trim().is_empty()
                        && v.name.chars().count() <= 96
                        && !v.name.chars().any(char::is_control)
                })
            })
            && self.configs.keys().all(|k| {
                let Some(c) = self.configs.load(k) else {
                    return false;
                };
                c.reports.len() == self.per_device.get(k).map_or(0, BTreeMap::len)
                    && base.configs.load(k).map_or_else(
                        // An unreadable bundled rule still owns its ID. Do
                        // not validate a replacement as a brand new route.
                        || !base.configs.contains_key(k) && self.extension(k, &c, base),
                        |b| {
                            revised(k) || c.compatible(&b)
                                && c.reports.iter().all(|t| {
                                    self.wire(k, t)
                                        .zip(base.wire(k, t))
                                        .is_some_and(|(w, b)| w.same_layout(&b))
                                })
                        },
                    )
            })
    }
}
pub(super) static BASE: LazyLock<Arc<Snapshot>> =
    LazyLock::new(super::custom::catalog::base_snapshot);
static ACTIVE: LazyLock<RwLock<Arc<Snapshot>>> = LazyLock::new(|| RwLock::new(BASE.clone()));
pub(super) fn install_update(s: Arc<Snapshot>, changed: &BTreeSet<String>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = s;
    if !changed.is_empty() {
        super::events::invalidate_rules(changed);
    }
}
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
    let Some(base) = snapshot.configs.load(id) else {
        return read(&Config::default());
    };
    read(effective(id, &base).as_ref())
}
pub(in crate::hid) fn effective<'a>(id: &str, base: &'a Config) -> std::borrow::Cow<'a, Config> {
    native::options(id)
        .map(|c| c.inherit(base))
        .filter(|c| c.compatible(base))
        .map_or(std::borrow::Cow::Borrowed(base), std::borrow::Cow::Owned)
}
pub(super) fn config(id: &str) -> Config {
    with_config(id, Clone::clone)
}
pub(super) fn report_by_id(id: &str, name: &str) -> Option<Wire> {
    let s = snapshot();
    let base = s.wire(id, name)?;
    Some(
        native::report(id, name)
            .filter(|w| w.compatible(&base))
            .unwrap_or(base),
    )
}
#[cfg(test)]
pub(super) fn report(pair: (u16, u16), name: &str) -> Wire {
    let snapshot = snapshot();
    let base = snapshot
        .wire(&key(pair), name)
        .unwrap_or_else(|| snapshot.fallback(name));
    native::report(&key(pair), name)
        .filter(|w| w.compatible(&base))
        .unwrap_or(base)
}
pub(super) fn timeout(pair: (u16, u16), fallback: u64) -> u64 {
    with_config(&key(pair), |c| c.timeout_ms)
        .map(u64::from)
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_collection_updates_preserve_each_distinct_receiver_route_once() {
        let base = BASE.configs.load("3434:08A0").unwrap();
        assert_eq!(base.endpoints.len(), 2);
        let mut next = (*base).clone();
        next.endpoints.reverse();
        assert!(next.compatible(&base));
        next.endpoints[1] = next.endpoints[0].clone();
        assert!(!next.compatible(&base));
        next.endpoints.pop();
        assert!(!next.compatible(&base));
        next.endpoints = base.endpoints.clone();
        next.endpoints.push(next.endpoints[0].clone());
        assert!(!next.compatible(&base));
    }
    #[test]
    fn unavailable_base_rule_cannot_be_reclassified_as_a_new_extension() {
        let mut proposed = Snapshot::default();
        let mut installed = Snapshot::default();
        let id = "F978:10EF";
        let mut adapter = BASE.adapters["1038:230A"].clone();
        adapter.id = id.to_owned();
        adapter.config = BASE.configs.load("1038:230A").unwrap();
        proposed
            .configs
            .entries
            .insert(id.into(), adapter.config.clone());
        proposed.adapters.insert(id.into(), adapter.clone());
        assert!(proposed.check_against(&installed));
        installed.adapters.insert(id.into(), adapter.clone());
        let mut missing = Config::default();
        missing.defer_file(adapter.config.flow_count());
        installed
            .configs
            .entries
            .insert(id.into(), Arc::new(missing));
        assert!(installed.configs.load(id).is_none());
        assert!(!proposed.check_against(&installed));
        installed.configs.entries.insert(id.into(), adapter.config);
        assert!(proposed.check_against(&installed));
    }

    #[test]
    fn flow_cache_eviction_does_not_change_any_original_configuration() {
        #[derive(Deserialize)]
        struct Original {
            id: Option<String>,
            product: Option<String>,
            config: Option<Config>,
            #[serde(default)]
            templates: Protocols,
        }
        #[derive(Deserialize)]
        struct Document<'a> {
            #[serde(borrow)]
            rules: Vec<&'a serde_json::value::RawValue>,
        }
        let doc: Document = serde_json::from_slice(crate::library_files::bundled()).unwrap();
        let mut configs = ConfigIndex::default();
        configs.entries.clone_from(&BASE.configs.entries);
        configs.files.clone_from(&BASE.configs.files);
        let mut first = None;
        for raw in doc.rules {
            let entry: Original = serde_json::from_str(raw.get()).unwrap();
            let Some(original) = entry.config else {
                continue;
            };
            let id = entry.product.or(entry.id).unwrap();
            let header = configs.get(&id).unwrap();
            assert_eq!(header.flow_count(), original.flows.len(), "{id}");
            if original.flows.is_empty() {
                assert_eq!(header, &original, "{id}");
                assert!(header.compatible(&original), "{id}");
            }
            let loaded = configs.load(&id).unwrap();
            assert_eq!(*loaded, original, "{id}");
            for (name, wire) in entry.templates {
                assert_eq!(BASE.wire(&id, &name), Some(wire), "{id}/{name}");
            }
            if header.deferred.is_some() {
                assert!(Arc::ptr_eq(&loaded, &configs.load(&id).unwrap()));
                first.get_or_insert((id, loaded));
            }
        }
        assert_eq!(configs.decoded.0.lock().unwrap().len(), CACHE_LIMIT);
        let (id, held) = first.unwrap();
        let reloaded = configs.load(&id).unwrap();
        assert_eq!(held, reloaded);
        assert!(!Arc::ptr_eq(&held, &reloaded));
    }

    #[test]
    fn protocol_cache_shares_identical_bytes_and_reloads_evicted_variants() {
        let mut library = Snapshot::default();
        let original = BASE.wire("3434:D030", "QMK").unwrap();
        for id in ["a", "b"] {
            library.register(id, BTreeMap::from([("QMK".into(), original.clone())]));
        }
        assert_eq!(library.wires.sources.len(), 1);
        assert!(library.wires.decoded.0.lock().unwrap().is_empty());
        assert_eq!(library.wire("a", "QMK").unwrap(), original);
        assert_eq!(library.wire("b", "QMK").unwrap(), original);
        assert_eq!(library.wires.decoded.0.lock().unwrap().len(), 1);

        for i in 0..CACHE_LIMIT + 2 {
            let id = i.to_string();
            let mut variant = original.clone();
            variant.request.push(i as u8);
            library.register(&id, BTreeMap::from([("QMK".into(), variant.clone())]));
            assert_eq!(library.wire(&id, "QMK").unwrap(), variant);
        }
        assert_eq!(library.wires.decoded.0.lock().unwrap().len(), CACHE_LIMIT);
        assert_eq!(library.wire("a", "QMK").unwrap(), original);
        assert_eq!(library.wire("b", "QMK").unwrap(), original);
        assert_eq!(library.wires.decoded.0.lock().unwrap().len(), CACHE_LIMIT);
        assert!(library.wire("unknown", "QMK").is_none());
    }
}
