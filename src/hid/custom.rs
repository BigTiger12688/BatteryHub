//! Custom USB battery profiles. Discovery reads descriptors only. A sample
//! compares selected vendor-defined reports against a known battery percentage
//! in memory. Complete vendor reports require a separate scoped capture binding.
use super::profile_policy;
use super::{Device, DeviceInfo, HidApi, blocked, keychron, matched, product};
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
pub use assistant::capture::usb_status;
pub(crate) use assistant::capture::{CaptureBinding, USB_MAX_MS, UsbProgress, captured_test};
mod catalog;
pub(crate) mod flow;
mod lab;
mod layout;
pub(crate) mod sequence;
mod support_trial;
mod transaction;
pub use catalog::{activate_library, validate_library};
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
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
    report_id: u8,
    length: u16,
    #[serde(default)]
    prefix: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
    mask: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charge: Option<Flag>,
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

fn valid_label(s: &str, limit: usize) -> bool {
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

    fn ids(&self) -> (u16, u16) {
        let f = self.layout();
        (f.vid, f.pid)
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
        self.layout().validate()?;
        self.validate_plan()
    }

    fn via(&self) -> &'static str {
        if let Some(driver) = self.layout().shared_input() {
            return driver.via;
        }
        match self.layout().connection {
            Some(Connection::Receiver) => "2.4 GHz",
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
            kind: self.kind.clone(),
            name: self.name.trim().into(),
            via: self.via().into(),
            detail: format!("{:04X}:{:04X}", f.vid, f.pid),
            ..Default::default()
        };
        if let Some(driver) = f.shared_input()
            && !matches!(packets, [p] if (driver.valid_frame)(p.as_ref()))
        {
            return Err("报告长度、报告 ID 或固定前缀不匹配".into());
        }
        if let [packet] = packets {
            f.decode(packet.as_ref(), &mut device)?;
        } else {
            f.decode_set(packets, &mut device)?;
        }
        Ok(device)
    }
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
        *guard = Some(load()?);
    }
    f(guard.as_mut().ok_or("无法访问自定义设备配置")?)
}

fn check_records(records: &[Record]) -> Result<()> {
    if records.len() > MAX_PROFILES {
        return Err("最多保存 64 个设备".into());
    }
    let mut ids = BTreeSet::new();
    let mut products = BTreeSet::new();
    for r in records {
        r.profile.validate()?;
        if r.id.len() > 32
            || r.id.is_empty()
            || !r.id.bytes().all(|b| b.is_ascii_hexdigit())
            || !ids.insert(&r.id)
        {
            return Err("设备标识无效或重复".into());
        }
        if r.enabled && !products.insert(r.profile.ids()) {
            return Err("该 VID / PID 已有启用的配置，请先停用原设备".into());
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
    let records: Vec<Record> = serde_json::from_slice(bytes)
        .map_err(|e| format!("profiles.json 解析失败，原文件已保留。{e}"))?;
    check_records(&records)?;
    Ok(State {
        records,
        ..State::default()
    })
}

fn persist(records: &[Record]) -> Result<()> {
    let data = serde_json::to_vec_pretty(records).map_err(|e| e.to_string())?;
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
    if catalog::reserved((vid, pid)) {
        return true;
    }
    if SAMPLING
        .lock()
        .map_or(true, |pair| *pair == Some((vid, pid)))
    {
        return true;
    }
    with_state(|s| Ok(s.records.iter().any(|r| r.profile.ids() == (vid, pid)))).unwrap_or(true)
}

impl Record {
    fn offline(&self) -> Device {
        Device {
            key: format!("custom:{}", self.id),
            name: self.profile.name.trim().into(),
            kind: self.profile.kind.clone(),
            via: self.profile.via().into(),
            batteries: self.profile.layout().offline_batteries(),
            connected: false,
            ..Default::default()
        }
    }
    fn current(&self) -> bool {
        with_state(|s| Ok(s.records.contains(self))).unwrap_or(false)
    }
}

impl State {
    fn lookup(&self, id: &str) -> Result<&Record> {
        self.records
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| "找不到该设备，请刷新列表".into())
    }

    fn verify_read(&mut self, record: &Record, d: &Device) -> Result<()> {
        self.verified.remove(&record.id);
        if !self.records.contains(record) || d.key != format!("custom:{}", record.id) {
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

    fn apply(
        &mut self,
        action: &str,
        data: &Value,
        write: impl FnOnce(&[Record]) -> Result<()>,
    ) -> Result<Value> {
        let next = self.replace(action, data)?;
        // A failed disk write must leave the previous binding and read intact.
        write(&next)?;
        self.pending.clear();
        if let Some(id) = data["id"].as_str() {
            self.sessions.remove(id);
            self.cache.remove(id);
            self.verified.remove(id);
        }
        self.records = next;
        Ok(json!(self.records))
    }

    fn replace(&self, action: &str, data: &Value) -> Result<Vec<Record>> {
        let mut records = self.records.clone();
        let id = data["id"].as_str().unwrap_or("");
        if action == "save" {
            let profile = parse_profile(data)?;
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
                // Every edited hardware binding must pass a new one-shot read.
                slot.enabled = false;
                slot.profile = profile;
            }
        } else {
            self.lookup(id)?;
            match action {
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

fn parse_profile(data: &Value) -> Result<Profile> {
    let p: Profile = if let Some(raw) = data["json"].as_str() {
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
    p.validate()?;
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
    fn ids(&self, exclude_buttons: bool) -> Vec<u8> {
        let mut usages: Vec<_> = self
            .values
            .iter()
            .map(|cap| (cap.ReportID, cap.UsagePage))
            .collect();
        usages.extend(self.buttons.iter().map(|cap| {
            (
                cap.ReportID,
                if exclude_buttons { 0 } else { cap.UsagePage },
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
            .map(|caps| caps.ids(false))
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

fn candidates(api: &HidApi) -> Vec<&DeviceInfo> {
    let excluded: BTreeSet<_> = api
        .device_list()
        .filter(|c| {
            blocked(c)
                || keychron::candidate(c)
                || !matches!(c.bus_type(), hidapi::BusType::Usb)
                || matches!(c.usage_page(), 0x0d | 0x84 | 0x85)
        })
        .map(|c| (c.vendor_id(), c.product_id()))
        .collect();
    api.device_list()
        .filter(|c| {
            let (vid, pid) = (c.vendor_id(), c.product_id());
            c.usage_page() >= 0xff00
                && c.usage() != 0
                && !excluded.contains(&(vid, pid))
                && (accepts_product(vid, pid)
                    || profile_policy::shared((vid, pid))
                        .is_some_and(|d| d.collection == (c.usage_page(), c.usage())))
        })
        .collect()
}

fn identity(c: &DeviceInfo) -> (u16, u16, u16, u16) {
    (c.vendor_id(), c.product_id(), c.usage_page(), c.usage())
}

fn list_candidates(api: &HidApi) -> Value {
    let mut out = Vec::new();
    let candidates = candidates(api);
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
        if ins.is_empty() && features.is_empty() {
            continue;
        }
        out.push(json!({
            "vid":key.0,"pid":key.1,"usagePage":key.2,"usage":key.3,
            "release":d.release,
            "name":product(c,"USB HID"), "input":input,"feature":feature,
            "output":d.caps.OutputReportByteLength,"outputIds":d.safe_ids(HidP_Output),
            "inputIds":ins,"featureIds":features, "ambiguous":duplicates.contains(&key)
        }));
    }
    Value::Array(out)
}

fn read_report(
    api: &HidApi,
    layout: &Layout,
    input: bool,
    permission: impl FnOnce() -> bool,
) -> Result<Vec<u8>> {
    let (c, desc) = open_report(api, layout)?;
    if !permission() || blocked(c) {
        return Err("设备已被忽略或配置已变更".into());
    }
    desc.read(layout, input)
}

fn open_report<'a>(api: &'a HidApi, layout: &Layout) -> Result<(&'a DeviceInfo, Descriptor)> {
    layout.validate()?;
    if super::ignored(layout.vid, layout.pid) {
        return Err("设备已被忽略，请先在设置中恢复读取".into());
    }
    let mut matches = candidates(api)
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
        return record.poll_session(api, c, &d, deadline, session);
    }
    drop(session);
    p.collect(&record.id, api, c, &d, deadline, || record.current())
}

// Keep the receiver's native timer, path key and history. A confirmed personal
// rule can reinterpret the same response without polling the device twice.
pub(super) struct PollOverride(Profile);

impl PollOverride {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sample {
    #[serde(rename = "type")]
    mode: SampleMode,
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
    report_id: u8,
    length: u16,
    percent: u8,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum SampleMode {
    Feature,
    Input,
}

impl Sample {
    fn parse(data: Value) -> Result<Self> {
        if data["confirm"] != true {
            return Err("请确认本次只读比对".into());
        }
        if !data["percent"]
            .as_u64()
            .is_some_and(|n| (1..=100).contains(&n))
        {
            return Err("请填写设备当前显示的 1 至 100 的整数电量".into());
        }
        let sample: Self =
            serde_json::from_value(data).map_err(|_| "无法识别报告信息，请重新查找并选择设备")?;
        sample.layout().validate()?;
        Ok(sample)
    }

    fn layout(&self) -> Layout {
        Layout {
            vid: self.vid,
            pid: self.pid,
            usage_page: self.usage_page,
            usage: self.usage,
            report_id: self.report_id,
            length: self.length,
            prefix: vec![],
            prefix_mask: vec![],
            query: None,
            reports: vec![],
            offset: Some(1),
            mask: Some(0xff),
            min: Some(0),
            max: Some(100),
            charge: None,
            connection: None,
            batteries: None,
        }
    }

    /// A sample never returns the underlying bytes. Report ID is always
    /// excluded, and positions with non-matching values remain undisclosed.
    fn compare(&self, r: &[u8]) -> Result<Value> {
        if !self.confirm || !(1..=100).contains(&self.percent) {
            return Err("请确认本次只读比对".into());
        }
        if r.len() != usize::from(self.length) || r.first() != Some(&self.report_id) {
            return Err("报告长度、报告 ID 或固定前缀不匹配".into());
        }
        let matches: Vec<_> = r
            .iter()
            .copied()
            .enumerate()
            .skip(1)
            .filter_map(|(offset, b)| {
                let mask = if b == self.percent {
                    255
                } else if b & 0x7f == self.percent {
                    127
                } else {
                    return None;
                };
                Some(json!({"offset":offset,"mask":mask}))
            })
            .collect();
        Ok(json!({"percent":self.percent,"matches":matches}))
    }

    fn run(self, api: &HidApi, deadline: Instant) -> Result<Value> {
        let pair = (self.vid, self.pid);
        // The caller opts into one comparison. This does not verify any
        // stored rule or give the application permission to start polling.
        if !self.confirm {
            return Err("请确认本次只读比对".into());
        }
        if with_state(|s| {
            Ok(s.records
                .iter()
                .any(|r| r.enabled && r.profile.ids() == pair))
        })? {
            return Err("正在监测该设备，请先停用原配置再比对".into());
        }
        let bytes = read_report(
            api,
            &self.layout(),
            matches!(self.mode, SampleMode::Input),
            || Instant::now() < deadline,
        )?;
        self.compare(&bytes)
    }
}

// One consent covers only the listed vendor reports on one product. Validate
// the entire request before any read and recheck the live descriptor per ID.
fn sample_batch(data: Value) -> Result<Vec<Sample>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Batch {
        reports: Vec<Value>,
        percent: u8,
        confirm: bool,
    }
    let batch: Batch =
        serde_json::from_value(data).map_err(|_| "无法识别报告信息，请重新查找并选择设备")?;
    if !(1..=12).contains(&batch.reports.len()) {
        return Err("请选择同一设备的 1 至 12 份不同报告".into());
    }
    let mut product = None;
    let mut ids = BTreeSet::new();
    batch
        .reports
        .into_iter()
        .map(|mut data| {
            let obj = data
                .as_object_mut()
                .ok_or("无法识别报告信息，请重新查找并选择设备")?;
            if obj.insert("percent".into(), json!(batch.percent)).is_some()
                || obj.insert("confirm".into(), json!(batch.confirm)).is_some()
            {
                return Err("无法识别报告信息，请重新查找并选择设备".into());
            }
            let sample = Sample::parse(data)?;
            let pair = (sample.vid, sample.pid);
            if *product.get_or_insert(pair) != pair
                || !ids.insert((
                    sample.usage_page,
                    sample.usage,
                    matches!(sample.mode, SampleMode::Input),
                    sample.report_id,
                ))
            {
                return Err("请选择同一设备的 1 至 12 份不同报告".into());
            }
            Ok(sample)
        })
        .collect()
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
            let result = HidApi::new()
                .map_err(|_| "无法枚举 HID 设备".to_string())
                .and_then(|api| f(&api));
            drop(guard);
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(timeout).map_err(|_| "设备读取超时")?
}

/// Return one entry for every enabled device, including an explicit offline
/// entry on missing/invalid responses. Reuse readings only until the next poll.
pub fn poll() -> Vec<Device> {
    // The desktop schedules from each poll's start. Anchoring to completion
    // would turn a 3 s interval into 6 s whenever a request takes >0 ms.
    let started = Instant::now();
    let mut due = with_state(|s| {
        Ok(s.records
            .iter()
            .filter(|r| {
                r.enabled
                    && r.profile.layout().shared_input().is_none()
                    && s.cache.get(&r.id).is_none_or(|(t, _)| {
                        t.elapsed().as_secs() >= u64::from(r.profile.interval_sec)
                    })
            })
            .map(|r| (s.cache.get(&r.id).map(|v| v.0), r.clone()))
            .collect::<Vec<_>>())
    })
    .unwrap_or_default();
    let official = catalog::enabled();
    if !due.is_empty() || !official.is_empty() {
        due.sort_by_key(|v| v.0);
        let deadline = Instant::now() + Duration::from_millis(1750);
        let _ = bounded(move |api| {
            for (_, r) in due {
                if Instant::now() >= deadline {
                    break;
                }
                let d = read_one(api, &r, deadline, true).unwrap_or_else(|_| r.offline());
                with_state(|s| {
                    if s.records.contains(&r) && Instant::now() < deadline {
                        s.cache.insert(r.id, (started, d));
                    }
                    Ok(())
                })?;
            }
            catalog::poll(api, &official, started, deadline);
            Ok(())
        });
    }
    let mut rows: Vec<Device> = with_state(|s| {
        Ok(s.records
            .iter()
            .filter(|r| r.enabled && r.profile.layout().shared_input().is_none())
            .map(|r| {
                let (vid, pid) = r.profile.ids();
                if !super::ignored(vid, pid)
                    && let Some((t, d)) = s.cache.get(&r.id)
                    && t.elapsed().as_secs() < u64::from(r.profile.interval_sec)
                {
                    return d.clone();
                }
                r.offline()
            })
            .collect())
    })
    .unwrap_or_default();
    rows.extend(catalog::visible());
    rows
}

/// Local desktop bridge. validate and preview are pure and safe in demo mode.
pub fn command(action: &str, data: Value) -> Result<Value> {
    match action {
        "lab" => lab::run(data),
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
        "validate" => Ok(json!(parse_profile(&data)?)),
        "preview" => {
            let p = parse_profile(&data)?;
            let frames = packets(&data["packet"])?;
            Ok(json!(p.decode_set("preview", &frames)?))
        }
        "list" => with_state(|s| Ok(json!(s.records))),
        "candidates" => bounded(|api| Ok(list_candidates(api))),
        "sample" => {
            let requests = sample_batch(data)?;
            let deadline = Instant::now() + Duration::from_millis(1600);
            bounded(move |api| {
                // sample_batch validated a nonempty list for one model. Keep
                // experimental polling away until the entire batch is done.
                let _guard = Sampling::start((requests[0].vid, requests[0].pid))?;
                let mut results = Vec::with_capacity(requests.len());
                for sample in requests {
                    if Instant::now() >= deadline {
                        return Err("设备读取超时".into());
                    }
                    match sample.run(api, deadline) {
                        Ok(item) => results.push(item),
                        // A device may declare a report it does not implement.
                        Err(e) if e == "设备不支持读取所选报告或正在被占用" => {
                            results.push(Value::Null)
                        }
                        Err(e) => return Err(e),
                    }
                }
                if results.iter().all(Value::is_null) {
                    return Err("设备不支持读取所选报告或正在被占用".into());
                }
                Ok(Value::Array(results))
            })
        }
        "read" => {
            if data["confirm"] != true {
                return Err("请先确认设备及读取协议".into());
            }
            let id = data["id"].as_str().ok_or("请先保存设备")?.to_owned();
            let record = with_state(|s| {
                let r = s.lookup(&id)?;
                if s.records.iter().any(|other| {
                    other.id != id && other.enabled && other.profile.ids() == r.profile.ids()
                }) {
                    return Err("该设备已由其他配置读取，请先停用冲突的配置".into());
                }
                r.profile.require_query_consent(&data)?;
                let r = r.clone();
                s.verified.remove(&id);
                Ok(r)
            })?;
            let current = record.clone();
            let deadline = Instant::now() + Duration::from_millis(1650);
            let d = bounded(move |api| read_one(api, &current, deadline, false))?;
            with_state(|s| s.verify_read(&record, &d))?;
            Ok(json!(d))
        }
        "save" | "delete" | "toggle" => {
            let result = with_state(|s| s.apply(action, &data, persist))?;
            super::notify_change();
            Ok(result)
        }
        _ => Err("未知的设备操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../../docs/custom-device.example.json");
    fn sample() -> Profile {
        parse_profile(&json!({"json":EXAMPLE})).unwrap()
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
        let edit = json!({"id":r.id,"profile":sample()});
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

    fn request() -> Value {
        json!({"type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
            "reportId":75,"length":5,"percent":75,"confirm":true})
    }

    #[test]
    fn opt_in_sample_only_exposes_matching_positions_never_report_id_or_other_data() {
        let sample = Sample::parse(request()).unwrap();
        let first = sample.compare(&[75, 0, 75, 203, 51]).unwrap();
        assert_eq!(
            first,
            json!({"percent":75,"matches":[{"offset":2,"mask":255},{"offset":3,"mask":127}]})
        );
        assert_eq!(
            sample.compare(&[75, 0, 0, 0, 51]).unwrap(),
            json!({"percent":75,"matches":[]})
        );
        let mut next = request();
        next["percent"] = json!(71);
        let sample = Sample::parse(next).unwrap();
        assert_eq!(
            sample.compare(&[75, 0, 71, 203, 51]).unwrap(),
            json!({"percent":71,"matches":[{"offset":2,"mask":255}]})
        );
        assert!(sample.compare(&[75, 0, 71, 203]).is_err());
        assert!(sample.compare(&[77, 0, 71, 203, 51]).is_err());
    }

    #[test]
    fn invalid_sample_requests_rejected_before_enumeration() {
        for (key, value) in [
            ("confirm", json!(false)),
            ("percent", json!(0)),
            ("percent", json!(101)),
            ("percent", json!(45.5)),
            ("type", json!("output")),
            ("usagePage", json!(1)),
            ("length", json!(257)),
            ("request", json!([85, 170])),
            ("path", json!("invalid")),
            ("usage", json!(0)),
        ] {
            let mut data = request();
            data[key] = value;
            assert!(Sample::parse(data).is_err(), "{key}");
        }
        for pid in [0x0411, 0x0412] {
            let mut data = request();
            data["vid"] = json!(0x3547);
            data["pid"] = json!(pid);
            assert!(Sample::parse(data).is_err());
        }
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

    #[test]
    fn batch_requires_unique_reports_one_product_and_explicit_consent() {
        let mut a = request();
        a.as_object_mut().unwrap().remove("percent");
        a.as_object_mut().unwrap().remove("confirm");
        let mut b = a.clone();
        b["type"] = json!("input");
        let batch = |reports: Value| json!({"reports":reports,"percent":75,"confirm":true});
        let valid = batch(json!([a, b]));
        assert_eq!(sample_batch(valid.clone()).unwrap().len(), 2);
        assert!(sample_batch(batch(json!([a, a]))).is_err());
        assert!(sample_batch(batch(json!([]))).is_err());
        let mut missing = valid.clone();
        missing["confirm"] = json!(false);
        assert!(sample_batch(missing).is_err());
        let mut mixed = valid;
        mixed["reports"][1]["pid"] = json!(43982);
        assert!(sample_batch(mixed).is_err());
        let mut reports = Vec::new();
        for id in 0..=12 {
            a["reportId"] = json!(id);
            reports.push(a.clone());
        }
        assert!(sample_batch(batch(json!(reports))).is_err());
    }
}
