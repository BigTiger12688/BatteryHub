//! Custom USB profiles. Discovery reads descriptors only. Complete vendor reports require a scoped capture binding.
use super::profile_policy;
use super::{Device, DeviceInfo, HidApi, endpoints, matched, product, safety::blocked};
use crate::energy::PowerPolicy;
use crate::idle::QueryPlan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    os::windows::io::{AsRawHandle, OwnedHandle},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
mod assistant;
pub(crate) use assistant::capture::{CaptureBinding, USB_MAX_MS, UsbProgress, captured_test};
pub use assistant::capture::{
    capture_device, device_reports, device_send, device_targets, finish_detail_capture,
    resolve_device, usb_status,
};
pub(super) mod catalog;
pub(crate) mod flow;
mod lab;
mod layout;
pub mod native;
mod portable;
pub(crate) mod sequence;
mod support_trial;
mod transaction;
pub(crate) use catalog::community::refresh_local;
pub(crate) use catalog::{Prepared, activate_library, prepare_index};
pub use catalog::{library_report, validate_library};
use layout::{Battery, Connection, Flag};
use transaction::{ExtraReport, Query};

type Result<T> = std::result::Result<T, String>;
type Product = (u16, u16);
const MAX_PROFILES: usize = 64;
const MAX_IMPORT: usize = 64 * 1024;
const MAX_STORE: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Profile {
    name: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<crate::DeviceIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calibration: Option<crate::battery::options::Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    power_policy: Option<PowerPolicy>,
    interval_sec: u32,
    source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Source {
    Feature(Layout),
    Input(Layout),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Layout {
    // An explicit, exact library identity is required to supersede a shipped
    // binding. It never carries approval for the command or enables the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library_rule: Option<String>,
    #[serde(deserialize_with = "portable::number")]
    vid: u16,
    #[serde(deserialize_with = "portable::number")]
    pid: u16,
    #[serde(deserialize_with = "portable::number")]
    usage_page: u16,
    #[serde(deserialize_with = "portable::number")]
    usage: u16,
    #[serde(deserialize_with = "portable::number")]
    report_id: u8,
    length: u16,
    #[serde(default)]
    #[serde(deserialize_with = "portable::bytes")]
    prefix: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "portable::bytes")]
    prefix_mask: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connection: Option<Connection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query: Option<Query>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reports: Vec<ExtraReport>,
    // Each report carries either a single scalar or a named group of fields.
    // Keep both forms strict without serde(flatten), which would lose unknown
    // field rejection in signed rules and profile imports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "portable::optional_mask")]
    mask: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charge: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voltage: Option<layout::Voltage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    low: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    full: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    batteries: Option<Vec<Battery>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    enabled: bool,
    profile: Profile,
}

pub(super) fn valid_label(s: &str, limit: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= limit
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

impl Profile {
    fn layout(&self) -> &Layout {
        match &self.source {
            Source::Feature(f) | Source::Input(f) => f,
        }
    }

    fn scheduled_read(&self, id: &str) -> bool {
        matches!(self.source, Source::Feature(_))
            || self.layout().active_reads()
            || crate::energy::uses_input_snapshot(&format!("custom:{id}"))
    }
    fn cadence(&self, id: &str, plan: &QueryPlan) -> Duration {
        let normal = Duration::from_secs(self.interval_sec.into());
        if self.scheduled_read(id) {
            // Extending a stateful session beyond its keep-alive would
            // force another initialization. Retain its negotiated cadence.
            if self.layout().session_polls().is_some() {
                return normal;
            }
            let policy = if id.starts_with("official-") {
                native::power_policy(id).or(self.power_policy)
            } else {
                self.power_policy
            };
            let key = format!("custom:{id}");
            let policy = policy.unwrap_or_default();
            // A stable charge has its own bounded deadline. Keep it out of
            // the longer idle and profile backoffs, even after a rule edit.
            if let Some(gap) = plan.charge_gap(&key, normal) {
                return if policy.mode == crate::energy::Mode::Adaptive
                    && !super::traffic::is_passive(&key, policy)
                {
                    gap
                } else {
                    normal
                };
            }
            if plan.exempt(&key) {
                return normal;
            }
            let regular = plan.for_policy(&key, normal, policy);
            if self.layout().active_reads() || matches!(self.source, Source::Feature(_)) {
                regular.max(super::traffic::profile_gap(&key, normal, policy))
            } else {
                regular
            }
        } else {
            normal
        }
    }

    fn due(&self, id: &str, plan: &QueryPlan, elapsed: Duration) -> bool {
        let base = Duration::from_secs(self.interval_sec.into());
        let interval = self.cadence(id, plan);
        if self.scheduled_read(id) {
            let key = format!("custom:{id}");
            crate::energy::cadence(&key, base, interval);
            if elapsed >= base && elapsed < interval {
                crate::energy::deferred(&key, base);
            }
        }
        elapsed >= interval
    }
    fn ids(&self) -> (u16, u16) {
        let f = self.layout();
        (f.vid, f.pid)
    }

    // Personal files made before the library gained this receiver have no
    // libraryRule. Match the vendor collection as well as both hardware IDs.
    // This only supplies the missing binding, never command approval or bytes.
    fn match_new_binding(&mut self, snapshot: &super::engine::Snapshot) {
        let pair = self.ids();
        let layout = match &mut self.source {
            Source::Input(layout) | Source::Feature(layout) => layout,
        };
        if layout.library_rule.is_some()
            || layout.usage_page < 0xff00
            || layout.usage == 0
            || profile_policy::reserved(pair)
            || snapshot.schedules().inputs.contains_key(&pair)
        {
            return;
        }
        let key = super::engine::key(pair);
        if snapshot.configs.contains_key(&key)
            && snapshot.declares_collection(&key, (layout.usage_page, layout.usage))
        {
            layout.library_rule = Some(key);
        }
    }

    // A previously saved personal reader owns its own report, even when a
    // new exact entry targets a sibling collection on the same receiver.
    // Record the conflict for routing, preserving the original endpoint,
    // command, enabled state and the user's device/history key.
    fn retain_personal_target(&mut self, snapshot: &super::engine::Snapshot) {
        let pair = self.ids();
        let key = super::engine::key(pair);
        let layout = self.layout();
        if layout.library_rule.is_some()
            || layout.usage_page < 0xff00
            || layout.usage == 0
            || !snapshot.configs.contains_key(&key)
            || profile_policy::reserved(pair)
        {
            return;
        }
        if let Some(driver) = snapshot.schedules().inputs.get(&pair)
            && layout.matches_shape(driver)
            && layout
                .query
                .as_ref()
                .is_some_and(|q| q.bytes == driver.output)
        {
            return;
        }
        let (Source::Input(layout) | Source::Feature(layout)) = &mut self.source;
        layout.library_rule = Some(key);
    }

    // Never let restoring a factory template make a saved decoder invalid.
    // Non-factory commands use the existing explicit personal binding. The
    // factory request keeps the shared transport and stable history key.
    fn pin_edited_request(&mut self) -> bool {
        let Source::Input(layout) = &mut self.source else {
            return false;
        };
        let Some(driver) = layout.shared_shape() else {
            return false;
        };
        if layout
            .query
            .as_ref()
            .is_none_or(|q| q.bytes == driver.output)
        {
            return false;
        }
        layout.library_rule = Some(super::engine::key(driver.product));
        true
    }

    fn validate(&self) -> Result<()> {
        if !valid_label(&self.name, 64) {
            return Err("名称需为 1 至 64 个字符，不能含控制字符".into());
        }
        if !matches!(
            self.kind.as_str(),
            "mouse"
                | "keyboard"
                | "headset"
                | "gamepad"
                | "microphone"
                | "speaker"
                | "phone"
                | "other"
        ) {
            return Err("设备类型无效".into());
        }
        if !(3..=3600).contains(&self.interval_sec) {
            return Err("轮询间隔应为 3 至 3600 秒".into());
        }
        let voltage_only = self
            .calibration
            .as_ref()
            .is_some_and(|o| o.reported_level == crate::battery::options::GaugeKind::VoltageOnly);
        if let Some(opt) = &self.calibration
            && (!opt.valid()
                || (matches!(
                    opt.preferred_source,
                    crate::battery::options::Preferred::VoltageCurve
                ) || opt.reported_level == crate::battery::options::GaugeKind::VoltageOnly)
                    && (opt.curve.is_none() || !self.layout().has_voltage()))
        {
            return Err("配置格式错误".into());
        }
        if self.layout().voltage_field_only() != voltage_only {
            return Err("配置格式错误".into());
        }
        self.layout().validate()?;
        self.validate_plan()
    }

    // A personal edit cannot replace the target, queries, report layout or decoder.
    fn personalized(&self, data: &Value) -> Result<Self> {
        if data["original"] != json!(self) {
            return Err("候选结果已变化，请重新核对。".into());
        }
        let mut next = self.clone();
        if let Some(policy) = data.get("powerPolicy") {
            next.power_policy =
                serde_json::from_value(policy.clone()).map_err(|_| "配置格式错误")?;
        }
        if let Some(opt) = data.get("calibration") {
            next.calibration = serde_json::from_value(opt.clone()).map_err(|_| "配置格式错误")?;
        }
        next.name = data["name"].as_str().unwrap_or_default().trim().into();
        next.icon = serde_json::from_value(data["icon"].clone()).map_err(|_| "设备图标无效")?;
        next.interval_sec = serde_json::from_value(data["intervalSec"].clone())
            .map_err(|_| "轮询间隔应为 3 至 3600 秒")?;
        let names: Vec<String> = serde_json::from_value(data["parts"].clone())
            .map_err(|_| "设备部件与本次比对不一致")?;
        let (Source::Input(layout) | Source::Feature(layout)) = &mut next.source;
        let parts = layout.batteries.as_deref_mut().unwrap_or_default();
        if names.len() != parts.len() {
            return Err("设备部件与本次比对不一致".into());
        }
        for (part, name) in parts.iter_mut().zip(names) {
            part.rename(name.trim());
        }
        next.validate()?;
        Ok(next)
    }

    fn via(&self) -> &'static str {
        if let Some(driver) = self.layout().shared_input() {
            return driver.via;
        }
        match self.layout().connection {
            Some(Connection::Receiver) => super::WIRELESS,
            Some(Connection::Usb) => "USB HID",
            None if matches!(self.source, Source::Input(_)) => "HID Input",
            None => "HID Feature",
        }
    }

    fn decode(&self, id: &str, packet: &[u8]) -> Result<Device> {
        self.decode_set(id, &[packet])
    }

    fn decode_set(&self, id: &str, packets: &[impl AsRef<[u8]>]) -> Result<Device> {
        let f = self.layout();
        let mut device = Device {
            key: format!("custom:{id}"),
            calibration: self.calibration.clone().map(std::sync::Arc::new),
            kind: self.kind.clone(),
            input_id: Some(self.ids()),
            icon: self.icon,
            name: self.name.trim().into(),
            via: self.via().into(),
            detail: format!("{:04X}:{:04X}", f.vid, f.pid),
            ..Default::default()
        };
        if let Some(driver) = f.shared_input()
            && !matches!(packets, [p] if driver.valid_frame(p.as_ref()))
        {
            return Err("报告长度、报告 ID 或固定前缀不匹配".into());
        }
        if let [packet] = packets {
            f.decode(packet.as_ref(), &mut device)?;
        } else {
            f.decode_set(packets, &mut device)?;
        }
        if self
            .calibration
            .as_ref()
            .is_some_and(|o| o.reported_level == crate::battery::options::GaugeKind::VoltageOnly)
        {
            let p = crate::hid::models::device_power(&device);
            device.voltage_only = true;
            if device.batteries.is_empty() {
                device.percent = p
                    .estimate(device.millivolts)
                    .ok_or("原始电量超出量程，已丢弃读数")?;
            } else {
                for c in &mut device.batteries {
                    if c.online && c.millivolts > 0 {
                        c.percent = p.estimate(c.millivolts).unwrap_or(-1);
                    }
                }
                device.summarize_batteries();
            }
        }
        Ok(device)
    }
}

pub(crate) fn personalized(profile: &Value, data: &Value) -> Result<Value> {
    let base = parse_profile(&json!({"profile":profile}))?;
    Ok(json!(base.personalized(data)?))
}

fn require_reading(d: &Device) -> Result<()> {
    if d.live() {
        Ok(())
    } else {
        Err("没有有效的在线部件读数，请唤醒设备后重试".into())
    }
}

/// Identical matching for transport, offline replay and USB evidence.
pub(crate) fn prefix_matches(data: &[u8], prefix: &[u8], mask: &[u8]) -> bool {
    data.len() >= prefix.len()
        && (mask.is_empty() || mask.len() == prefix.len())
        && prefix
            .iter()
            .enumerate()
            .all(|(i, &byte)| data[i] & mask.get(i).copied().unwrap_or(255) == byte)
}

fn accepts_product(vid: u16, pid: u16) -> bool {
    !matches!(vid, 0 | 0xffff)
        && !matches!(pid, 0 | 0xffff)
        && !profile_policy::reserved((vid, pid))
        && !matched(vid, pid)
}

pub(crate) fn calibration_replay(profile: &Value, frames: &Value) -> Result<Value> {
    let p = parse_profile(&json!({"profile":profile}))?;
    let mut tracker = crate::battery::Tracker::default();
    let mut previous = 0;
    let mut results = Vec::new();
    let mut last_key = None::<String>;
    for frame in frames
        .as_array()
        .filter(|f| (1..=256).contains(&f.len()))
        .ok_or("配置格式错误")?
    {
        let now = frame["time"]
            .as_i64()
            .filter(|n| *n > previous && *n <= 4102444800)
            .ok_or("配置格式错误")?;
        previous = now;
        if let Some(event) = frame.get("event") {
            let key = last_key.as_deref().ok_or("配置格式错误")?;
            if frame.get("hex").is_some() {
                return Err("配置格式错误".into());
            }
            match event.as_str() {
                Some("sleep") => tracker.study.pause(key, true),
                Some("offline") => tracker.forget(key),
                _ => return Err("配置格式错误".into()),
            }
            results.push(json!({"time":now,"event":event}));
            continue;
        }
        let mut d = p.decode_set("replay", &packets(&frame["hex"])?)?;
        last_key = Some(d.key.clone());
        let raw = (d.live() && d.level.is_empty() && !d.voltage_only).then_some(d.percent);
        tracker.adjust(&mut d, now);
        results.push(json!({"time":now,"reported":raw.filter(|_|!d.voltage_only),"parts":tracker.study.replay_inputs(&d.key,now),"display":d.live().then_some(d.percent),"mv":d.millivolts}));
    }
    Ok(json!({"hardwareRead":false,"saved":false,"results":results,"study":tracker.study.report()}))
}

fn packets(value: &Value) -> Result<Vec<Vec<u8>>> {
    match value {
        Value::Array(items) if (1..=8).contains(&items.len()) => items
            .iter()
            .map(|v| packet(v.as_str().unwrap_or_default()))
            .collect(),
        Value::String(text) => Ok(vec![packet(text)?]),
        _ => Err("请按配置顺序提供 1 至 8 份报告".into()),
    }
}

fn packet(text: &str) -> Result<Vec<u8>> {
    if text.len() > 1024
        || !text
            .bytes()
            .all(|b| b.is_ascii_whitespace() || b.is_ascii_hexdigit())
    {
        return Err("请输入最多 256 字节的十六进制报告".into());
    }
    let digits: Vec<_> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let (pairs, rest) = digits.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() || pairs.len() > 256 {
        return Err("每个字节需输入两位十六进制数".into());
    }
    pairs
        .iter()
        .map(|b| {
            u8::from_str_radix(std::str::from_utf8(b).unwrap_or(""), 16)
                .map_err(|_| "报告中含无效的十六进制字符".to_string())
        })
        .collect()
}

// Keep profile approval separate from imported JSON. No import accepts storage
// records, enabled flags, opaque IDs or previous verification state.
#[derive(Default)]
struct State {
    sessions: BTreeMap<String, transaction::Session>,
    records: Vec<Record>,
    verified: BTreeSet<String>,
    cache: BTreeMap<String, (Instant, Device)>,
    pending: BTreeMap<Product, assistant::Tested>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
fn with_state<T>(f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let mut guard = STATE.lock().map_err(|_| "配置暂不可用")?;
    if guard.is_none() {
        let initial = load()?;
        publish_overrides(&initial.records);
        *guard = Some(initial);
    }
    f(guard.as_mut().ok_or("无法访问自定义设备配置")?)
}

// A saved draft excludes experimental discovery, but must not silence an
// exact library reader. An active shared decoder still needs its transport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Claim {
    #[default]
    Vacant,
    Saved,
    Active,
    Replacement,
}
impl Claim {
    fn blocks_auxiliary(self) -> bool {
        matches!(self, Self::Active | Self::Replacement)
    }
}

#[derive(Default)]
struct Overrides {
    targets: BTreeMap<Product, Claim>,
    personal: BTreeMap<String, PowerPolicy>,
    shared: BTreeMap<Product, String>,
}
impl Overrides {
    fn from_records(records: &[Record]) -> Self {
        let mut index = Self::default();
        for r in records {
            let p = &r.profile;
            let claim = index.targets.entry(p.ids()).or_insert(Claim::Saved);
            if !r.enabled {
                continue;
            }
            *claim = if p.layout().library_rule.is_some() {
                Claim::Replacement
            } else {
                Claim::Active
            };
            let policy = p.power_policy.unwrap_or_default();
            if p.layout().shared_input().is_some() {
                index.shared.insert(p.ids(), r.id.clone());
            }
            index.personal.insert(r.id.clone(), policy);
        }
        index
    }
    fn claim(&self, pair: Product) -> Claim {
        self.targets.get(&pair).copied().unwrap_or_default()
    }
    fn personal_id<'a>(&'a self, d: &'a Device) -> Option<&'a str> {
        if let Some(id) = d.key.strip_prefix("custom:") {
            return self.personal.contains_key(id).then_some(id);
        }
        if d.library_id.is_none() && d.usb_id.is_some() && super::scheduled::scheduled_key(&d.key) {
            return self.shared.get(&d.usb_id?).map(String::as_str);
        }
        None
    }
    fn policy(&self, d: &Device) -> Option<PowerPolicy> {
        self.personal.get(self.personal_id(d)?).copied()
    }
}
static OWNED: std::sync::RwLock<Option<Overrides>> = std::sync::RwLock::new(None);

fn publish_overrides(records: &[Record]) {
    let index = Overrides::from_records(records);
    let mut published = OWNED.write().unwrap_or_else(|e| e.into_inner());
    native::invalidate();
    *published = Some(index);
}

/// Return the public rule selector used by monitorPolicy, never an HID path.
pub(crate) fn power_rule(d: &Device) -> Option<String> {
    if let Ok(index) = OWNED.read()
        && let Some(id) = index.as_ref().and_then(|i| i.personal_id(d))
    {
        return Some(format!("custom:{id}"));
    }
    native::rule_id(d).map(str::to_owned)
}

/// Resolve a known rule before the first reading without opening the profile store.
pub(crate) fn policy_for_id(id: &str) -> Option<PowerPolicy> {
    if let Some(key) = id.strip_prefix("custom:") {
        return OWNED.read().ok()?.as_ref()?.personal.get(key).copied();
    }
    native::power_policy(id)
}

/// A scheduled receiver keeps its hardware key even when a personal decoder
/// owns it. Never apply that decoder's policy to another endpoint sharing IDs.
pub fn power_policy(d: &Device) -> PowerPolicy {
    if let Ok(index) = OWNED.read()
        && let Some(policy) = index.as_ref().and_then(|i| i.policy(d))
    {
        return policy;
    }
    native::rule_id(d)
        .and_then(policy_for_id)
        .unwrap_or_default()
}
// This index is kept separate from STATE: polling a USB interface must never
// acquire the profile store lock while a transaction is in progress.
fn claim(pair: Product) -> Option<Claim> {
    if *SAMPLING.lock().ok()? == Some(pair) {
        return Some(Claim::Replacement);
    }
    let selected = || OWNED.read().ok()?.as_ref().map(|index| index.claim(pair));
    if let Some(active) = selected() {
        return Some(active);
    }
    with_state(|_| Ok(())).ok()?;
    selected()
}
pub(super) fn replaced(pair: Product) -> bool {
    claim(pair) == Some(Claim::Replacement)
}
// Only for a verified exact product route. A missing index must never enable
// extra requests, including while the personal store is unavailable.
pub(super) fn blocks_auxiliary(pair: Product) -> bool {
    claim(pair).is_none_or(Claim::blocks_auxiliary)
}

fn check_records(records: &[Record]) -> Result<()> {
    if records.len() > MAX_PROFILES {
        return Err("最多保存 64 个设备".into());
    }
    let mut ids = BTreeSet::new();
    let mut products = BTreeSet::new();
    for r in records {
        // A signed catalog is loaded after the personal store. An exact
        // binding added by a downloaded catalog can therefore be temporarily
        // unavailable. Validate the independent layout, but retain the binding
        // on the real record so open_report still requires the actual target.
        let pair = r.profile.ids();
        if let Some(id) = &r.profile.layout().library_rule
            && *id == super::engine::key(pair)
            && !super::engine::snapshot().configs.contains_key(id)
            && accepts_product(pair.0, pair.1)
        {
            let mut standalone = r.profile.clone();
            let (Source::Input(layout) | Source::Feature(layout)) = &mut standalone.source;
            layout.library_rule = None;
            standalone.validate()?;
        } else {
            r.profile.validate()?;
        }
        if r.id.len() > 32
            || r.id.is_empty()
            || !r.id.bytes().all(|b| b.is_ascii_hexdigit())
            || !ids.insert(&r.id)
        {
            return Err("设备标识无效或重复".into());
        }
        if r.enabled && !products.insert(r.profile.ids()) {
            return Err("该 VID:PID 已有启用的配置，请先停用原设备".into());
        }
    }
    Ok(())
}

fn load() -> Result<State> {
    let file = match fs::File::open(crate::monitor::data_dir().join("profiles.json")) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_STORE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_STORE {
        return Err("profiles.json 超过 256 KiB".into());
    }
    decode_store(&bytes)
}

fn decode_store(bytes: &[u8]) -> Result<State> {
    let mut records: Vec<Record> = serde_json::from_slice(bytes)
        .map_err(|e| format!("profiles.json 解析失败，原文件已保留。{e}"))?;
    let snapshot = super::engine::snapshot();
    for record in &mut records {
        record.profile.retain_personal_target(&snapshot);
        // An older saved request may no longer match the mutable library
        // template. Keep its original bytes and normal verification boundary.
        record.profile.pin_edited_request();
    }
    check_records(&records)?;
    Ok(State {
        records,
        ..State::default()
    })
}

fn persist(records: &[Record]) -> Result<()> {
    let stored = records
        .iter()
        .map(|r| json!({"id":r.id,"enabled":r.enabled,"profile":portable::format(&r.profile)}))
        .collect::<Vec<_>>();
    let data = serde_json::to_vec_pretty(&stored).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_STORE {
        return Err("配置过大".into());
    }
    atomic_write("profiles.json", &data)
}

fn atomic_write(name: &str, data: &[u8]) -> Result<()> {
    let path = crate::monitor::data_dir();
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    let tmp = path.join(format!("{name}.{}.tmp", new_id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| fs::rename(&tmp, path.join(name))) {
        let _ = fs::remove_file(tmp);
        return Err(format!("保存配置失败。{e}"));
    }
    Ok(())
}

fn new_id() -> String {
    format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

/// Opt out of experimental probing even while the user's configuration is
/// disabled. Deleting the saved profile releases this VID/PID.
pub(super) fn configured(vid: u16, pid: u16) -> bool {
    let pair = (vid, pid);
    claim(pair) != Some(Claim::Vacant) || catalog::reserved(pair)
}

impl Profile {
    fn offline_row(&self, id: &str) -> Device {
        Device {
            key: format!("custom:{id}"),
            name: self.name.trim().into(),
            kind: self.kind.clone(),
            input_id: Some(self.ids()),
            icon: self.icon,
            via: self.via().into(),
            batteries: self.layout().offline_batteries(),
            connected: false,
            ..Default::default()
        }
    }

    // The monitor may already hold a row when the worker cache was cleared
    // by a library refresh or profile edit. A denied transfer cannot confirm
    // a disconnect. An actual failure still produces an explicit offline row.
    fn observed_row(
        &self,
        id: &str,
        result: Option<Device>,
        known: bool,
        denied: bool,
    ) -> Option<Device> {
        result.or_else(|| {
            known.then(|| {
                if denied {
                    self.deferred_row(id, true)
                } else {
                    self.offline_row(id)
                }
            })
        })
    }

    // Preferences alone can restore a row without a measurement.
    fn deferred_row(&self, id: &str, published: bool) -> Device {
        if !published {
            return self.offline_row(id);
        }
        Device::deferred(format!("custom:{id}"))
    }

    fn cached_row(
        &self,
        id: &str,
        (at, device): &(Instant, Device),
        started: Instant,
        plan: &QueryPlan,
    ) -> Device {
        // A placeholder carries no battery data. Keep it until the next
        // actual attempt, including when another rule exhausts the worker budget.
        if device.connected
            && !device.replayed
            && started.saturating_duration_since(*at) >= self.cadence(id, plan)
        {
            // An expired success here means the worker ran out of time
            // before reaching this rule. Real failures replace the entry.
            return Device::deferred(format!("custom:{id}"));
        }
        let mut row = device.clone();
        row.replayed |= *at != started;
        if row.replayed && !row.connected {
            row.name.clear();
        }
        row
    }

    // The monitor may have restored the device before the first successful
    // inventory. A busy worker has no evidence of a link transition yet.
    fn pending_row(&self, id: &str, known: &BTreeSet<String>) -> Option<Device> {
        known.contains(id).then(|| self.deferred_row(id, true))
    }
}

// A failed inventory or an expired I/O budget is not an intentional skip.
// Keep the attempt time, but never publish the late value or a live frame.
struct BatchResult {
    device: Option<Device>,
    denied: bool,
    unavailable: bool,
}

impl BatchResult {
    fn new(device: Option<Device>, denied: bool, finished: Instant, deadline: Instant) -> Self {
        if finished >= deadline {
            return Self::unavailable();
        }
        Self {
            device,
            denied,
            unavailable: false,
        }
    }

    fn unavailable() -> Self {
        Self {
            device: None,
            denied: true,
            unavailable: true,
        }
    }

    fn resolve(
        self,
        profile: &Profile,
        id: &str,
        known: bool,
        cached: bool,
        stamp: super::discovery::ReadStamp,
    ) -> (Option<Device>, bool) {
        let current = super::discovery::ReadStamp::capture();
        let (result, denied) = stamp.reconcile(current, (self.device, self.denied));
        let row = if (self.unavailable || stamp != current) && (known || cached) {
            Some(Device::unavailable(format!("custom:{id}")))
        } else {
            profile.observed_row(id, result, known, denied)
        };
        (row, denied)
    }
}

// A bounded worker may already have published some of this batch's results.
// Only the fallbacks lack a trustworthy inventory, never those observations.
fn finish_batch(rows: &mut [Device], complete: bool) {
    if !complete {
        for row in rows.iter_mut().filter(|d| d.poll_deferred) {
            row.inventory_incomplete = true;
        }
    }
}

impl Record {
    fn offline(&self) -> Device {
        self.profile.offline_row(&self.id)
    }
    fn current(&self) -> bool {
        let (vid, pid) = self.profile.ids();
        !super::ignored(vid, pid) && with_state(|s| Ok(s.can_read(self))).unwrap_or(false)
    }
}

impl State {
    fn can_read(&self, record: &Record) -> bool {
        self.records.contains(record)
            && (record.enabled
                || !self
                    .records
                    .iter()
                    .any(|other| other.enabled && other.profile.ids() == record.profile.ids()))
    }

    fn due_records(
        &mut self,
        started: Instant,
        plan: &QueryPlan,
        force: impl Into<super::Refresh>,
        ignored: impl Fn(u16, u16) -> bool,
    ) -> Vec<(Option<Instant>, Record)> {
        let force = force.into();
        let mut due = vec![];
        for r in &self.records {
            if !r.enabled || r.profile.layout().shared_input().is_some() {
                continue;
            }
            let (vid, pid) = r.profile.ids();
            // Avoid starting discovery for an ignored device. Re-enabling
            // must not resume a pre-ignore session or inherit its deadline.
            if ignored(vid, pid) {
                self.sessions.remove(&r.id);
                self.cache.remove(&r.id);
                continue;
            }
            let last = self.cache.get(&r.id).map(|v| v.0);
            if force.includes((vid, pid))
                || last.is_none_or(|t| {
                    r.profile
                        .due(&r.id, plan, started.saturating_duration_since(t))
                })
            {
                due.push((last, r.clone()));
            }
        }
        due
    }

    fn record_poll(
        &mut self,
        record: &Record,
        started: Instant,
        result: Option<Device>,
        denied: bool,
    ) {
        let (vid, pid) = record.profile.ids();
        // A foreground verification can publish while a poll is in flight.
        // A stale success, failure or denial must not replace it or its timer.
        if !record.enabled
            || !self.records.contains(record)
            || super::ignored(vid, pid)
            || self
                .cache
                .get(&record.id)
                .is_some_and(|(at, _)| *at > started)
        {
            return;
        }
        // A passive input may still have arrived after a refused snapshot.
        if result
            .as_ref()
            .is_none_or(|d| d.poll_deferred || !d.connected)
        {
            self.sessions.remove(&record.id);
        }
        let device = result.unwrap_or_else(|| {
            if denied {
                record
                    .profile
                    .deferred_row(&record.id, self.cache.contains_key(&record.id))
            } else {
                record.offline()
            }
        });
        self.cache.insert(record.id.clone(), (started, device));
    }

    fn lookup(&self, id: &str) -> Result<&Record> {
        self.records
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| "找不到该设备，请刷新列表".into())
    }

    fn verify_read(&mut self, record: &Record, d: &Device) -> Result<()> {
        if !self.can_read(record) {
            return Err("操作期间配置已变更，请重新测试".into());
        }
        // An invalid response to this owner's trial revokes its approval.
        // A superseded owner must never revoke a newer owner's approval.
        self.verified.remove(&record.id);
        if d.key != format!("custom:{}", record.id) {
            return Err("操作期间配置已变更，请重新测试".into());
        }
        require_reading(d)?;
        self.verified.insert(record.id.clone());
        if record.enabled {
            self.cache
                .insert(record.id.clone(), (Instant::now(), d.clone()));
        }
        Ok(())
    }

    fn forget_runtime(&mut self, id: &str) {
        self.sessions.remove(id);
        self.cache.remove(id);
        self.verified.remove(id);
    }

    // A newly installed library can supply a binding for an old personal
    // profile. Neither a prior trial nor its open handle belongs to that binding.
    fn rebind(&mut self, records: Vec<Record>) {
        for record in &records {
            if !self.records.contains(record) {
                self.forget_runtime(&record.id);
                self.pending.remove(&record.profile.ids());
            }
        }
        self.records = records;
    }

    fn apply(
        &mut self,
        action: &str,
        data: &Value,
        write: impl FnOnce(&[Record]) -> Result<()>,
    ) -> Result<Value> {
        let next = self.replace(action, data)?;
        if next == self.records {
            return Ok(json!(self.records));
        }
        // A failed disk write must leave the previous binding and read intact.
        write(&next)?;
        self.pending.clear();
        if let Some(id) = data["id"].as_str() {
            self.forget_runtime(id);
        }
        self.records = next;
        Ok(json!(self.records))
    }

    fn checked_record(&self, id: &str, data: &Value) -> Result<&Record> {
        let record = self.lookup(id)?;
        if let Some(original) = data.get("original")
            && *original != json!(record.profile)
        {
            return Err("候选结果已变化，请重新核对。".into());
        }
        Ok(record)
    }

    fn replace(&self, action: &str, data: &Value) -> Result<Vec<Record>> {
        let id = data["id"].as_str().unwrap_or("");
        if !id.is_empty() {
            self.checked_record(id, data)?;
        }
        let mut records = self.records.clone();
        if action == "save" {
            let profile = parse_profile(data)?;
            if records.iter().any(|r| r.id != id && r.profile == profile) {
                return Err("已存在相同的个人规则".into());
            }
            if id.is_empty() {
                records.push(Record {
                    id: new_id(),
                    enabled: false,
                    profile,
                });
            } else {
                let slot = records
                    .iter_mut()
                    .find(|r| r.id == id)
                    .ok_or("该设备已删除")?;
                // An identical re-import is not an edit. Keep its live reading,
                // session and approval. Changed bindings must be verified again.
                if slot.profile != profile {
                    slot.enabled = false;
                    slot.profile = profile;
                }
            }
        } else {
            self.lookup(id)?;
            match action {
                "personalize" => {
                    let next = self.lookup(id)?.profile.personalized(data)?;
                    if records.iter().any(|r| r.id != id && r.profile == next) {
                        return Err("已存在相同的个人规则".into());
                    }
                    let slot = records
                        .iter_mut()
                        .find(|r| r.id == id)
                        .ok_or("该设备已删除")?;
                    slot.profile = next;
                }
                "delete" if data["confirm"] == true => records.retain(|r| r.id != id),
                "toggle" => {
                    let enabled = data["enabled"].as_bool().ok_or("请指定要启用还是停用")?;
                    if enabled {
                        self.lookup(id)?.profile.require_query_consent(data)?;
                    }
                    if enabled && (data["confirm"] != true || !self.verified.contains(id)) {
                        return Err("启用前，请先确认设备协议并成功读取一次".into());
                    }
                    records
                        .iter_mut()
                        .find(|r| r.id == id)
                        .ok_or("该设备已删除")?
                        .enabled = enabled;
                }
                _ => return Err("请确认要执行的操作".into()),
            }
        }
        check_records(&records)?;
        Ok(records)
    }
}

// MCP is a separate, often long-lived process. Inspect the latest committed
// personal rules, not the first in-process cache or unsaved desktop drafts.
fn personal_policy(r: &Record) -> Value {
    let (vid, pid) = r.profile.ids();
    json!({"rule":format!("custom:{}",r.id),"product":format!("{vid:04X}:{pid:04X}"),
        "intervalSec":r.profile.interval_sec,"enabled":r.enabled,"powerPolicy":r.profile.power_policy.unwrap_or_default().assistant_view()})
}
pub(crate) fn personal_policies() -> Result<Value> {
    Ok(Value::Array(
        load()?.records.iter().map(personal_policy).collect(),
    ))
}
pub(crate) fn personal_policy_preview(
    id: &str,
    policy: Option<Value>,
    mut result: Value,
) -> Result<Value> {
    let saved = load()?;
    let r = saved.lookup(id)?;
    result["current"] = personal_policy(r);
    if let Some(policy) = policy {
        let mut next = r.profile.clone();
        next.power_policy = Some(
            next.power_policy
                .unwrap_or_default()
                .preview_patch(policy)?,
        );
        let exported = portable_profile(&json!({"profile":next}))?;
        result["identical"] = json!(next == r.profile);
        result["filename"] = exported["filename"].clone();
        result["json"] = exported["json"].clone();
    }
    Ok(result)
}

/// Build one portable file and verify it through the same parser as file import.
/// No record, trial, log, task token or HID path is part of this format.
pub fn portable_profile(data: &Value) -> Result<Value> {
    let p = parse_profile(data)?;
    let formatted = portable::format(&p);
    let mut body = serde_json::to_string_pretty(&formatted).map_err(|e| e.to_string())?;
    if body.len() > MAX_IMPORT {
        body = serde_json::to_string(&formatted).map_err(|e| e.to_string())?;
    }
    if parse_profile(&json!({"json":body}))? != p {
        return Err("配置格式错误".into());
    }
    let name: String = p
        .name
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(64)
        .collect();
    let (vid, pid) = p.ids();
    Ok(
        json!({"filename":format!("BatteryHub-{}-{vid:04X}-{pid:04X}.json", name.trim_matches([' ','.'])),"json":body}),
    )
}

#[test]
fn portable_file_roundtrips_through_import_without_task_data() {
    for raw in [
        include_str!("../../docs/custom-device.example.json"),
        include_str!("../../docs/custom-device.input.json"),
        include_str!("../../docs/custom-device.lark-a2.json"),
    ] {
        let mut p: Value = serde_json::from_str(raw).unwrap();
        p["name"] = json!("无线设备 / A:B");
        let data = json!({"profile":p,"task":"private-token","notes":"private-note","traces":["private-trace"]});
        let exported = portable_profile(&data).unwrap();
        let filename = exported["filename"].as_str().unwrap();
        assert!(filename.ends_with(".json") && !filename.contains(['/', ':']));
        let path = std::env::temp_dir().join(format!("{}-{filename}", std::process::id()));
        let body = exported["json"].as_str().unwrap();
        assert!(!body.contains("private-"));
        std::fs::write(&path, body).unwrap();
        let imported = command(
            "validate",
            json!({"json":std::fs::read_to_string(&path).unwrap()}),
        )
        .unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(imported, command("validate", data).unwrap());
    }
    assert!(portable_profile(&json!({"profile":{}})).is_err());
}

fn parse_profile(data: &Value) -> Result<Profile> {
    parse_personal(data, false)
}

fn parse_personal(data: &Value, importing: bool) -> Result<Profile> {
    let mut p: Profile = if let Some(raw) = data["json"].as_str() {
        if raw.len() > MAX_IMPORT {
            return Err("导入文件不能超过 64 KiB".into());
        }
        serde_json::from_str(raw.trim_start_matches('\u{feff}'))
    } else {
        serde_json::from_value(data["profile"].clone())
    }
    .map_err(|e| {
        // The typed parser above must see the original JSON to catch duplicate
        // keys. On failure only, explain why older shared files no longer load.
        let parsed = data["json"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok());
        let profile = parsed.as_ref().unwrap_or(&data["profile"]);
        if profile["source"]["type"]
            .as_str()
            .is_some_and(|kind| !matches!(kind, "input" | "feature"))
        {
            "回包需使用 HID Input 或 Feature，配置最大 64 KiB。".to_string()
        } else {
            format!("配置格式错误。{e}")
        }
    })?;
    if importing {
        let snapshot = super::engine::snapshot();
        let pair = p.ids();
        let key = super::engine::key(pair);
        // A standalone personal file exported on a PC with a newer library
        // still carries its own complete layout. Drop only a redundant local
        // ownership link; a mismatched target never changes the destination.
        if p.layout().library_rule.as_deref() == Some(key.as_str())
            && !snapshot.configs.contains_key(&key)
            && accepts_product(pair.0, pair.1)
        {
            let (Source::Input(layout) | Source::Feature(layout)) = &mut p.source;
            layout.library_rule = None;
        }
        p.match_new_binding(&snapshot);
    }
    // Validate before binding. An arbitrary imported request does not become
    // trusted just because its report ID and length happen to match.
    p.validate()?;
    if p.pin_edited_request() {
        p.validate()?;
    }
    Ok(p)
}

// Only inspect descriptor metadata for candidate discovery. Read no events,
// paths or serial numbers into the value returned to the webview.
struct Descriptor {
    handle: OwnedHandle,
    data: PHIDP_PREPARSED_DATA,
    caps: HIDP_CAPS,
    release: u16,
}

struct ReportCaps {
    values: Vec<HIDP_VALUE_CAPS>,
    buttons: Vec<HIDP_BUTTON_CAPS>,
}

impl ReportCaps {
    fn ids(&self, data_only: bool) -> Vec<u8> {
        let mut usages: Vec<_> = self
            .values
            .iter()
            .map(|cap| (cap.ReportID, cap.UsagePage))
            .collect();
        usages.extend(self.buttons.iter().map(|cap| {
            // Windows also describes byte arrays as button caps. A single
            // vendor Data/Array field is not a set of keyboard or mouse
            // buttons. Keep variable, ranged, standard and mixed IDs out.
            let vendor_array = cap.BitField & 0b11 == 0
                && !cap.IsRange
                && (cap.LinkUsagePage >= 0xff00
                    || consumer_control(cap.LinkUsagePage, cap.LinkUsage))
                && !self.values.iter().any(|v| v.ReportID == cap.ReportID)
                && self
                    .buttons
                    .iter()
                    .filter(|b| b.ReportID == cap.ReportID)
                    .count()
                    == 1;
            (
                cap.ReportID,
                if !data_only || vendor_array {
                    cap.UsagePage
                } else {
                    0
                },
            )
        }));
        vendor_only(&usages)
    }
}
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: data is owned by this descriptor until drop.
        unsafe { HidD_FreePreparsedData(self.data) };
    }
}
impl Descriptor {
    fn open(info: &DeviceInfo) -> Option<Self> {
        let handle = crate::windows_devices::pnp::open(info.path().to_str().ok()?, 0)?;
        let mut data = 0;
        let mut attr = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        // SAFETY: handle is live, all output structures are properly sized.
        if !unsafe { HidD_GetAttributes(handle.as_raw_handle(), &mut attr) }
            || (attr.VendorID, attr.ProductID) != (info.vendor_id(), info.product_id())
            || !unsafe { HidD_GetPreparsedData(handle.as_raw_handle(), &mut data) }
        {
            return None;
        }
        let mut d = Self {
            handle,
            data,
            caps: Default::default(),
            release: attr.VersionNumber,
        };
        if unsafe { HidP_GetCaps(data, &mut d.caps) } != HIDP_STATUS_SUCCESS
            || (d.caps.UsagePage, d.caps.Usage) != (info.usage_page(), info.usage())
        {
            return None;
        }
        Some(d)
    }

    fn report_ids(&self, ty: HIDP_REPORT_TYPE) -> Vec<u8> {
        self.fields(ty)
            .map(|caps| caps.ids(consumer_control(self.caps.UsagePage, self.caps.Usage)))
            .unwrap_or_default()
    }

    fn fields(&self, ty: HIDP_REPORT_TYPE) -> Option<ReportCaps> {
        let c = &self.caps;
        let (mut n, mut m) = if ty == HidP_Input {
            (c.NumberInputValueCaps, c.NumberInputButtonCaps)
        } else if ty == HidP_Output {
            (c.NumberOutputValueCaps, c.NumberOutputButtonCaps)
        } else {
            (c.NumberFeatureValueCaps, c.NumberFeatureButtonCaps)
        };
        if n > 1024 || m > 1024 {
            return None;
        }
        let mut values = vec![HIDP_VALUE_CAPS::default(); usize::from(n)];
        let mut buttons = vec![HIDP_BUTTON_CAPS::default(); usize::from(m)];
        if n != 0 {
            // SAFETY: capacities match the supplied lengths, the descriptor
            // outlives both calls and truncated counts are bounded by Vec.
            if unsafe { HidP_GetValueCaps(ty, values.as_mut_ptr(), &mut n, self.data) }
                != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            values.truncate(usize::from(n));
        }
        if m != 0 {
            if unsafe { HidP_GetButtonCaps(ty, buttons.as_mut_ptr(), &mut m, self.data) }
                != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            buttons.truncate(usize::from(m));
        }
        Some(ReportCaps { values, buttons })
    }

    fn read(&self, layout: &Layout, input: bool) -> Result<Vec<u8>> {
        self.read_id(layout.report_id, layout.length, input, || {
            Err("设备不支持读取所选报告或正在被占用".into())
        })
    }

    fn read_id(
        &self,
        report_id: u8,
        length: u16,
        input: bool,
        unavailable: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let read = if input {
            HidD_GetInputReport
        } else {
            HidD_GetFeature
        };
        let (ty, len) = if input {
            (HidP_Input, self.caps.InputReportByteLength)
        } else {
            (HidP_Feature, self.caps.FeatureReportByteLength)
        };
        if length != len || !self.report_ids(ty).contains(&report_id) {
            return Err("报告长度或 ID 与设备声明不符，已停止读取".into());
        }
        let mut r = vec![0; usize::from(len)];
        r[0] = report_id;
        if !crate::hid::traffic::io(false) {
            return unavailable();
        }
        transaction::snapshot_request(input);
        // SAFETY: the report ID and byte length match capabilities from this
        // very handle. Neither of these Win32 calls sends an output payload.
        if !unsafe {
            read(
                self.handle.as_raw_handle(),
                r.as_mut_ptr().cast(),
                u32::from(len),
            )
        } {
            return unavailable();
        }
        if r.first() != Some(&report_id) {
            return Err("返回的报告 ID 不匹配，请重新选择报告".into());
        }
        Ok(r)
    }
}

/// Even a vendor-defined top-level collection can contain a keyboard,
/// digitizer or other standard report. Exclude *mixed* report IDs entirely.
fn vendor_only(usages: &[(u8, u16)]) -> Vec<u8> {
    let mut ids: BTreeMap<u8, bool> = BTreeMap::new();
    for &(id, page) in usages {
        *ids.entry(id).or_insert(true) &= page >= 0xff00;
    }
    ids.into_iter()
        .filter_map(|(id, safe)| safe.then_some(id))
        .collect()
}

// Consumer Control is a collection, not a report type. A headset can
// expose a separate vendor data report beside its media keys.
fn consumer_control(page: u16, usage: u16) -> bool {
    (page, usage) == (0x000c, 1)
}
fn candidates(api: &HidApi) -> Vec<&DeviceInfo> {
    candidates_for(api, None)
}
fn candidates_for(api: &HidApi, binding: Option<Product>) -> Vec<&DeviceInfo> {
    let excluded: BTreeSet<_> = api
        .device_list()
        .filter(|c| {
            blocked(c)
                || (endpoints::candidate(c) && binding != Some((c.vendor_id(), c.product_id())))
                || !matches!(c.bus_type(), hidapi::BusType::Usb)
                || matches!(c.usage_page(), 0x0d | 0x84 | 0x85)
        })
        .map(|c| (c.vendor_id(), c.product_id()))
        .collect();
    api.device_list()
        .filter(|c| {
            let (vid, pid) = (c.vendor_id(), c.product_id());
            (c.usage_page() >= 0xff00
                || (binding.is_none() && consumer_control(c.usage_page(), c.usage())))
                && (c.usage() != 0
                    || (binding == Some((vid, pid))
                        && native::declares_collection(
                            &super::engine::key((vid, pid)),
                            (c.usage_page(), 0),
                        )))
                && !excluded.contains(&(vid, pid))
                && (binding == Some((vid, pid))
                    || (binding.is_none()
                        && (accepts_product(vid, pid)
                            || profile_policy::shared((vid, pid))
                                .is_some_and(|d| d.collection == (c.usage_page(), c.usage())))))
        })
        .collect()
}

fn identity(c: &DeviceInfo) -> (u16, u16, u16, u16) {
    (c.vendor_id(), c.product_id(), c.usage_page(), c.usage())
}

fn list_candidates(api: &HidApi, binding: Option<Product>) -> Value {
    let mut out = Vec::new();
    let mut candidates = candidates_for(api, binding);
    // Discover optional consumer interfaces last, so the list limit never
    // displaces an existing vendor collection.
    candidates.sort_by_key(|c| consumer_control(c.usage_page(), c.usage()));
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for c in &candidates {
        let key = identity(c);
        if !seen.insert(key) {
            duplicates.insert(key);
        }
    }
    for c in candidates.into_iter().take(128) {
        let key = identity(c);
        if !seen.remove(&key) {
            continue;
        }
        let Some(d) = Descriptor::open(c) else {
            continue;
        };
        let input = d.caps.InputReportByteLength;
        let feature = d.caps.FeatureReportByteLength;
        let ins = if (2..=256).contains(&input) {
            d.report_ids(HidP_Input)
        } else {
            vec![]
        };
        let features = if (2..=256).contains(&feature) {
            d.report_ids(HidP_Feature)
        } else {
            vec![]
        };
        let consumer = consumer_control(key.2, key.3);
        let metadata_only = ins.is_empty() && features.is_empty();
        if metadata_only && !consumer {
            continue;
        }
        let output_ids = if consumer {
            vec![]
        } else {
            d.safe_ids(HidP_Output)
        };
        out.push(json!({
            "metadataOnly":metadata_only,
            "vid":key.0,"pid":key.1,"usagePage":key.2,"usage":key.3,
            "release":d.release,
            "name":product(c,"USB HID"), "input":input,"feature":feature,
            "output":if consumer {0} else {d.caps.OutputReportByteLength},"outputIds":output_ids,
            "inputIds":ins,"featureIds":features, "ambiguous":duplicates.contains(&key)
        }));
    }
    Value::Array(out)
}

fn open_report<'a>(api: &'a HidApi, layout: &Layout) -> Result<(&'a DeviceInfo, Descriptor)> {
    layout.validate()?;
    if super::ignored(layout.vid, layout.pid) {
        return Err("设备已被忽略，请先在设置中恢复读取".into());
    }
    let mut matches = candidates_for(
        api,
        layout
            .library_rule
            .as_ref()
            .map(|_| (layout.vid, layout.pid)),
    )
    .into_iter()
    .filter(|c| identity(c) == (layout.vid, layout.pid, layout.usage_page, layout.usage));
    let c = matches
        .next()
        .ok_or("未找到对应的 USB 接口，请重新连接并查找设备")?;
    if matches.next().is_some() {
        return Err("多个接口同时匹配，请仅连接一台目标设备".into());
    }
    let desc = Descriptor::open(c).ok_or("无法检查设备描述符")?;
    Ok((c, desc))
}

fn read_one(api: &HidApi, record: &Record, deadline: Instant, background: bool) -> Result<Device> {
    // Take before enumeration, so missing/changed devices and failed reads
    // drop the handle instead of reviving a cached session on reconnection.
    let session = with_state(|s| Ok(s.sessions.remove(&record.id)))?;
    let p = &record.profile;
    p.validate()?;
    let (c, d) = open_report(api, p.layout())?;
    if p.layout().has_query()
        && p.layout().shared_input().is_none()
        && assistant::has_standard_battery(api, p.ids())
    {
        return Err("该设备已由标准电量接口管理".into());
    }
    if background && record.enabled && p.layout().session_polls().is_some() {
        return record
            .poll_session(api, c, &d, deadline, session)
            .map(|v| v.with_hid_identity(c));
    }
    drop(session);
    p.collect(&record.id, api, c, &d, deadline, || record.current())
        .map(|v| v.with_hid_identity(c))
}

pub(super) fn shared_interval(driver: &profile_policy::SharedInput) -> Duration {
    selected_interval(driver, override_for(driver).as_ref())
}

// Use the decoder already selected for this physical inventory. In
// particular, ambiguous sibling receivers must not inherit personal timing.
pub(super) fn selected_interval(
    driver: &profile_policy::SharedInput,
    selected: Option<&PollOverride>,
) -> Duration {
    let seconds = selected.map_or_else(
        || {
            let key = super::engine::key(driver.product);
            u32::from(
                super::engine::config(&key)
                    .interval_sec
                    .unwrap_or(driver.interval_sec),
            )
        },
        |rule| rule.0.interval_sec,
    );
    Duration::from_secs(seconds.into())
}

// Preserve the receiver's path key and history. A confirmed personal
// rule can reinterpret the same response without polling the device twice.
#[derive(PartialEq, Eq)]
pub(super) struct PollOverride(Profile);

impl PollOverride {
    pub(super) fn policy(&self) -> PowerPolicy {
        self.0.power_policy.unwrap_or_default()
    }
    pub(super) fn request(&self) -> Option<&[u8]> {
        Some(&self.0.layout().query.as_ref()?.bytes)
    }
    pub(super) fn timeout(&self) -> u64 {
        self.0.layout().query_timeout().unwrap_or(750)
    }
    pub(super) fn decode(&self, packet: &[u8], key: &str) -> Option<Device> {
        let mut d = self.0.decode("shared", packet).ok()?;
        d.key = key.to_owned();
        Some(d)
    }
}

pub(super) fn override_for(driver: &profile_policy::SharedInput) -> Option<PollOverride> {
    let profile = with_state(|s| {
        Ok(s.records
            .iter()
            .find(|r| {
                r.enabled
                    && r.profile.ids() == driver.product
                    && r.profile.layout().shared_input().is_some()
            })
            .map(|r| r.profile.clone()))
    })
    .ok()??;
    Some(PollOverride(profile))
}

// The desktop's ordinary experimental scanner checks configured() before
// probing each product. Treat an in-flight sample exactly like a saved rule.
static SAMPLING: Mutex<Option<(u16, u16)>> = Mutex::new(None);
struct Sampling;
impl Sampling {
    fn start(pair: (u16, u16)) -> Result<Self> {
        with_state(|s| {
            s.sessions.retain(|_, session| session.product() != pair);
            Ok(())
        })?;
        catalog::invalidate(pair);
        *SAMPLING.lock().map_err(|_| "配置暂不可用")? = Some(pair);
        Ok(Self)
    }
}
impl Drop for Sampling {
    fn drop(&mut self) {
        if let Ok(mut pair) = SAMPLING.lock() {
            *pair = None
        }
    }
}

/// Keep one outstanding OS operation at most. A stalled synchronous HID driver
/// cannot block the desktop, schedule duplicate requests or monopolise a lock.
fn bounded<T: Send + 'static>(f: impl FnOnce(&HidApi) -> Result<T> + Send + 'static) -> Result<T> {
    bounded_for(Duration::from_millis(1800), f)
}

fn bounded_for<T: Send + 'static>(
    timeout: Duration,
    f: impl FnOnce(&HidApi) -> Result<T> + Send + 'static,
) -> Result<T> {
    run_bounded(timeout, || HidApi::new().map(std::sync::Arc::new), f)
}

fn run_bounded<T: Send + 'static>(
    timeout: Duration,
    discover: fn() -> hidapi::HidResult<std::sync::Arc<HidApi>>,
    f: impl FnOnce(&HidApi) -> Result<T> + Send + 'static,
) -> Result<T> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("正在读取设备，请稍后重试".into());
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release)
        }
    }
    let guard = Guard;
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("custom-hid".into())
        .spawn(move || {
            let result = discover()
                .map_err(|_| "无法枚举 HID 设备".to_string())
                .and_then(|api| f(&api));
            drop(guard);
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(timeout).map_err(|_| "设备读取超时")?
}

// Wake up for the nearest due rule. A fixed three-second tick would turn
// a five-second interval into six seconds. Keep discovery on its own cadence.
pub fn next_due(fallback: Instant, plan: &QueryPlan) -> Instant {
    next_due_after(Instant::now(), fallback, plan)
}
pub fn next_due_after(started: Instant, fallback: Instant, plan: &QueryPlan) -> Instant {
    let fallback = catalog::next_due(started, fallback, plan);
    with_state(|s| {
        Ok(s.records
            .iter()
            .filter(|r| r.enabled && r.profile.layout().shared_input().is_none())
            .filter_map(|r| {
                s.cache
                    .get(&r.id)
                    .map(|(at, _)| *at + r.profile.cadence(&r.id, plan))
            })
            .filter(|due| *due > started)
            .fold(fallback, Instant::min))
    })
    .unwrap_or(fallback)
}

/// Return one entry for every enabled device, including an explicit offline
/// entry on missing/invalid responses. Reuse readings only until the next poll.
pub fn poll() -> Vec<Device> {
    poll_with(&QueryPlan::default(), false)
}

pub fn poll_with(plan: &QueryPlan, force: bool) -> Vec<Device> {
    poll_known(plan, force, BTreeSet::new())
}

enum Work<'a> {
    Personal(&'a Record),
    Library(&'a catalog::Rule),
}

// Both sources consume the same worker budget. Use the oldest attempt
// across both, including a failed one, so a slow rule rotates to the back.
fn work_order<'a>(
    personal: &'a [(Option<Instant>, Record)],
    library: Vec<(Option<Instant>, &'a catalog::Rule)>,
) -> impl Iterator<Item = Work<'a>> {
    let mut queue: Vec<_> = personal
        .iter()
        .map(|(time, r)| (*time, Work::Personal(r)))
        .chain(
            library
                .into_iter()
                .map(|(time, r)| (time, Work::Library(r))),
        )
        .collect();
    queue.sort_by_key(|p| p.0);
    queue.into_iter().map(|(_, job)| job)
}

pub fn poll_known(plan: &QueryPlan, force: bool, known: BTreeSet<String>) -> Vec<Device> {
    poll_changes(plan, force.into(), known)
}
pub fn poll_changes(
    plan: &QueryPlan,
    force: super::Refresh,
    known: BTreeSet<String>,
) -> Vec<Device> {
    // The desktop schedules from each poll's start. Anchoring to completion
    // would turn a 3 s interval into 6 s whenever a request takes >0 ms.
    let started = Instant::now();
    let (revision, due) = with_state(|s| {
        Ok((
            native::revision(),
            s.due_records(started, plan, force.clone(), super::ignored),
        ))
    })
    .unwrap_or_default();
    let official = catalog::enabled();
    let mut complete = true;
    if !due.is_empty() || !official.is_empty() {
        let hardware = super::hotplug_revision();
        let deadline = Instant::now() + Duration::from_millis(1750);
        let worker_plan = plan.clone();
        let known_for_worker = known.clone();
        complete = run_bounded(
            Duration::from_millis(1800),
            super::discovery::api,
            move |api| {
                let stamp = super::discovery::ReadStamp::capture();
                // A slow enumeration can outlive the caller or straddle a
                // replug. Never detach a known rule from that stale list.
                if !stamp.matches_source(hardware, revision) || Instant::now() >= deadline {
                    return Ok(false);
                }
                // The 1.75s batch must still fit a complete 1.4s query plan
                // plus handle setup. Passive reads share this worker too.
                super::traffic::inventory(deadline, Duration::from_millis(1500));
                let library = catalog::due_rules(
                    api,
                    &official,
                    started,
                    &worker_plan,
                    force.clone(),
                    &known_for_worker,
                    || stamp.current() && Instant::now() < deadline,
                );
                let unavailable = super::discovery::unavailable(api);
                for job in work_order(&due, library) {
                    if !stamp.current() {
                        return Ok(false);
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    // Never pause a receive-only channel, negotiated
                    // keep-alive or an explicitly requested interrogation.
                    let profile = match &job {
                        Work::Library(rule) => &rule.profile,
                        Work::Personal(record) => &record.profile,
                    };
                    let layout = profile.layout();
                    let pair = profile.ids();
                    let routine = !force.includes(pair)
                        && layout.session_polls().is_none()
                        && (layout.active_reads() || matches!(profile.source, Source::Feature(_)));
                    super::traffic::IDLE_CUSTOM.set(routine.then_some(pair));
                    let r = match job {
                        Work::Library(rule) => {
                            catalog::poll_one(
                                api,
                                rule,
                                started,
                                deadline,
                                &known_for_worker,
                                stamp,
                                revision,
                            );
                            continue;
                        }
                        Work::Personal(r) => r,
                    };
                    if !r.current() {
                        continue;
                    }
                    let _scope = crate::hid::traffic::known(
                        r.profile.ids(),
                        &format!("custom:{}", r.id),
                        r.profile.power_policy.unwrap_or_default(),
                    );
                    // Unique selection cannot be inferred from a partial list.
                    // Denial expires the old session without claiming a disconnect.
                    let layout = r.profile.layout();
                    let busy = unavailable.iter().any(|e| {
                        e.product == r.profile.ids()
                            && e.collection == (layout.usage_page, layout.usage)
                    });
                    let outcome = if busy {
                        BatchResult::unavailable()
                    } else {
                        let result =
                            transaction::measured(&r.id, || read_one(api, r, deadline, true)).ok();
                        BatchResult::new(
                            result,
                            crate::hid::traffic::denied(),
                            Instant::now(),
                            deadline,
                        )
                    };
                    with_state(|s| {
                        // A changed rule owns its own next attempt. A delayed
                        // completion must not recreate its cleared deadline.
                        if revision != native::revision() {
                            s.sessions.remove(&r.id);
                            return Ok(());
                        }
                        let (result, denied) = outcome.resolve(
                            &r.profile,
                            &r.id,
                            known_for_worker.contains(&r.id),
                            s.cache.contains_key(&r.id),
                            stamp,
                        );
                        s.record_poll(r, started, result, denied);
                        Ok(())
                    })?;
                }
                Ok(stamp.current())
            },
        )
        .unwrap_or(false);
    }
    let mut rows: Vec<Device> = with_state(|s| {
        Ok(s.records
            .iter()
            .filter(|r| r.enabled && r.profile.layout().shared_input().is_none())
            .map(|r| {
                let (vid, pid) = r.profile.ids();
                if !super::ignored(vid, pid) {
                    if let Some(entry) = s.cache.get(&r.id) {
                        return r.profile.cached_row(&r.id, entry, started, plan);
                    } else if let Some(row) = r.profile.pending_row(&r.id, &known) {
                        return row;
                    }
                }
                r.offline()
            })
            .collect())
    })
    .unwrap_or_default();
    rows.extend(catalog::visible(started, plan, &known));
    finish_batch(&mut rows, complete);
    rows
}

/// Local desktop bridge. validate and preview are pure and safe in demo mode.
pub fn command(action: &str, data: Value) -> Result<Value> {
    match action {
        "lab" => lab::run(data),
        "libraryInfo" => catalog::info(),
        "libraryCompatibility" => catalog::compatibility(&data),
        "ruleRequirements" => Ok(catalog::requirements(&data)),
        "rulePrevious" => {
            let id = data["rule"].as_str().ok_or("请选择设备库规则")?;
            let rev = native::editor_revision();
            let raw = catalog::previous(id)?;
            native::command("rulePreview", &json!({"rule":id,"revision":rev,"json":raw}))
        }
        "ruleIndex" | "rulePreview" | "ruleInstall" | "ruleUseLibrary" | "ruleEdit"
        | "ruleRestore" | "ruleDelete" | "ruleReset" | "ruleFile" => native::command(action, &data),
        "official" => catalog::list(),
        "toggleOfficial" => catalog::toggle(&data),
        "export" => with_state(|s| {
            Ok(json!(
                s.lookup(data["id"].as_str().ok_or("请先选择设备")?)?
                    .profile
            ))
        }),
        "inspect" | "auto" | "observe" | "test" | "approve" => assistant::command(action, data),
        "trialProfile" | "trialRead" => support_trial::command(action, &data),
        "portable" => portable_profile(&data),
        "validate" => Ok(json!(parse_profile(&data)?)),
        "importProfile" => {
            let profile = parse_personal(&data, true)?;
            with_state(|s| {
                // Older builds allowed a rename to create an identical disabled
                // duplicate. Reopening that file must prefer its active record.
                let same = s
                    .records
                    .iter()
                    .filter(|r| r.profile == profile)
                    .min_by_key(|r| !r.enabled);
                let active = s
                    .records
                    .iter()
                    .find(|r| r.enabled && r.profile.ids() == profile.ids());
                Ok(
                    json!({"profile":profile,"existing":same,"active":active.map(|r|&r.profile.name)}),
                )
            })
        }
        "preview" => {
            let p = parse_personal(&data, true)?;
            let frames = packets(&data["packet"])?;
            Ok(json!(p.decode_set("preview", &frames)?))
        }
        "list" => with_state(|s| Ok(json!(s.records))),
        "candidates" => {
            let binding = data
                .get("rule")
                .map(|id| native::target(id.as_str().unwrap_or_default()))
                .transpose()?;
            bounded(move |api| Ok(list_candidates(api, binding)))
        }
        "read" => {
            if data["confirm"] != true {
                return Err("请先确认设备及读取协议".into());
            }
            let id = data["id"].as_str().ok_or("请先保存设备")?.to_owned();
            let (record, revision, hotplug) = with_state(|s| {
                let r = s.checked_record(&id, &data)?;
                if !s.can_read(r) {
                    return Err("该设备已由其他配置读取，请先停用冲突的配置".into());
                }
                r.profile.require_query_consent(&data)?;
                let r = r.clone();
                s.verified.remove(&id);
                Ok((r, native::revision(), super::hotplug_revision()))
            })?;
            let current = record.clone();
            let deadline = Instant::now() + Duration::from_millis(1650);
            let d = bounded(move |api| {
                if !super::discovery::ReadStamp::capture().matches_source(hotplug, revision) {
                    return Err("操作期间配置已变更，请重新测试".into());
                }
                let _pause = current
                    .profile
                    .layout()
                    .library_rule
                    .as_ref()
                    .map(|_| Sampling::start(current.profile.ids()))
                    .transpose()?;
                read_one(api, &current, deadline, false)
            })?;
            with_state(|s| {
                let (vid, pid) = record.profile.ids();
                if revision != native::revision()
                    || hotplug != super::hotplug_revision()
                    || super::ignored(vid, pid)
                {
                    return Err("操作期间配置已变更，请重新测试".into());
                }
                s.verify_read(&record, &d)
            })?;
            Ok(json!(d))
        }
        "save" | "personalize" | "delete" | "toggle" => with_state(|s| {
            let mut changed = false;
            let value = s.apply(action, &data, |records| {
                persist(records)?;
                changed = true;
                Ok(())
            })?;
            if changed {
                publish_overrides(&s.records);
                catalog::reconcile(&s.records);
                super::notify_change();
            }
            Ok(value)
        }),
        _ => Err("未知的设备操作".into()),
    }
}

#[cfg(test)]
mod lifecycle;

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../../docs/custom-device.example.json");
    fn sample() -> Profile {
        parse_profile(&json!({"json":EXAMPLE})).unwrap()
    }

    #[test]
    fn paused_targets_release_exact_readers_but_still_exclude_experimental_queries() {
        let draft = Record {
            id: "ca11".into(),
            profile: sample(),
            enabled: false,
        };
        let pair = draft.profile.ids();
        let mut enabled = draft.clone();
        enabled.enabled = true;
        enabled.id = "ca12".into();
        let mut bound = enabled.clone();
        let (Source::Input(layout) | Source::Feature(layout)) = &mut bound.profile.source;
        layout.library_rule = Some(super::super::engine::key(pair));
        for (record, expected) in [
            (draft.clone(), Claim::Saved),
            (enabled, Claim::Active),
            (bound, Claim::Replacement),
        ] {
            for rows in [
                vec![record.clone()],
                vec![draft.clone(), record.clone()],
                vec![record, draft.clone()],
            ] {
                let index = Overrides::from_records(&rows);
                let claim = index.claim(pair);
                assert_eq!(claim, expected);
                assert_ne!(claim, Claim::Vacant);
                assert_eq!(claim.blocks_auxiliary(), expected != Claim::Saved);
                assert_eq!(index.claim((pair.0, pair.1 ^ 1)), Claim::Vacant);
            }
        }
        let removed = Overrides::from_records(&[]).claim(pair);
        assert_eq!(removed, Claim::Vacant);
        assert!(!removed.blocks_auxiliary());
    }

    #[test]
    fn ignored_rule_does_not_start_a_worker_and_resumes_without_old_deadline() {
        let record = Record {
            id: "ignored".into(),
            profile: sample(),
            enabled: true,
        };
        let mut state = State::default();
        state.records.push(record.clone());
        let now = Instant::now();
        state
            .cache
            .insert(record.id.clone(), (now, record.offline()));
        let plan = QueryPlan::default();
        assert!(state.due_records(now, &plan, true, |_, _| true).is_empty());
        assert!(state.cache.is_empty());
        assert_eq!(state.due_records(now, &plan, false, |_, _| false).len(), 1);
    }

    #[test]
    fn receiver_timing_follows_the_selected_decoder() {
        let driver = profile_policy::SHARED.first().unwrap();
        let base = selected_interval(driver, None);
        let mut personal = sample();
        personal.interval_sec = if base.as_secs() == 47 { 21 } else { 47 };
        let expected = Duration::from_secs(personal.interval_sec.into());
        let selected = PollOverride(personal);
        assert_eq!(selected_interval(driver, Some(&selected)), expected);
        assert_ne!(base, expected);
        assert_eq!(selected_interval(driver, None), base);
    }

    #[test]
    fn slow_first_job_cannot_starve_either_source_across_bounded_batches() {
        let now = Instant::now();
        let personal = |id: &str| Record {
            id: id.into(),
            profile: sample(),
            enabled: true,
        };
        let mut own = [(None, personal("a")), (None, personal("b"))];
        let rule = catalog::Rule {
            id: "official-c".into(),
            release: 256,
            profile: sample(),
            review: None,
        };
        let mut last = None;
        let mut sequence = String::new();
        // Simulate a slow transfer exhausting the whole budget on each pass.
        for i in 0..12 {
            let at = Some(now + Duration::from_secs(i * 60));
            let id = match work_order(&own, vec![(last, &rule)]).next().unwrap() {
                Work::Personal(r) => r.id.clone(),
                Work::Library(r) => r.id.clone(),
            };
            match id.as_str() {
                "a" => {
                    own[0].0 = at;
                    sequence.push('a');
                }
                "b" => {
                    own[1].0 = at;
                    sequence.push('b');
                }
                "official-c" => {
                    last = at;
                    sequence.push('c');
                }
                _ => unreachable!(),
            }
        }
        assert_eq!(sequence, "abcabcabcabc");
        assert!(matches!(
            work_order(&own, vec![(None, &rule)]).next(),
            Some(Work::Library(_))
        ));
        assert_eq!(work_order(&own, vec![]).count(), 2);
        assert_eq!(work_order(&[], vec![(last, &rule)]).count(), 1);
    }

    #[test]
    fn exhausted_batch_discards_late_results_without_failing_or_retrying_immediately() {
        let at = Instant::now();
        let end = at + Duration::from_millis(1750);
        let r = Record {
            id: "batch".into(),
            enabled: true,
            profile: sample(),
        };
        let mut state = State::default();
        state.records.push(r.clone());
        let good = Device {
            key: "custom:batch".into(),
            percent: 74,
            ..Default::default()
        };
        state.record_poll(&r, at, Some(good.clone()), false);
        for finished in [end, end + Duration::from_secs(1)] {
            for result in [None, Some(good.clone())] {
                let outcome = BatchResult::new(result, false, finished, end);
                let (value, deferred) = outcome.resolve(
                    &r.profile,
                    &r.id,
                    false,
                    state.cache.contains_key(&r.id),
                    crate::hid::discovery::ReadStamp::capture(),
                );
                state.record_poll(&r, at, value, deferred);
                let row = &state.cache["batch"].1;
                assert!(row.poll_deferred && row.inventory_incomplete);
                assert!(
                    state
                        .due_records(
                            at + Duration::from_millis(50),
                            &QueryPlan::default(),
                            false,
                            |_, _| false
                        )
                        .is_empty()
                );
            }
        }
        for result in [Some(good), None] {
            let outcome = BatchResult::new(result.clone(), false, at, end);
            assert_eq!(outcome.device, result);
            assert!(!outcome.denied && !outcome.unavailable);
        }
    }

    #[test]
    fn failed_inventory_retires_only_fallback_frames_until_a_real_read() {
        use crate::monitor::{Feed, Monitor};
        let profile = sample();
        let plan = QueryPlan::default();
        let start = Instant::now();
        let now = 1_760_000_000;
        for id in ["personal-batch", "official-batch"] {
            let key = format!("custom:{id}");
            let previous = Device {
                key: key.clone(),
                percent: 74,
                charging: true,
                ..Default::default()
            };
            let entry = (start, previous.clone());
            let mut m = Monitor::default();
            m.receive(Feed::Custom, vec![previous], now);
            for (step, complete) in [(1, true), (2, false), (3, true)] {
                let at = start + Duration::from_secs(step * 3600);
                let time = now + (step * 3600) as i64;
                let success = Device {
                    key: "custom:batch-peer".into(),
                    percent: 62,
                    ..Default::default()
                };
                let mut rows = [
                    profile.cached_row(id, &entry, at, &plan),
                    profile.cached_row("batch-peer", &(at, success.clone()), at, &plan),
                ];
                finish_batch(&mut rows, complete);
                assert!(rows[0].poll_deferred);
                assert_eq!(rows[0].inventory_incomplete, !complete);
                assert_eq!(rows[1], success);
                assert!(m.receive(Feed::Custom, rows.into(), time).is_empty());
                let old = m.devices.iter().find(|d| d.key == key).unwrap();
                assert!(old.connected && !old.live() && !old.charging);
                assert_eq!(old.cached_at, Some(now));
                assert_eq!(old.presentation().charging, step == 1);
                assert_eq!(old.presentation().live(), step == 1);
                assert_eq!(m.history.latest_sample_at(&key), Some(now));
                assert_eq!(m.minimum(), Some(62));
            }
        }
    }

    #[test]
    fn missing_first_inventory_keeps_only_previously_known_devices() {
        use crate::monitor::{Feed, Monitor};
        for id in ["official-existing", "personal"] {
            let p = sample();
            let known = BTreeSet::from([id.to_owned()]);
            assert!(p.pending_row("unseen", &known).is_none());
            let mut m = Monitor::default();
            let mut live = p.offline_row(id);
            live.connected = true;
            live.percent = 65;
            m.receive(Feed::Custom, vec![live.clone()], 100);
            for t in [103, 110, 500] {
                let fallback = p.pending_row(id, &known).unwrap();
                assert!(m.receive(Feed::Custom, vec![fallback], t).is_empty());
                assert!(m.devices[0].connected && !m.devices[0].live());
                assert_eq!(m.devices[0].cached_at, Some(100));
                assert!(!m.needs_confirmation(Feed::Custom));
            }
            m.receive(Feed::Custom, vec![live], 501);
            assert_eq!(m.minimum(), Some(65));
            m.receive(Feed::Custom, vec![], 502);
            assert!(m.devices.is_empty());
        }
    }

    #[test]
    fn missed_batch_budget_neither_disconnects_nor_renews_a_receivers_sample() {
        use crate::monitor::{Feed, Monitor};
        let profile = sample();
        let key = "custom:overdue";
        let mut m = Monitor::default();
        let row = Device {
            key: key.into(),
            percent: 78,
            ..Default::default()
        };
        m.receive(Feed::Custom, vec![row.clone()], 100);
        let at = Instant::now();
        let entry = (at, row);
        for gap in [3600, 7200] {
            let marker = profile.cached_row(
                "overdue",
                &entry,
                at + Duration::from_secs(gap),
                &QueryPlan::default(),
            );
            assert!(marker.poll_deferred && marker.replayed);
            assert!(
                m.receive(Feed::Custom, vec![marker], 100 + gap as i64)
                    .is_empty()
            );
            assert!(m.devices[0].connected && !m.devices[0].live());
            assert_eq!(m.devices[0].cached_at, Some(100));
            assert_eq!(m.minimum(), None);
        }
        m.receive(Feed::Custom, vec![entry.1], 7400);
        assert_eq!(m.minimum(), Some(78));
    }

    #[test]
    fn denied_personal_query_keeps_the_last_sample_until_a_report_or_failure() {
        use crate::monitor::{Feed, Monitor};
        let record = Record {
            id: "deadbeef00000101".into(),
            enabled: true,
            profile: sample(),
        };
        let mut state = State::default();
        state.records.push(record.clone());
        let mut monitor = Monitor::default();
        let plan = QueryPlan::default();
        let at = Instant::now();
        let stamp = 1_760_000_000;
        let row = |state: &State, time| {
            record
                .profile
                .cached_row(&record.id, &state.cache[&record.id], time, &plan)
        };
        state.record_poll(&record, at, None, true);
        let cold = row(&state, at);
        assert!(!cold.connected && !cold.replayed && !cold.name.is_empty());
        let key = cold.key.clone();
        let mut reading = cold;
        reading.connected = true;
        reading.percent = 62;
        monitor.receive(Feed::Custom, vec![reading.clone()], stamp);
        let policy = PowerPolicy {
            interaction: crate::energy::Interaction::Passive,
            ..Default::default()
        };
        {
            let _scope = crate::hid::traffic::known(record.profile.ids(), &key, policy);
            assert!(!crate::hid::traffic::io(true));
            state.record_poll(&record, at, None, crate::hid::traffic::denied());
        }
        let delayed = row(&state, at);
        assert!(delayed.replayed && delayed.name.is_empty() && !delayed.live());
        monitor.receive(Feed::Custom, vec![delayed], stamp + 1);
        let later = at + Duration::from_secs(3601);
        monitor.receive(Feed::Custom, vec![row(&state, later)], stamp + 3601);
        assert_eq!(monitor.devices[0].cached_at, Some(stamp));
        assert!(!monitor.devices[0].live());
        reading.percent = 59;
        state.record_poll(&record, later, Some(reading), true);
        monitor.receive(Feed::Custom, vec![row(&state, later)], stamp + 3602);
        assert!(monitor.devices[0].live());
        assert_eq!(monitor.devices[0].percent, 59);
        state.record_poll(&record, later, None, false);
        let failed = row(&state, later);
        assert!(!failed.connected && !failed.replayed);
        crate::hid::traffic::forget(Some(&key));
    }

    #[test]
    fn only_active_profiles_are_spaced_out_and_longer_user_settings_win() {
        let plan = QueryPlan::resting(&["custom:charging"]);
        let mut p = sample();
        p.interval_sec = 5;
        assert_eq!(p.cadence("idle", &plan).as_secs(), 30);
        assert_eq!(p.cadence("charging", &plan).as_secs(), 5);
        p.source = Source::Input(p.layout().clone());
        assert_eq!(p.cadence("idle", &plan).as_secs(), 5);
        crate::energy::input_snapshot("custom:snapshot-test", true);
        assert_eq!(p.cadence("snapshot-test", &plan).as_secs(), 30);
        crate::energy::input_snapshot("custom:snapshot-test", false);
        assert_eq!(p.cadence("snapshot-test", &plan).as_secs(), 5);
        if let Source::Input(layout) = &mut p.source {
            layout.query =
                Some(serde_json::from_value(json!({"type":"output","bytes":[1,0,0,0]})).unwrap());
        }
        assert_eq!(p.cadence("idle", &plan).as_secs(), 30);
        p.interval_sec = 45;
        assert_eq!(p.cadence("idle", &plan).as_secs(), 45);
    }

    #[test]
    fn stable_charge_keeps_one_deadline_for_admission_and_cache_replay() {
        let id = "charging-rule";
        let plan = QueryPlan::with_charge_gap("custom:charging-rule", 15);
        let mut profile = sample();
        profile.interval_sec = 5;
        let pair = profile.ids();
        let reading = profile.decode(id, &[1, 0xaa, 63, 1]).unwrap();
        let start = Instant::now();
        let sec = Duration::from_secs(1);
        let mut state = State::default();
        state.records.push(Record {
            id: id.into(),
            enabled: true,
            profile: profile.clone(),
        });
        state.cache.insert(id.into(), (start, reading));
        let at = start + 5 * sec;
        let cached = profile.cached_row(id, &state.cache[id], at, &plan);
        assert!(cached.replayed && !cached.poll_deferred);
        assert!(state.due_records(at, &plan, false, |_, _| false).is_empty());
        for force in [
            super::super::Refresh::from(true),
            super::super::Refresh::default().with_retries([pair].into()),
        ] {
            assert_eq!(state.due_records(at, &plan, force, |_, _| false).len(), 1);
        }
        let due = start + 15 * sec;
        assert_eq!(state.due_records(due, &plan, false, |_, _| false).len(), 1);
        let expired = profile.cached_row(id, &state.cache[id], due, &plan);
        assert!(expired.poll_deferred);
        profile.interval_sec = 45;
        assert_eq!(profile.cadence(id, &plan), 45 * sec);
    }

    #[test]
    fn charging_only_spaces_active_adaptive_reads_without_session_keepalive() {
        use crate::energy::{Interaction, Mode};
        let id = "charging-input";
        let plan = QueryPlan::with_charge_gap("custom:charging-input", 15);
        let mut p = sample();
        p.interval_sec = 5;
        for (mode, interaction) in [
            (Mode::Normal, Interaction::Normal),
            (Mode::Fixed, Interaction::Normal),
            (Mode::Adaptive, Interaction::Passive),
        ] {
            p.power_policy = Some(PowerPolicy {
                mode,
                interaction,
                ..Default::default()
            });
            assert_eq!(p.cadence(id, &plan).as_secs(), 5);
        }
        p.power_policy = None;
        p.source = Source::Input(p.layout().clone());
        assert_eq!(p.cadence(id, &plan).as_secs(), 5);
        crate::energy::input_snapshot("custom:charging-input", true);
        assert_eq!(p.cadence(id, &plan).as_secs(), 15);
        crate::energy::input_snapshot("custom:charging-input", false);
        let (_, mut invoke) = crate::assist::lab_tools("/sessionLab");
        let lab = invoke("cycleLab", json!({})).unwrap();
        let mut spec = crate::assist::cycle_client::solve_session(&lab);
        spec["intervalSec"] = json!(5);
        let session: Profile = serde_json::from_value(spec).unwrap();
        assert!(session.layout().session_polls().is_some());
        assert_eq!(session.cadence(id, &plan).as_secs(), 5);
    }

    #[test]
    fn delete_only_the_confirmed_rule_even_when_names_match() {
        let mut state = State::default();
        for (id, enabled) in [("1234567890abcdef", true), ("1234567890abcdee", false)] {
            state.records.push(Record {
                id: id.into(),
                enabled,
                profile: sample(),
            });
        }
        let original = state.records.clone();
        let id = original[0].id.clone();
        state
            .cache
            .insert(id.clone(), (Instant::now(), original[0].offline()));
        state.verified.insert(id.clone());
        assert!(state.replace("delete", &json!({"id":id})).is_err());
        let data = json!({"id":id,"confirm":true});
        assert!(
            state
                .apply("delete", &data, |_| Err("disk full".into()))
                .is_err()
        );
        assert_eq!(state.records, original);
        assert!(state.cache.contains_key(&id));
        state
            .apply("delete", &data, |remaining| {
                assert_eq!(remaining, &original[1..]);
                Ok(())
            })
            .unwrap();
        assert!(!state.cache.contains_key(&id));
        assert!(!state.verified.contains(&id));
        assert_eq!(state.records, original[1..]);
        assert!(state.replace("delete", &data).is_err());
    }

    #[test]
    fn personal_changes_keep_identity_binding_and_approval_but_reject_stale_edits() {
        let profile =
            parse_profile(&json!({"json":include_str!("../../docs/custom-device.lark-a2.json")}))
                .unwrap();
        let original = json!(profile);
        let mut state = State::default();
        let id = "1234567890abcdef";
        state.records.push(Record {
            id: id.into(),
            enabled: true,
            profile,
        });
        state.verified.insert(id.into());
        let unchanged = json!({"id":id,"original":original,"profile":original});
        let rows = state
            .apply("save", &unchanged, |_| {
                panic!("identical re-import wrote to disk")
            })
            .unwrap();
        assert_eq!(rows[0]["enabled"], true);
        assert!(state.verified.contains(id));
        let mut data = json!({"id":id,"original":original,"name":"Studio","icon":"speaker","parts":["Desk","Guest"],"intervalSec":17});
        for (key, invalid) in [
            ("parts", json!(["A", " a "])),
            ("parts", json!(["A"])),
            ("intervalSec", json!(2)),
            ("intervalSec", json!(3601)),
            ("powerPolicy", json!({"mode":"forever","idleIntervalSec":3})),
            ("powerPolicy", json!({"mode":"fixed","idleIntervalSec":2})),
            (
                "powerPolicy",
                json!({"mode":"fixed","idleIntervalSec":76,"interaction":"rapid"}),
            ),
            (
                "powerPolicy",
                json!({"mode":"fixed","idleIntervalSec":76,"maxDeferralMs":3001}),
            ),
            (
                "powerPolicy",
                json!({"mode":"adaptive","idleIntervalSec":121}),
            ),
            ("icon", json!("unknown")),
        ] {
            let mut bad = data.clone();
            bad[key] = invalid;
            assert!(state.replace("personalize", &bad).is_err());
        }
        data["powerPolicy"] = json!({"mode":"fixed","idleIntervalSec":76,"interaction":"passive","maxDeferralMs":850,"backoffSec":0});
        data["source"] = json!({"query":{"bytes":[255,1]}});
        let rows = state.apply("personalize", &data, |_| Ok(())).unwrap();
        assert_eq!(rows[0]["id"], id);
        assert_eq!(rows[0]["enabled"], true);
        let after = &rows[0]["profile"];
        assert_eq!(after["name"], "Studio");
        assert_eq!(after["kind"], original["kind"]);
        assert_eq!(after["intervalSec"], 17);
        assert_eq!(after["powerPolicy"], data["powerPolicy"]);
        let index = Overrides::from_records(&state.records);
        let mut hardware = state.records[0].offline();
        assert_eq!(index.policy(&hardware).unwrap().idle_interval_sec, 76);
        hardware.usb_id = hardware.input_id;
        hardware.key = format!(
            "{}-test",
            state.records[0]
                .profile
                .layout()
                .shared_input()
                .unwrap()
                .spec
                .identity
        );
        assert_eq!(index.policy(&hardware).unwrap().idle_interval_sec, 76);
        hardware.library_id = Some("factory".into());
        assert!(index.policy(&hardware).is_none());
        assert_eq!(after["source"]["query"], original["source"]["query"]);
        assert_eq!(after["source"]["batteries"][1]["name"], "Guest");
        assert_eq!(after["source"]["batteries"][0]["role"], "microphone");
        assert!(state.replace("personalize", &data).is_err());
        let file = portable_profile(&json!({"profile":after})).unwrap();
        let external: Value = serde_json::from_str(file["json"].as_str().unwrap()).unwrap();
        let src = &external["source"];
        assert_eq!(src["vid"], "3547");
        assert_eq!(src["pid"], "0411");
        assert_eq!(src["usagePage"], "FF90");
        assert_eq!(src["usage"], "0001");
        assert_eq!(src["reportId"], "55");
        assert_eq!(src["prefix"], "BB DD 10");
        assert!(
            src["query"]["bytes"]
                .as_str()
                .unwrap()
                .starts_with("55 AA DD 10 40 ")
        );
        let parsed = command("validate", file).unwrap();
        assert_eq!(parsed, *after);
        let mut packet = vec![0; 64];
        packet[..11].copy_from_slice(&[0x55, 0xbb, 0xdd, 0x10, 0x80, 0, 16, 1, 1, 78, 27]);
        let d = state
            .lookup(id)
            .unwrap()
            .profile
            .decode(id, &packet)
            .unwrap();
        assert_eq!(d.icon, Some(crate::DeviceIcon::Speaker));
        assert_eq!(d.batteries[1].name, "Guest");
        assert_eq!(d.percent, 27);
    }

    #[test]
    fn import_only_accepts_profiles_and_no_opaque_execution_fields() {
        let p = sample();
        for name in [
            "enabled", "id", "script", "path", "send", "report", "firmware", "request",
        ] {
            let mut obj = json!(p);
            obj[name] = json!(true);
            assert!(parse_profile(&json!({"profile":obj})).is_err());
            let mut obj = json!(p);
            obj["source"][name] = json!(true);
            assert!(parse_profile(&json!({"profile":obj})).is_err());
        }
        assert!(parse_profile(&json!({"json":" ".repeat(MAX_IMPORT+1)})).is_err());
        assert!(
            parse_profile(&json!({"json":EXAMPLE.replace("60,", "60,\"intervalSec\":15,")}))
                .is_err()
        );
        assert!(command("read", json!({"id":"fake","confirm":false})).is_err());
        assert!(command("send", Value::Null).is_err());
    }

    #[test]
    fn sample_packet_and_full_response_checks() {
        let p = sample();
        let d = command("preview", json!({"profile":p,"packet":"01 AA 4B 01"})).unwrap();
        assert_eq!(d["percent"], 75);
        assert_eq!(d["charging"], true);
        assert_eq!(d["key"], "custom:preview");
        for packet in [
            "",
            "00aa4b01",
            "01ab4b01",
            "01aa4b",
            "01aa6501",
            "01aa4b0100",
            "٠١",
            "ffgc",
            "+1",
            "1",
        ] {
            assert!(
                command("preview", json!({"profile":p,"packet":packet})).is_err(),
                "{packet}"
            );
        }
        assert_eq!(p.decode("test", &[1, 170, 0, 0]).unwrap().percent, 0);
    }

    #[test]
    fn stored_binding_awaits_its_downloaded_catalog_without_breaking_other_records() {
        let mut waiting = json!(sample());
        waiting["source"]["libraryRule"] = json!("1234:ABCD");
        let imported = parse_personal(&json!({"profile":waiting}), true).unwrap();
        assert_eq!(imported, sample());
        let mut retargeted = waiting.clone();
        retargeted["source"]["libraryRule"] = json!("1234:ABCE");
        assert!(parse_personal(&json!({"profile":retargeted}), true).is_err());
        let store = json!([
            {"profile":waiting,"id":"a","enabled":true},
            {"profile":sample(),"id":"b","enabled":false}
        ]);
        let state = decode_store(store.to_string().as_bytes()).unwrap();
        assert_eq!(state.records.len(), 2);
        let pending = &state.records[0].profile;
        assert_eq!(pending.layout().library_rule.as_deref(), Some("1234:ABCD"));
        assert!(pending.validate().is_err());
        assert!(state.records[1].profile.validate().is_ok());
    }

    #[test]
    fn edited_receiver_binding_is_recovered_only_for_existing_local_records() {
        let p =
            parse_profile(&json!({"json":include_str!("../../docs/custom-device.lark-a2.json")}))
                .unwrap();
        let mut prior = json!(p);
        prior["source"]["query"]["bytes"][4] = json!(0x41);
        assert!(parse_personal(&json!({"profile":prior}), true).is_err());
        let stored = json!([
            {"profile":prior,"id":"ab","enabled":false},
            {"profile":sample(),"id":"cd","enabled":false}
        ]);
        let state = decode_store(stored.to_string().as_bytes()).unwrap();
        assert_eq!(state.records.len(), 2);
        let edited = &state.records[0];
        assert!(!edited.enabled);
        assert_eq!(
            edited.profile.layout().library_rule.as_deref(),
            Some("3547:0411")
        );
        assert_eq!(json!(edited.profile)["source"]["query"]["bytes"][4], 0x41);
        assert_eq!(state.records[1].profile, sample());
    }

    #[test]
    fn importing_a_pre_library_profile_requires_the_same_vendor_collection() {
        let key = "3434:D031";
        let wire = super::super::engine::snapshot()
            .wire(key, "QMK")
            .unwrap()
            .clone();
        let mut old = json!(sample());
        let src = &mut old["source"];
        src["vid"] = json!("3434");
        src["pid"] = json!("D031");
        src["usagePage"] = json!(wire.collection.0);
        src["usage"] = json!(wire.collection.1);
        let data = json!({"json":old.to_string()});
        assert!(parse_profile(&data).is_err());
        let imported = parse_personal(&data, true).unwrap();
        assert_eq!(imported.layout().library_rule.as_deref(), Some(key));
        let mut state = State::default();
        state
            .apply("save", &json!({"profile":imported}), |_| Ok(()))
            .unwrap();
        assert!(!state.records[0].enabled);
        let store = json!([{"profile":old,"id":"abc","enabled":false}]);
        let reopened = decode_store(store.to_string().as_bytes()).unwrap();
        assert_eq!(reopened.records[0].profile, imported);
        assert!(!reopened.records[0].enabled);
        old["source"]["usage"] = json!(0xffff);
        assert!(parse_personal(&json!({"json":old.to_string()}), true).is_err());
        old["source"]["usage"] = json!(wire.collection.1);
        old["source"]["libraryRule"] = json!("3434:D030");
        assert!(parse_personal(&json!({"json":old.to_string()}), true).is_err());
    }

    #[test]
    fn invalid_byte_offsets_ranges_masks_and_reserved_devices() {
        for (field, val) in [
            ("vid", 0),
            ("pid", 65535),
            ("usagePage", 1),
            ("usage", 0),
            ("mask", 5),
            ("mask", 0),
            ("offset", 0),
            ("offset", 4),
            ("offset", 1),
            ("length", 257),
            ("min", 100),
            ("max", 128),
        ] {
            let mut obj = json!(sample());
            obj["source"][field] = json!(val);
            assert!(parse_profile(&json!({"profile":obj})).is_err(), "{field}");
        }
        for pid in [0x0411, 0x0412] {
            let mut obj = json!(sample());
            obj["source"]["vid"] = json!(0x3547);
            obj["source"]["pid"] = json!(pid);
            assert!(parse_profile(&json!({"profile":obj})).is_err());
        }
    }

    #[test]
    fn scaled_input_bitfield_and_active_low_charging() {
        let mut p = sample();
        let Source::Feature(mut f) = p.source else {
            panic!()
        };
        f.mask = Some(0x3c);
        f.min = Some(2);
        f.max = Some(10);
        f.charge = Some(Flag {
            report: None,
            offset: 2,
            mask: 1,
            inverted: true,
        });
        let mut d = Device::default();
        f.decode(&[1, 170, 24, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.charging), (50, true));
        f.decode(&[1, 170, 41, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.charging), (100, false));
        assert!(f.decode(&[1, 170, 0, 0], &mut d).is_err());
        f.charge.as_mut().unwrap().mask = 4;
        assert!(f.validate().is_err());
        f.charge = None;
        p.source = Source::Input(f);
        assert_eq!(p.decode("abc", &[1, 170, 8, 0]).unwrap().percent, 0);
    }

    #[test]
    fn activation_requires_a_real_read_of_this_saved_configuration() {
        let mut s = State::default();
        s.records = s
            .replace("save", &json!({"profile":sample(),"enabled":true}))
            .unwrap();
        let r = s.records[0].clone();
        assert!(!r.enabled);
        assert!(!r.offline().connected);
        assert_eq!(r.offline().percent, -1);
        let data = json!({"id":r.id,"confirm":true,"enabled":true});
        assert!(s.replace("toggle", &data).is_err());
        s.verified.insert(r.id.clone());
        s.apply("toggle", &data, |_| Ok(())).unwrap();
        assert!(s.records[0].enabled);
        assert!(!s.verified.contains(&r.id));
        s.verified.insert(r.id.clone());
        s.cache.insert(r.id.clone(), (Instant::now(), r.offline()));
        let mut edit = json!({"id":r.id,"profile":sample()});
        s.apply("save", &edit, |_| panic!("unchanged profile"))
            .unwrap();
        assert!(s.records[0].enabled && s.cache.contains_key(&r.id));
        edit["profile"]["intervalSec"] = json!(120);
        assert!(s.apply("save", &edit, |_| Err("disk full".into())).is_err());
        assert!(s.records[0].enabled);
        assert!(s.cache.contains_key(&r.id));
        s.apply("save", &edit, |_| Ok(())).unwrap();
        assert!(s.cache.is_empty());
        assert!(s.replace("toggle", &data).is_err());
        assert!(!s.records[0].enabled);
        assert_eq!(s.records[0].id, r.id);
        assert!(s.replace("delete", &json!({"id":r.id})).is_err());
        assert!(s.replace("delete", &data).unwrap().is_empty());
    }

    #[test]
    fn rename_cannot_collapse_a_different_personal_rule() {
        let profile = sample();
        let mut second = profile.clone();
        second.name = "Other profile".into();
        let mut state = State::default();
        state.records.push(Record {
            id: "a".into(),
            enabled: false,
            profile: profile.clone(),
        });
        state.records.push(Record {
            id: "b".into(),
            enabled: true,
            profile: second.clone(),
        });
        let edit = json!({"id":"b","name":profile.name,"icon":profile.icon,
            "intervalSec":profile.interval_sec,"parts":[],"original":second});
        assert!(state.replace("personalize", &edit).is_err());
    }
    #[test]
    fn duplicate_bindings_rejected() {
        let a = Record {
            id: "a".into(),
            enabled: true,
            profile: sample(),
        };
        let b = Record {
            id: "b".into(),
            ..a.clone()
        };
        assert!(check_records(&[a, b]).is_err());
    }

    const INPUT: &str = include_str!("../../docs/custom-device.input.json");

    #[test]
    fn tutorial_input_bitfield_example() {
        for (bytes, pct, charging) in [
            ("02 88", 53, true),
            ("02 08", 53, false),
            ("02 00", 0, false),
            ("02 8F", 100, true),
        ] {
            let d = command("preview", json!({"json":INPUT,"packet":bytes})).unwrap();
            assert_eq!(d["percent"], pct);
            assert_eq!(d["charging"], charging);
            assert_eq!(d["via"], "HID Input");
            let bars = u8::from_str_radix(&bytes[3..], 16).unwrap() & 0x0f;
            assert_eq!(d["level"], format!("{bars}/15"));
            assert_eq!(d["batteries"][0]["level"], d["level"]);
        }
        assert!(command("preview", json!({"json":INPUT,"packet":"03 88"})).is_err());
    }

    #[test]
    fn consumer_collection_is_not_a_blanket_input_or_output_permission() {
        let mut v: Value = serde_json::from_str(EXAMPLE).unwrap();
        v["source"]["usagePage"] = json!(12);
        v["source"]["usage"] = json!(1);
        let valid = |v: &Value| parse_profile(&json!({"json":v.to_string()})).is_ok();
        assert!(valid(&v));
        for (page, usage) in [(12, 2), (1, 2), (1, 6), (7, 1), (13, 1)] {
            let mut wrong = v.clone();
            wrong["source"]["usagePage"] = json!(page);
            wrong["source"]["usage"] = json!(usage);
            assert!(!valid(&wrong));
        }
        v["source"]["query"] = json!({"type":"output","bytes":[1,2],"timeoutMs":400});
        assert!(!valid(&v));
        v["source"]["usagePage"] = json!(0xff00);
        assert!(valid(&v));
        let value = |id, page| HIDP_VALUE_CAPS {
            ReportID: id,
            UsagePage: page,
            ..Default::default()
        };
        let caps = ReportCaps {
            values: vec![
                value(2, 0xff01),
                value(3, 12),
                value(4, 0xff01),
                value(4, 7),
            ],
            buttons: vec![
                HIDP_BUTTON_CAPS {
                    ReportID: 1,
                    UsagePage: 12,
                    LinkUsagePage: 12,
                    LinkUsage: 1,
                    ..Default::default()
                },
                HIDP_BUTTON_CAPS {
                    ReportID: 5,
                    UsagePage: 0xff01,
                    LinkUsagePage: 12,
                    LinkUsage: 1,
                    ..Default::default()
                },
            ],
        };
        assert_eq!(caps.ids(true), vec![2, 5]);
    }

    #[test]
    fn mixed_vendor_and_standard_input_usages_are_never_sampled() {
        assert_eq!(
            vendor_only(&[
                (1, 0xff00),
                (2, 0xff05),
                (1, 0x07),
                (3, 0x0d),
                (4, 0x85),
                (4, 0xff90),
                (2, 0xff06)
            ]),
            vec![2]
        );
        assert!(vendor_only(&[(0, 1), (0, 0xff00)]).is_empty());
        assert_eq!(vendor_only(&[(0, 0xff00)]), vec![0]);
    }

    #[test]
    fn saved_rules_follow_the_same_schema_as_imports() {
        let enabled = Record {
            id: "abcd".into(),
            enabled: true,
            profile: sample(),
        };
        let raw = json!([enabled]).to_string();
        assert_eq!(decode_store(raw.as_bytes()).unwrap().records, vec![enabled]);
        assert!(decode_store(b"[{}]").is_err());
    }
}
