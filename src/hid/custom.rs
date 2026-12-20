//! Declarative local profiles. A profile has no access to paths, arbitrary
//! output reports, scripts or commands. Only the compiled HEART_GET template
//! can send a packet, to a matching Hollyland receiver after explicit consent.
use super::{Device, DeviceInfo, HidApi, blocked, keychron, lark, matched, product};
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

type Result<T> = std::result::Result<T, String>;
const MAX_PROFILES: usize = 64;
const MAX_IMPORT: usize = 8192;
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
    Manual { percent: u8, charging: bool },
    Feature(Layout),
    Input(Layout),
    Heart { pid: u16 },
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
    offset: u16,
    mask: u8,
    min: u8,
    max: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charge: Option<Charge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Charge {
    offset: u16,
    mask: u8,
    #[serde(default)]
    inverted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    enabled: bool,
    profile: Profile,
}

impl Profile {
    fn ids(&self) -> Option<(u16, u16)> {
        match &self.source {
            Source::Manual { .. } => None,
            Source::Feature(f) | Source::Input(f) => Some((f.vid, f.pid)),
            Source::Heart { pid } => Some((0x3547, *pid)),
        }
    }

    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.name.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
        {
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
        if let Some((vid, pid)) = self.ids()
            && (matches!(vid, 0 | 0xffff)
                || matches!(pid, 0 | 0xffff)
                || matches!((vid, pid), (0x1915, 0xac0b) | (0x3554, 0xfb40))
                || matched(vid, pid))
        {
            return Err("标识无效、属于固件接口或已由内置驱动管理".into());
        }
        match &self.source {
            Source::Manual { percent, .. } if *percent > 100 => Err("手动电量应为 0 至 100".into()),
            Source::Feature(f) | Source::Input(f) => f.validate(),
            Source::Heart { .. } if self.kind != "microphone" => {
                Err("HEART_GET 仅适用于兼容的无线麦克风".into())
            }
            _ => Ok(()),
        }
    }

    fn decode(&self, id: &str, packet: &[u8]) -> Result<Device> {
        let key = format!("custom:{id}");
        let mut d = Device {
            key,
            kind: self.kind.clone(),
            name: self.name.trim().into(),
            ..Default::default()
        };
        match &self.source {
            Source::Manual { percent, charging } => {
                d.percent = i32::from(*percent);
                d.charging = *charging;
                d.via = "Manual".into();
            }
            Source::Feature(f) | Source::Input(f) => {
                (d.percent, d.charging) = f.decode(packet)?;
                d.via = if matches!(self.source, Source::Input(_)) {
                    "HID Input"
                } else {
                    "HID Feature"
                }
                .into();
                d.detail = format!("{:04X}:{:04X}", f.vid, f.pid);
            }
            Source::Heart { .. } => {
                d = lark::decode(packet, &d.key).ok_or("HEART_GET 响应格式不符")?;
                d.name = self.name.trim().into();
            }
        }
        Ok(d)
    }
}

impl Layout {
    fn validate(&self) -> Result<()> {
        if self.usage_page < 0xff00 || self.usage == 0 {
            return Err("只可读取厂商自定义用途页及非零用途".into());
        }
        if !(2..=256).contains(&self.length) || self.offset == 0 || self.offset >= self.length {
            return Err("报告长度应为 2 至 256，电量偏移须在报告 ID 之后且小于长度".into());
        }
        if self.prefix.len() > 16 || self.prefix.len() >= usize::from(self.offset) {
            return Err("固定前缀最多 16 字节，不能覆盖电量字节".into());
        }
        if self.mask == 0 || self.min >= self.max {
            return Err("掩码不能为零，最小值须小于最大值".into());
        }
        let bits = self.mask >> self.mask.trailing_zeros();
        if bits & bits.wrapping_add(1) != 0 || self.max > bits {
            return Err("电量掩码需为连续位，且能表示整个量程".into());
        }
        if let Some(c) = &self.charge
            && (c.offset >= self.length
                || usize::from(c.offset) <= self.prefix.len()
                || !c.mask.is_power_of_two()
                || (c.offset == self.offset && c.mask & self.mask != 0))
        {
            return Err("充电位须在报告内，掩码仅含一位，不能与前缀或电量重叠".into());
        }
        Ok(())
    }
    fn decode(&self, r: &[u8]) -> Result<(i32, bool)> {
        self.validate()?;
        if r.len() != usize::from(self.length)
            || r[0] != self.report_id
            || !r[1..].starts_with(&self.prefix)
        {
            return Err("报告长度、报告 ID 或固定前缀不匹配".into());
        }
        let raw = (r[usize::from(self.offset)] & self.mask) >> self.mask.trailing_zeros();
        if !(self.min..=self.max).contains(&raw) {
            return Err("原始电量超出量程，已丢弃读数".into());
        }
        let range = i32::from(self.max - self.min);
        let value = (i32::from(raw - self.min) * 100 + range / 2) / range;
        let charging = self
            .charge
            .as_ref()
            .is_some_and(|c| (r[usize::from(c.offset)] & c.mask != 0) ^ c.inverted);
        Ok((value, charging))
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
    records: Vec<Record>,
    verified: BTreeSet<String>,
    cache: BTreeMap<String, (Instant, Device)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
fn with_state<T>(f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let mut guard = STATE.lock().map_err(|_| "配置暂不可用")?;
    if guard.is_none() {
        *guard = Some(State {
            records: load()?,
            ..Default::default()
        });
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
        if r.enabled
            && let Some(pair) = r.profile.ids()
            && !products.insert(pair)
        {
            return Err("该 VID / PID 已有启用的配置，请先停用原设备".into());
        }
    }
    Ok(())
}

fn load() -> Result<Vec<Record>> {
    let file = match fs::File::open(crate::monitor::data_dir().join("profiles.json")) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_STORE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_STORE {
        return Err("profiles.json 超过 256 KiB".into());
    }
    let records: Vec<Record> = serde_json::from_slice(&bytes)
        .map_err(|e| format!("profiles.json 解析失败，原文件已保留。{e}"))?;
    check_records(&records)?;
    Ok(records)
}

fn persist(records: &[Record]) -> Result<()> {
    let path = crate::monitor::data_dir();
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    let tmp = path.join(format!("profiles.{}.tmp", new_id()));
    let data = serde_json::to_vec_pretty(records).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_STORE {
        return Err("配置过大".into());
    }
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let written = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| fs::rename(&tmp, path.join("profiles.json"))) {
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
    with_state(|s| {
        Ok(s.records
            .iter()
            .any(|r| r.profile.ids() == Some((vid, pid))))
    })
    .unwrap_or(true)
}

impl Record {
    fn offline(&self) -> Device {
        Device {
            key: format!("custom:{}", self.id),
            name: self.profile.name.trim().into(),
            kind: self.profile.kind.clone(),
            via: "USB HID".into(),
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

    fn apply(
        &mut self,
        action: &str,
        data: &Value,
        write: impl FnOnce(&[Record]) -> Result<()>,
    ) -> Result<Value> {
        let next = self.replace(action, data)?;
        // A failed disk write must leave the previous binding and read intact.
        write(&next)?;
        if let Some(id) = data["id"].as_str() {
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
                    enabled: profile.ids().is_none(),
                    profile,
                });
            } else {
                let slot = records
                    .iter_mut()
                    .find(|r| r.id == id)
                    .ok_or("该设备已删除")?;
                // Every edited hardware binding must pass a new one-shot read.
                slot.enabled =
                    slot.enabled && slot.profile.ids().is_none() && profile.ids().is_none();
                slot.profile = profile;
            }
        } else {
            let old = self.lookup(id)?;
            match action {
                "delete" if data["confirm"] == true => records.retain(|r| r.id != id),
                "toggle" => {
                    let enabled = data["enabled"].as_bool().ok_or("请指定要启用还是停用")?;
                    if enabled
                        && old.profile.ids().is_some()
                        && (data["confirm"] != true || !self.verified.contains(id))
                    {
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
            return Err("导入文件不能超过 8 KiB".into());
        }
        serde_json::from_str(raw.trim_start_matches('\u{feff}'))
    } else {
        serde_json::from_value(data["profile"].clone())
    }
    .map_err(|e| format!("配置格式错误。{e}"))?;
    p.validate()?;
    Ok(p)
}

// Only inspect descriptor metadata for candidate discovery. Read no events,
// paths or serial numbers into the value returned to the webview.
struct Descriptor {
    handle: OwnedHandle,
    data: PHIDP_PREPARSED_DATA,
    caps: HIDP_CAPS,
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
        };
        if unsafe { HidP_GetCaps(data, &mut d.caps) } != HIDP_STATUS_SUCCESS
            || (d.caps.UsagePage, d.caps.Usage) != (info.usage_page(), info.usage())
        {
            return None;
        }
        Some(d)
    }

    fn report_ids(&self, ty: HIDP_REPORT_TYPE) -> Vec<u8> {
        let c = &self.caps;
        let (mut n, mut m) = if ty == HidP_Input {
            (c.NumberInputValueCaps, c.NumberInputButtonCaps)
        } else if ty == HidP_Output {
            (c.NumberOutputValueCaps, c.NumberOutputButtonCaps)
        } else {
            (c.NumberFeatureValueCaps, c.NumberFeatureButtonCaps)
        };
        let mut ids = BTreeSet::new();
        if (1..=1024).contains(&n) {
            let mut v = vec![HIDP_VALUE_CAPS::default(); usize::from(n)];
            // SAFETY: count matches vector length, descriptor outlives both calls.
            if unsafe { HidP_GetValueCaps(ty, v.as_mut_ptr(), &mut n, self.data) }
                == HIDP_STATUS_SUCCESS
            {
                for cap in v.iter().take(usize::from(n)) {
                    // Standard battery usages are handled by the generic driver.
                    if matches!(cap.UsagePage, 0x06 | 0x84 | 0x85) {
                        return Vec::new();
                    }
                    if cap.UsagePage >= 0xff00 {
                        ids.insert(cap.ReportID);
                    }
                }
            }
        }
        if (1..=1024).contains(&m) {
            let mut v = vec![HIDP_BUTTON_CAPS::default(); usize::from(m)];
            if unsafe { HidP_GetButtonCaps(ty, v.as_mut_ptr(), &mut m, self.data) }
                == HIDP_STATUS_SUCCESS
            {
                for cap in v.iter().take(usize::from(m)) {
                    if cap.UsagePage >= 0xff00 {
                        ids.insert(cap.ReportID);
                    }
                }
            }
        }
        ids.into_iter().collect()
    }

    fn heart(&self, info: &DeviceInfo) -> bool {
        let c = &self.caps;
        info.vendor_id() == 0x3547
            && c.UsagePage == 0xff90
            && c.Usage == 1
            && c.InputReportByteLength == 64
            && c.OutputReportByteLength == 64
            && product(info, "").to_ascii_lowercase().contains("lark")
            && self.report_ids(HidP_Input).contains(&0x55)
            && self.report_ids(HidP_Output).contains(&0x55)
    }

    fn read(&self, layout: &Layout, input: bool) -> Result<Vec<u8>> {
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
        if layout.length != len || !self.report_ids(ty).contains(&layout.report_id) {
            return Err("报告长度或 ID 与设备声明不符，已停止读取".into());
        }
        let mut r = vec![0; usize::from(len)];
        r[0] = layout.report_id;
        // SAFETY: the report ID and byte length match capabilities from this
        // very handle. Neither of these Win32 calls sends an output payload.
        if !unsafe {
            read(
                self.handle.as_raw_handle(),
                r.as_mut_ptr().cast(),
                u32::from(len),
            )
        } {
            return Err("设备不支持读取所选报告或正在被占用".into());
        }
        Ok(r)
    }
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
                && !matched(vid, pid)
        })
        .collect()
}

fn list_candidates(api: &HidApi) -> Value {
    let mut out = Vec::new();
    for c in candidates(api).into_iter().take(128) {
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
        let heart = d.heart(c);
        if !heart && ins.is_empty() && features.is_empty() {
            continue;
        }
        out.push(json!({
            "vid":c.vendor_id(),"pid":c.product_id(),"usagePage":c.usage_page(),"usage":c.usage(),
            "name":product(c,"USB HID"), "input":input,"feature":feature,
            "inputIds":ins,"featureIds":features,"heart":heart
        }));
    }
    Value::Array(out)
}

fn read_one(api: &HidApi, record: &Record) -> Result<Device> {
    let p = &record.profile;
    p.validate()?;
    let (page, usage) = match &p.source {
        Source::Heart { .. } => (0xff90, 1),
        Source::Input(f) | Source::Feature(f) => (f.usage_page, f.usage),
        Source::Manual { .. } => return Err("手动设备无需实机读取".into()),
    };
    let mut matches = candidates(api).into_iter().filter(|c| {
        p.ids() == Some((c.vendor_id(), c.product_id()))
            && (page, usage) == (c.usage_page(), c.usage())
    });
    let c = matches
        .next()
        .ok_or("未找到符合条件的 USB 设备，或已被安全规则排除")?;
    if matches.next().is_some() {
        return Err("多个接口同时匹配，请仅连接一台目标设备".into());
    }
    let desc = Descriptor::open(c).ok_or("无法检查设备描述符")?;
    if !record.current() || blocked(c) {
        return Err("设备已被忽略或配置已变更".into());
    }
    match &p.source {
        Source::Heart { .. } => {
            if !desc.heart(c) {
                return Err("不是具有匹配报告的 LARK 接收器，已停止读取".into());
            }
            let device = c.open_device(api).map_err(|_| "无法打开接收器")?;
            if !record.current() || blocked(c) {
                return Err("配置已变更".into());
            }
            super::query(&device, &lark::HEART_GET, 750, |r| {
                p.decode(&record.id, r).ok()
            })
            .ok_or_else(|| "未收到有效的 HEART_GET 响应".into())
        }
        Source::Input(f) | Source::Feature(f) => p.decode(
            &record.id,
            &desc.read(f, matches!(p.source, Source::Input(_)))?,
        ),
        Source::Manual { .. } => Err("手动设备无需实机读取".into()),
    }
}

/// Keep one outstanding OS operation at most. A stalled synchronous HID driver
/// cannot block the desktop, schedule duplicate requests or monopolise a lock.
fn bounded<T: Send + 'static>(f: impl FnOnce(&HidApi) -> Result<T> + Send + 'static) -> Result<T> {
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
    rx.recv_timeout(Duration::from_millis(1800))
        .map_err(|_| "设备读取超时")?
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
                    && r.profile.ids().is_some()
                    && s.cache.get(&r.id).is_none_or(|(t, _)| {
                        t.elapsed().as_secs() >= u64::from(r.profile.interval_sec)
                    })
            })
            .map(|r| (s.cache.get(&r.id).map(|v| v.0), r.clone()))
            .collect::<Vec<_>>())
    })
    .unwrap_or_default();
    if !due.is_empty() {
        due.sort_by_key(|v| v.0);
        let deadline = Instant::now() + Duration::from_millis(1750);
        let _ = bounded(move |api| {
            for (_, r) in due {
                if Instant::now() >= deadline {
                    break;
                }
                let d = read_one(api, &r).unwrap_or_else(|_| r.offline());
                with_state(|s| {
                    if s.records.contains(&r) && Instant::now() < deadline {
                        s.cache.insert(r.id, (started, d));
                    }
                    Ok(())
                })?;
            }
            Ok(())
        });
    }
    with_state(|s| {
        Ok(s.records
            .iter()
            .filter(|r| r.enabled)
            .map(|r| {
                if let Some((vid, pid)) = r.profile.ids() {
                    if !super::ignored(vid, pid)
                        && let Some((t, d)) = s.cache.get(&r.id)
                        && t.elapsed().as_secs() < u64::from(r.profile.interval_sec)
                    {
                        return d.clone();
                    }
                    r.offline()
                } else {
                    r.profile.decode(&r.id, &[]).unwrap_or_else(|_| r.offline())
                }
            })
            .collect())
    })
    .unwrap_or_default()
}

/// Local desktop bridge. validate and preview are pure and safe in demo mode.
pub fn command(action: &str, data: Value) -> Result<Value> {
    match action {
        "validate" => Ok(json!(parse_profile(&data)?)),
        "preview" => {
            let p = parse_profile(&data)?;
            let bytes = if p.ids().is_none() {
                vec![]
            } else {
                packet(data["packet"].as_str().unwrap_or_default())?
            };
            Ok(json!(p.decode("preview", &bytes)?))
        }
        "list" => with_state(|s| Ok(json!(s.records))),
        "candidates" => bounded(|api| Ok(list_candidates(api))),
        "read" => {
            if data["confirm"] != true {
                return Err("请先确认设备及读取协议".into());
            }
            let id = data["id"].as_str().ok_or("请先保存设备")?.to_owned();
            let record = with_state(|s| {
                let r = s.lookup(&id)?;
                if r.profile.ids().is_none() {
                    return Err("手动设备无需实机读取".into());
                }
                if s.records.iter().any(|other| {
                    other.id != id && other.enabled && other.profile.ids() == r.profile.ids()
                }) {
                    return Err("该设备已由其他配置读取，请先停用冲突的配置".into());
                }
                let r = r.clone();
                s.verified.remove(&id);
                Ok(r)
            })?;
            let current = record.clone();
            let d = bounded(move |api| read_one(api, &current))?;
            with_state(|s| {
                if !s.records.contains(&record) {
                    return Err("操作期间配置已变更，请重新测试".into());
                }
                s.verified.insert(id.clone());
                if record.enabled {
                    s.cache.insert(id, (Instant::now(), d.clone()));
                }
                Ok(json!(d))
            })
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
            obj["source"] = json!({"type":"heart","pid":pid});
            obj["kind"] = json!("microphone");
            assert!(parse_profile(&json!({"profile":obj})).is_err());
        }
    }

    #[test]
    fn scaled_input_bitfield_and_active_low_charging() {
        let mut p = sample();
        let Source::Feature(mut f) = p.source else {
            panic!()
        };
        f.mask = 0x3c;
        f.min = 2;
        f.max = 10;
        f.charge = Some(Charge {
            offset: 2,
            mask: 1,
            inverted: true,
        });
        assert_eq!(f.decode(&[1, 170, 24, 0]).unwrap(), (50, true));
        assert_eq!(f.decode(&[1, 170, 41, 0]).unwrap(), (100, false));
        assert!(f.decode(&[1, 170, 0, 0]).is_err());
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
    fn manual_reading_stable_key_no_hid_and_duplicate_bindings_rejected() {
        let mut p = sample();
        p.source = Source::Manual {
            percent: 42,
            charging: true,
        };
        let mut s = State::default();
        s.records = s.replace("save", &json!({"profile":p})).unwrap();
        let r = &s.records[0];
        assert!(r.enabled && r.profile.ids().is_none());
        let d = r.profile.decode(&r.id, &[]).unwrap();
        assert_eq!(d.key, format!("custom:{}", r.id));
        assert!(d.charging && d.percent == 42);
        p.source = Source::Manual {
            percent: 101,
            charging: false,
        };
        assert!(p.validate().is_err());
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
}
