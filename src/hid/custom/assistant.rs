//! All application, CLI and assistant paths share one constrained data model.
//! A report description, a comparison and an approval are distinct operations.
//! No HID handles, paths or write primitive are exposed to clients. A separate
//! grant is required to share complete, selected vendor reports.
pub(crate) mod capture;
use super::*;

const MAX_READS: usize = 12;
const MAX_FIELDS: usize = 16;
const NO_TARGET: &str = "未找到对应的 USB 接口，请重新连接并查找设备";
const AMBIGUOUS: &str = "多个接口同时匹配，请仅连接一台目标设备";
const MANAGED: &str = "此设备已有内置或标准电量支持，请先查看设备总览";
const CHANGED: &str = "设备或规则已变化，请重新测试";

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Tested {
    profile: Profile,
    batteries: Vec<crate::Component>,
    // This private binding never enters a profile, export, model context or log.
    path: Vec<u8>,
    release: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    #[serde(rename = "type")]
    mode: &'static str,
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
    report_id: u8,
    length: u16,
    output_ids: Vec<u8>,
    output_length: u16,
    feature_ids: Vec<u8>,
    feature_length: u16,
    release: u16,
}
impl Report {
    fn ty(&self) -> HIDP_REPORT_TYPE {
        if self.mode == "input" {
            HidP_Input
        } else {
            HidP_Feature
        }
    }
    fn layout(&self, offset: u16, mask: u8) -> Layout {
        Layout {
            library_rule: None,
            vid: self.vid,
            pid: self.pid,
            usage_page: self.usage_page,
            usage: self.usage,
            report_id: self.report_id,
            length: self.length,
            offset: Some(offset),
            mask: Some(mask),
            min: Some(0),
            max: Some(100),
            prefix: vec![],
            prefix_mask: vec![],
            query: None,
            reports: vec![],
            charge: None,
            low: None,
            full: None,
            voltage: None,
            batteries: None,
            connection: None,
        }
    }
    fn source(&self, offset: u16, mask: u8) -> Source {
        let layout = self.layout(offset, mask);
        if self.mode == "input" {
            Source::Input(layout)
        } else {
            Source::Feature(layout)
        }
    }
}

fn target(data: &Value) -> Result<Product> {
    let number = |key: &str| {
        data[key]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| !matches!(*n, 0 | 0xffff))
            .ok_or("请指定目标设备的厂商编号与产品编号")
    };
    Ok((number("vid")?, number("pid")?))
}

fn same(c: &DeviceInfo, pair: Product) -> bool {
    (c.vendor_id(), c.product_id()) == pair
}

fn label(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || " .-_+()".contains(*c))
        .take(64)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn is_battery(c: &HIDP_VALUE_CAPS) -> bool {
    let usage = match c.UsagePage {
        0x06 => 0x20,
        0x85 => 0x65,
        _ => return false,
    };
    // SAFETY: IsRange selects the actual Windows discriminated union field.
    unsafe {
        if c.IsRange {
            let range = c.Anonymous.Range;
            (range.UsageMin..=range.UsageMax).contains(&usage)
        } else {
            c.Anonymous.NotRange.Usage == usage
        }
    }
}

// Read metadata only. The generic reader owns devices that declare a standard
// battery usage, even if the same product advertises vendor collections.
pub(super) fn has_standard_battery(api: &HidApi, pair: Product) -> bool {
    pair == (0x3654, 0x4a55)
        || api
            .device_list()
            .filter(|c| {
                same(c, pair) && !blocked(c) && matches!(c.bus_type(), hidapi::BusType::Usb)
            })
            .any(|c| {
                let Some(d) = Descriptor::open(c) else {
                    return false;
                };
                [HidP_Input, HidP_Feature].into_iter().any(|ty| {
                    d.fields(ty)
                        .is_some_and(|caps| caps.values.iter().any(is_battery))
                })
            })
}

fn matches_rule(r: &Report, rule: &catalog::Rule) -> bool {
    let p = &rule.profile;
    let l = p.layout();
    r.release == rule.release
        && (r.vid, r.pid) == p.ids()
        && (r.usage_page, r.usage, r.report_id, r.length)
            == (l.usage_page, l.usage, l.report_id, l.length)
        && (r.mode == "input") == matches!(p.source, Source::Input(_))
}

fn field_summary(caps: &ReportCaps) -> Value {
    // Group by report and usage page. A hidden or mixed report is still useful
    // for protocol research, but is never a capture permit.
    let mut groups = std::collections::BTreeMap::<(u8, u16), (usize, usize)>::new();
    for cap in &caps.values {
        groups.entry((cap.ReportID, cap.UsagePage)).or_default().0 += 1;
    }
    for cap in &caps.buttons {
        groups.entry((cap.ReportID, cap.UsagePage)).or_default().1 += 1;
    }
    let fields: Vec<_> = groups.iter().take(32).map(|(&(id, page), &(values, buttons))| {
        json!({"reportId":id,"usagePage":page,"values":values,"buttons":buttons})
    }).collect();
    json!({"groups":fields,"truncated":groups.len()>32})
}

struct Inventory {
    name: String,
    status: &'static str,
    reports: Vec<Report>,
    collections: Vec<Value>,
    rule: Option<catalog::Rule>,
}

impl Inventory {
    fn find(api: &HidApi, pair: Product) -> Result<Self> {
        let mut found = Self {
            name: "USB HID".into(),
            status: "available",
            collections: vec![],
            reports: vec![],
            rule: None,
        };
        if super::super::ignored(pair.0, pair.1) {
            return Err("设备已被忽略，请先在设置中恢复读取".into());
        }
        if matched(pair.0, pair.1) && profile_policy::shared(pair).is_none() {
            found.status = "builtin";
            return Ok(found);
        }
        if accepts_product(pair.0, pair.1) && has_standard_battery(api, pair) {
            found.status = "standard";
            return Ok(found);
        }
        let mut channels: Vec<_> = candidates(api)
            .into_iter()
            .filter(|c| same(c, pair))
            .collect();
        // Media-only collections are useful in the discovery list but must
        // not turn a working vendor interface into an ambiguous receiver.
        // Never pick one of several identical consumer collections.
        if channels
            .iter()
            .any(|c| !consumer_control(c.usage_page(), c.usage()))
        {
            let count = channels
                .iter()
                .filter(|c| consumer_control(c.usage_page(), c.usage()))
                .count();
            channels.retain(|c| {
                !consumer_control(c.usage_page(), c.usage())
                    || (count == 1
                        && Descriptor::open(c).is_some_and(|d| {
                            [
                                (HidP_Input, d.caps.InputReportByteLength),
                                (HidP_Feature, d.caps.FeatureReportByteLength),
                            ]
                            .into_iter()
                            .any(|(ty, len)| (2..=256).contains(&len) && !d.safe_ids(ty).is_empty())
                        }))
            });
        }
        if channels.is_empty() {
            return Err(NO_TARGET.into());
        }
        // Enumeration order can change on reconnect. A restored task
        // compares its complete descriptor list against this stable order.
        channels.sort_by_key(|c| identity(c));
        let name = label(&product(channels[0], "USB HID"));
        if !name.is_empty() {
            found.name = name
        }
        let mut unique = BTreeSet::new();
        let release = channels[0].release_number();
        if channels
            .iter()
            .any(|c| !unique.insert(identity(c)) || release != c.release_number())
        {
            found.status = "ambiguous";
            return Ok(found);
        }
        for c in channels {
            let Some(d) = Descriptor::open(c) else {
                continue;
            };
            if release != d.release {
                return Err(CHANGED.into());
            }
            // Include descriptor metadata even for a collection with no readable
            // data report. Do not include paths, serials, live values or key codes.
            let mut summary = json!({"usagePage":c.usage_page(),"usage":c.usage(),
                "interface":c.interface_number(),"release":release,
                "input":d.caps.InputReportByteLength,"output":d.caps.OutputReportByteLength,
                "feature":d.caps.FeatureReportByteLength});
            if d.caps.OutputReportByteLength > 0
                && let Some(caps) = d.fields(HidP_Output)
            {
                summary["outputFields"] = field_summary(&caps);
            }
            for (mode, ty, len) in [
                ("feature", HidP_Feature, d.caps.FeatureReportByteLength),
                ("input", HidP_Input, d.caps.InputReportByteLength),
            ] {
                if !(2..=256).contains(&len) {
                    continue;
                }
                let Some(caps) = d.fields(ty) else { continue };
                summary[format!("{mode}Fields")] = field_summary(&caps);
                for id in caps.ids(true) {
                    if found.reports.len() >= 256 {
                        return Err("设备声明的报告过多，请按协议导入配置".into());
                    }
                    found.reports.push(Report {
                        mode,
                        vid: pair.0,
                        pid: pair.1,
                        usage_page: c.usage_page(),
                        usage: c.usage(),
                        report_id: id,
                        length: len,
                        output_ids: if consumer_control(c.usage_page(), c.usage()) {
                            vec![]
                        } else {
                            d.safe_ids(HidP_Output)
                        },
                        output_length: if consumer_control(c.usage_page(), c.usage()) {
                            0
                        } else {
                            d.caps.OutputReportByteLength
                        },
                        feature_ids: d.safe_ids(HidP_Feature),
                        feature_length: d.caps.FeatureReportByteLength,
                        release,
                    })
                }
            }
            if found.collections.len() < 32 {
                found.collections.push(summary);
            }
        }
        if found.reports.is_empty() && found.collections.is_empty() {
            return Err("没有可安全读取的厂商数值报告".into());
        }
        if with_state(|s| {
            Ok(s.records
                .iter()
                .any(|r| r.enabled && r.profile.ids() == pair))
        })? {
            found.status = "personal";
        } else if let Some(rule) = catalog::matching(pair, |rule| {
            found.reports.iter().any(|r| matches_rule(r, rule))
        }) {
            found.status = "official";
            found.rule = Some(rule);
        }
        Ok(found)
    }
    fn require_available(&self) -> Result<()> {
        match self.status {
            "ambiguous" => Err(AMBIGUOUS.into()),
            "builtin" | "standard" => Err(MANAGED.into()),
            "personal" => Err("正在监测该设备，请先停用原配置再比对".into()),
            "official" => Err("此设备已匹配官方规则，请先停用该规则".into()),
            _ => Ok(()),
        }
    }
    fn inspect(&self, pair: Product) -> Value {
        json!({"name":self.name,"status":self.status,"vid":pair.0,"pid":pair.1,"reports":self.reports,
            "canSample":!self.reports.is_empty(),"collections":self.collections,
            "metadataOnly": self.status=="available" && self.reports.is_empty() && !self.collections.is_empty()})
    }
}

fn reading_json(device: &Device) -> Value {
    let mut reading = json!({
        "millivolts": device.millivolts,"lowSignal":device.low_signal,"percent": device.percent,
        "charging": device.charging,
        "batteries": device.batteries
    });
    if !device.level.is_empty() {
        reading["level"] = json!(device.level);
    }
    reading
}

fn auto(api: &HidApi, inventory: &Inventory, deadline: Instant) -> Result<Value> {
    let Some(rule) = &inventory.rule else {
        let reason = match inventory.status {
            "builtin" | "standard" => MANAGED,
            "personal" => "设备正在使用个人规则",
            "ambiguous" => AMBIGUOUS,
            _ => "未找到已验证的规则，可授权本机 AI 客户端分析",
        };
        return Ok(json!({"matched":false,"reason":reason}));
    };
    let d = catalog::read(api, rule, deadline, false)?;
    let mut result = reading_json(&d);
    result["matched"] = json!(true);
    result["id"] = json!(rule.id);
    result["profile"] = json!(rule.profile);
    Ok(result)
}

// Only a scalar, absolute, byte-aligned vendor value with a declared percentage
// range can be offered without an independent reading. No buttons, arrays,
// relative controls, 0..255 opaque packets, ranges or padding are candidates.
fn percentage(c: &HIDP_VALUE_CAPS) -> bool {
    c.IsAbsolute
        && !c.IsRange
        && !c.IsAlias
        && c.UsagePage >= 0xff00
        && c.BitSize == 8
        && c.ReportCount == 1
        && c.LogicalMin == 0
        && c.LogicalMax == 100
}

// A reference percentage matching a 0..4 or a 0..15 field by chance
// must not turn that field into a precise percentage.
fn discrete(c: &HIDP_VALUE_CAPS) -> bool {
    c.IsAbsolute
        && !c.IsRange
        && !c.IsAlias
        && c.UsagePage >= 0xff00
        && c.BitSize == 8
        && c.ReportCount == 1
        && c.LogicalMin >= 0
        && c.LogicalMax > c.LogicalMin
        && c.LogicalMax < 100
}

fn offsets(d: &Descriptor, r: &Report, caps: &ReportCaps, for_reference: bool) -> BTreeSet<u16> {
    let mut out = BTreeSet::new();
    for cap in caps
        .values
        .iter()
        .filter(|c| {
            c.ReportID == r.report_id
                && if for_reference {
                    discrete(c)
                } else {
                    percentage(c)
                }
        })
        .take(MAX_FIELDS)
    {
        // SAFETY: both predicates reject range descriptors. The HID parser sees
        // only synthetic local test vectors, never a device handle or real input.
        let usage = unsafe { cap.Anonymous.NotRange.Usage };
        let probe = if for_reference {
            cap.LogicalMax as u8
        } else {
            73
        };
        let mut synthetic = vec![0; usize::from(r.length)];
        synthetic[0] = r.report_id;
        for offset in 1..r.length {
            synthetic[usize::from(offset)] = probe;
            let mut value = 0u32;
            // SAFETY: descriptor and byte slice live for the entire parse.
            let status = unsafe {
                HidP_GetUsageValue(
                    r.ty(),
                    cap.UsagePage,
                    cap.LinkCollection,
                    usage,
                    &mut value,
                    d.data,
                    synthetic.as_ptr(),
                    r.length.into(),
                )
            };
            synthetic[usize::from(offset)] = 0;
            if status == HIDP_STATUS_SUCCESS && value == u32::from(probe) {
                out.insert(offset);
                break;
            }
        }
    }
    out
}

fn fields(
    r: &Report,
    packet: &[u8],
    reference: Option<u8>,
    declared: &BTreeSet<u16>,
) -> Vec<Value> {
    if packet.len() != usize::from(r.length) || packet.first() != Some(&r.report_id) {
        return vec![];
    }
    packet
        .iter()
        .copied()
        .enumerate()
        .skip(1)
        .filter_map(|(index, b)| {
            let at = index as u16;
            let (percent, mask) = match reference {
                Some(_) if declared.contains(&at) => return None,
                Some(n) if n == b => (n, 255),
                Some(n) if n == b & 0x7f => (n, 127),
                None if declared.contains(&at) && b <= 100 => (b, 255),
                _ => return None,
            };
            Some(json!({"source":r.source(at,mask),"percent":percent}))
        })
        .take(MAX_FIELDS + 1)
        .collect()
}

fn observe(
    api: &HidApi,
    inventory: &Inventory,
    reference: Option<u8>,
    deadline: Instant,
) -> Result<Value> {
    inventory.require_available()?;
    let mut out = Vec::new();
    let mut count = 0;
    let mut truncated = inventory.reports.len() > MAX_READS;
    for r in inventory.reports.iter().take(MAX_READS) {
        if Instant::now() >= deadline {
            return Err("设备读取超时".into());
        }
        let l = r.layout(1, 255);
        let (c, d) = open_report(api, &l)?;
        if d.release != r.release {
            return Err(CHANGED.into());
        }
        let caps = d.fields(r.ty()).ok_or("无法检查设备描述符")?;
        if !caps.ids(true).contains(&r.report_id) {
            return Err(CHANGED.into());
        }
        // Without a reference this is the allowlist of percentage fields.
        // With a reference it is the exclusion list of declared coarse fields.
        let declared = offsets(&d, r, &caps, reference.is_some());
        if reference.is_none() && declared.is_empty() {
            continue;
        }
        if blocked(c) || Instant::now() >= deadline {
            return Err(CHANGED.into());
        }
        let packet = match d.read(&l, r.mode == "input") {
            Ok(bytes) => bytes,
            Err(e) if e == "设备不支持读取所选报告或正在被占用" => {
                // A failed report may hide a competing match. Retain visible
                // candidates but never claim uniqueness on partial evidence.
                truncated = true;
                continue;
            }
            Err(e) => return Err(e),
        };
        count += 1;
        out.extend(fields(r, &packet, reference, &declared));
        if out.len() > MAX_FIELDS {
            truncated = true;
            out.truncate(MAX_FIELDS);
            break;
        }
    }
    Ok(
        json!({"fields":out,"reportsRead":count,"truncated":truncated,"needsReference":reference.is_none()&&out.is_empty()}),
    )
}

fn proposal(data: &Value, pair: Product) -> Result<Profile> {
    let profile = parse_profile(data)?;
    if profile.ids() != pair {
        return Err("规则与选中的设备不一致".into());
    }
    Ok(profile)
}

impl Tested {
    fn verify(&self, p: &Profile) -> Result<()> {
        if self.profile != *p {
            return Err("仅可确认实测成功的同一规则".into());
        }
        Ok(())
    }
}

struct Trial {
    profile: Profile,
    path: Vec<u8>,
    release: u16,
    frames: Vec<Vec<u8>>,
}

fn trial(
    api: &HidApi,
    profile: Profile,
    old: Option<&Tested>,
    expected_release: Option<u16>,
    binding: Option<&capture::CaptureBinding>,
    deadline: Instant,
) -> Result<Trial> {
    let inventory = Inventory::find(api, profile.ids())?;
    inventory.require_available()?;
    let l = profile.layout();
    let (c, d) = open_report(api, l)?;
    let input = matches!(profile.source, Source::Input(_));
    let ty = if input { HidP_Input } else { HidP_Feature };
    if !d
        .fields(ty)
        .is_some_and(|caps| caps.ids(true).contains(&l.report_id))
    {
        return Err("所选报告含按钮或不支持的输入字段".into());
    }
    let path = c.path().to_bytes();
    if blocked(c)
        || d.release != c.release_number()
        || expected_release.is_some_and(|version| version != d.release)
        || old.is_some_and(|tested| tested.path != path || tested.release != d.release)
        || Instant::now() >= deadline
    {
        return Err(CHANGED.into());
    }
    if let Some(grant) = binding {
        grant.check_target(&profile, path, d.release)?;
    }
    let frames = profile.collect_frames("test", api, c, &d, deadline, || true)?;
    Ok(Trial {
        profile,
        path: path.to_vec(),
        release: d.release,
        frames,
    })
}

// Support requests share descriptor checks and read limits with assistant tests,
// but never create, clear, or consume a pending assistant approval.
pub(super) fn support_read(profile: Profile, release: Option<u16>) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_millis(1650);
    let sample = bounded(move |api| {
        let _guard = Sampling::start(profile.ids())?;
        trial(api, profile, None, release, None, deadline)
    })?;
    if Instant::now() >= deadline {
        return Err("设备读取超时".into());
    }
    let d = sample.profile.decode_set("support", &sample.frames)?;
    support_result(&d, sample.release)
}

// A valid frame with all parts switched off or sleeping is useful evidence.
// It does not count as a live reading and never grants activation.
fn support_result(d: &Device, release: u16) -> Result<Value> {
    if !d
        .batteries
        .iter()
        .any(|c| !c.online || matches!(c.status.as_str(), "sleeping" | "unknown" | "error"))
    {
        require_reading(d)?;
    }
    Ok(json!({"reading":reading_json(d),"release":release}))
}

impl State {
    fn approve(
        &mut self,
        prior: &Tested,
        reading: &Device,
        write: impl FnOnce(&[Record]) -> Result<()>,
    ) -> Result<Value> {
        let profile = &prior.profile;
        let pair = profile.ids();
        prior.verify(profile)?;
        require_reading(reading)?;
        // Equal minima alone can hide a swapped, offline or changed component.
        if prior.batteries != reading.batteries {
            return Err("部件电量或状态已变化，请重新试读后确认".into());
        }
        if self.pending.get(&pair) != Some(prior)
            || self
                .records
                .iter()
                .any(|r| r.enabled && r.profile.ids() == pair)
            || super::super::ignored(pair.0, pair.1)
        {
            return Err(CHANGED.into());
        }
        let mut records = self.records.clone();
        // Reuse only an identical, disabled personal record. An assistant
        // never replaces a different saved profile or any library entry.
        let id = if let Some(r) = records.iter_mut().find(|r| r.profile == *profile) {
            r.enabled = true;
            r.id.clone()
        } else {
            let id = new_id();
            records.push(Record {
                id: id.clone(),
                enabled: true,
                profile: profile.clone(),
            });
            id
        };
        check_records(&records)?;
        write(&records)?;
        self.sessions.retain(|_, session| session.product() != pair);
        self.records = records;
        publish_overrides(&self.records);
        self.pending.remove(&pair);
        self.verified.remove(&id);
        let mut d = reading.clone();
        d.key = format!("custom:{id}");
        self.cache.insert(id.clone(), (Instant::now(), d));
        let mut result = reading_json(reading);
        result["id"] = json!(id);
        result["enabled"] = json!(true);
        Ok(result)
    }
}

fn test(
    data: &Value,
    pair: Product,
    approve: bool,
    deadline: Instant,
    capture: Option<(&capture::CaptureBinding, &mut Vec<Vec<u8>>)>,
) -> Result<Value> {
    let p = proposal(data, pair)?;
    p.require_query_consent(data)?;
    let old = with_state(|s| {
        if !approve {
            s.pending.remove(&pair);
            return Ok(None);
        }
        if data["confirm"] != true {
            return Err("请在桌面端确认启用".into());
        }
        let tested = s.pending.get(&pair).ok_or("请先测试当前设备和规则")?;
        tested.verify(&p)?;
        Ok(Some(tested.clone()))
    })?;
    let prior = old.clone();
    let binding = capture.as_ref().map(|(g, _)| (*g).clone());
    // Perform no persistent operation inside a worker that could outlive its
    // caller on timeout. Commit only a successful fresh read, on this thread.
    let trial = bounded(move |api| {
        let _guard = Sampling::start(pair)?;
        trial(api, p, prior.as_ref(), None, binding.as_ref(), deadline)
    })?;
    if Instant::now() >= deadline {
        return Err("设备读取超时".into());
    }
    // Deliver only the replies of the already confirmed transaction. A failed
    // battery hypothesis can still be investigated without repeating a write.
    let reading = trial.profile.decode_set("test", &trial.frames);
    if let Some((grant, output)) = capture {
        grant.check_trial(&trial)?;
        *output = trial.frames;
    }
    let d = reading?;
    require_reading(&d)?;
    let tested = Tested {
        profile: trial.profile,
        batteries: d.batteries.clone(),
        path: trial.path,
        release: trial.release,
    };
    if let Some(stored) = old {
        let result = with_state(|s| {
            let result = s.approve(&stored, &d, persist)?;
            super::catalog::reconcile(&s.records);
            Ok(result)
        })?;
        super::super::notify_change();
        Ok(result)
    } else {
        with_state(|s| {
            if s.pending.len() >= MAX_PROFILES {
                return Err("待确认设备过多，请稍后重试".into());
            }
            s.pending.insert(pair, tested);
            Ok(reading_json(&d))
        })
    }
}

pub(super) fn command(action: &str, data: Value) -> Result<Value> {
    let pair = target(&data)?;
    let deadline = Instant::now() + Duration::from_millis(1650);
    if matches!(action, "test" | "approve") {
        return test(&data, pair, action == "approve", deadline, None);
    }
    let reference = match data.get("percent") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .filter(|n| (1..=100).contains(n))
                .ok_or("请填写设备当前显示的 1 至 100 的整数电量")? as u8,
        ),
    };
    let op = action.to_owned();
    bounded(move |api| {
        let _guard = Sampling::start(pair)?;
        let inventory = Inventory::find(api, pair)?;
        match op.as_str() {
            "inspect" => Ok(inventory.inspect(pair)),
            "auto" => auto(api, &inventory, deadline),
            "observe" => {
                let _pause = profile_policy::pause(pair)?;
                observe(api, &inventory, reference, deadline)
            }
            _ => Err("未知的设备操作".into()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_evidence_is_not_activation() {
        for (online, status) in [
            (false, "offline"),
            (true, "sleeping"),
            (true, "unknown"),
            (true, "error"),
        ] {
            let d = Device {
                connected: online,
                batteries: vec![crate::Component {
                    name: "Spare".into(),
                    online,
                    status: status.into(),
                    percent: -1,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let result = support_result(&d, 345).unwrap();
            assert_eq!(result["reading"]["batteries"][0]["status"], status);
            assert_eq!(result["reading"]["batteries"][0]["percent"], -1);
            assert!(require_reading(&d).is_err());
        }
        assert!(support_result(&Device::default(), 345).is_err());
    }

    fn report() -> Report {
        Report {
            mode: "feature",
            vid: 4660,
            pid: 43981,
            usage_page: 65280,
            usage: 1,
            report_id: 1,
            length: 4,
            output_ids: vec![],
            output_length: 0,
            feature_ids: vec![1],
            feature_length: 4,
            release: 256,
        }
    }
    fn sample() -> Tested {
        Tested {
            profile: serde_json::from_str(include_str!("../../../docs/custom-device.example.json"))
                .unwrap(),
            batteries: vec![],
            path: vec![1],
            release: 256,
        }
    }
    #[test]
    fn exact_official_binding_needs_the_release_type_and_shape() {
        let mut rule = catalog::Rule {
            id: "official-test".into(),
            review: None,
            release: 256,
            profile: sample().profile,
        };
        let mut r = report();
        assert!(matches_rule(&r, &rule));
        r.mode = "input";
        assert!(!matches_rule(&r, &rule));
        r.mode = "feature";
        r.length += 1;
        assert!(!matches_rule(&r, &rule));
        r.length -= 1;
        rule.release += 1;
        assert!(!matches_rule(&r, &rule));
    }
    #[test]
    fn reference_free_candidates_must_be_declared_percentage_values() {
        let mut cap = HIDP_VALUE_CAPS {
            UsagePage: 0xff01,
            BitSize: 8,
            ReportCount: 1,
            LogicalMin: 0,
            LogicalMax: 100,
            IsAbsolute: true,
            ..Default::default()
        };
        assert!(percentage(&cap));
        assert!(!discrete(&cap));
        cap.LogicalMax = 4;
        assert!(discrete(&cap));
        let f = fields(&report(), &[1, 2, 2, 3], Some(2), &BTreeSet::from([1]));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0]["source"]["offset"], 2);
        cap.LogicalMax = 255;
        assert!(!percentage(&cap));
        cap.LogicalMax = 100;
        cap.ReportCount = 2;
        assert!(!percentage(&cap));
        cap.ReportCount = 1;
        cap.IsRange = true;
        assert!(!percentage(&cap));
        let packet = [1, 66, 75, 211];
        assert!(fields(&report(), &packet, None, &BTreeSet::new()).is_empty());
        let f = fields(&report(), &packet, None, &BTreeSet::from([2]));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0]["source"]["offset"], 2);
        assert_eq!(f[0]["percent"], 75);
        assert!(f[0].get("bytes").is_none());
        assert!(fields(&report(), &[2, 66, 75, 211], Some(75), &BTreeSet::new()).is_empty());
    }
    #[test]
    fn known_reference_exposes_only_matching_fields() {
        let f = fields(&report(), &[1, 77, 75, 203], Some(75), &BTreeSet::new());
        assert_eq!(f.len(), 2);
        assert_eq!(f[0]["source"]["mask"], 255);
        assert_eq!(f[1]["source"]["mask"], 127);
        assert_eq!(f[1]["source"]["offset"], 3);
        assert_eq!(f[1]["percent"], 75);
        let caps = ReportCaps {
            values: vec![HIDP_VALUE_CAPS {
                UsagePage: 0xff00,
                ReportID: 1,
                ..Default::default()
            }],
            buttons: vec![HIDP_BUTTON_CAPS {
                UsagePage: 0xff00,
                ReportID: 1,
                ..Default::default()
            }],
        };
        assert!(caps.ids(true).is_empty());
    }
    #[test]
    fn approval_is_exact_and_atomic() {
        let mut state = State::default();
        let t = sample();
        let d = t.profile.decode("test", &[1, 170, 75, 1]).unwrap();
        let pair = t.profile.ids();
        assert!(state.approve(&t, &d, |_| Ok(())).is_err());
        state.pending.insert(pair, t.clone());
        let mut other = t.clone();
        other.profile.name.push('!');
        assert!(t.verify(&other.profile).is_err());
        assert!(t.verify(&t.profile).is_ok());
        assert!(state.approve(&other, &d, |_| Ok(())).is_err());
        assert!(state.approve(&t, &d, |_| Err("full".into())).is_err());
        assert!(state.records.is_empty());
        let saved = state.approve(&t, &d, |_| Ok(())).unwrap();
        assert_eq!(saved["percent"], 75);
        assert!(state.records[0].enabled);
        assert!(state.approve(&t, &d, |_| Ok(())).is_err());
        assert!(state.pending.is_empty());
    }
    #[test]
    fn approval_rechecks_more_than_the_lowest_percentage() {
        let mut state = State::default();
        let mut t = sample();
        t.profile =
            serde_json::from_str(include_str!("../../../docs/custom-device.earbuds.json")).unwrap();
        let read = |right, links| {
            t.profile
                .decode("test", &[1, 170, 35, right, 90, links, 0, 0])
                .unwrap()
        };
        let first = read(80, 7);
        t.batteries = first.batteries.clone();
        state.pending.insert(t.profile.ids(), t.clone());
        for changed in [read(79, 7), read(80, 5), read(80, 0)] {
            assert!(
                state
                    .approve(&t, &changed, |_| panic!("changed parts persisted"))
                    .is_err()
            );
        }
        let saved = state.approve(&t, &first, |_| Ok(())).unwrap();
        assert_eq!(saved["batteries"], json!(first.batteries));
        assert_eq!(saved["percent"], 35);
        assert!(state.records[0].enabled);
    }
    #[test]
    fn approval_compares_level_labels_and_status_even_at_the_same_rank() {
        let mut state = State::default();
        let mut t = sample();
        t.profile=serde_json::from_value(json!({
            "name":"Keyboard","kind":"keyboard","intervalSec":10,
            "source":{"type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
                "reportId":1,"length":4,"prefix":[170],
                "batteries":[{"name":"Main","offset":2,"mask":255,"min":1,"max":2,
                    "scale":"state","states":[{"raw":1,"label":"medium"},{"raw":2,"label":"normal"}],
                    "status":{"offset":3,"mask":3,"states":[{"raw":0,"label":"normal"},{"raw":1,"label":"charging"}]}
                }]
            }
        })).unwrap();
        let read = |code, flags| t.profile.decode("test", &[1, 170, code, flags]).unwrap();
        let first = read(1, 0);
        let test = reading_json(&first);
        assert_eq!(test["level"], "Medium");
        assert_eq!(test["batteries"][0]["status"], "normal");
        assert_eq!(test["batteries"][0]["level"], test["level"]);
        t.batteries = first.batteries.clone();
        state.pending.insert(t.profile.ids(), t.clone());
        for changed in [read(2, 0), read(1, 1)] {
            assert_eq!(first.percent, changed.percent);
            assert!(
                state
                    .approve(&t, &changed, |_| panic!("changed reading persisted"))
                    .is_err()
            );
        }
        let saved = state.approve(&t, &first, |_| Ok(())).unwrap();
        assert_eq!(saved["level"], test["level"]);
        assert_eq!(saved["batteries"], test["batteries"]);
    }

    #[test]
    fn wrong_ids_and_injected_commands_rejected_before_any_io() {
        let p = sample().profile;
        assert!(proposal(&json!({"profile":p}), (123, 456)).is_err());
        for id in [0, 65535, 100000] {
            assert!(target(&json!({"vid":123,"pid":id})).is_err());
        }
        let mut data = json!({"profile":p});
        data["profile"]["source"]["payload"] = json!([255, 8]);
        assert!(proposal(&data, p.ids()).is_err());
    }
}
