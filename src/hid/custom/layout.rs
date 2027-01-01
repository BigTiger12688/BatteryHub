//! Decode one complete poll, which may span several HID reports.
//! Offsets are local to a report and include its ID at byte zero.
use super::*;
use crate::Component;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Connection {
    #[serde(rename = "usb")]
    Usb,
    #[serde(rename = "2.4g")]
    Receiver,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Encoding {
    #[default]
    U8,
    U16Le,
    U16Be,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scale {
    #[default]
    Percent,
    Bars,
    Estimate,
    State,
}

impl Scale {
    fn is_percent(&self) -> bool {
        *self == Self::Percent
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Label {
    Empty,
    Critical,
    Low,
    Normal,
    Medium,
    High,
    Full,
    Unknown,
    Offline,
}

impl Label {
    // State codes need not be ordered, and distinct labels can have equal ranks.
    fn reading(self) -> (i32, &'static str) {
        match self {
            Self::Empty => (0, "Empty"),
            Self::Critical => (5, "Critical"),
            Self::Low => (15, "Low"),
            Self::Normal => (50, "Normal"),
            Self::Medium => (50, "Medium"),
            Self::High => (80, "High"),
            Self::Full => (100, "Full"),
            Self::Unknown | Self::Offline => (-1, ""),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Normal,
    Offline,
    Sleeping,
    Charging,
    Full,
    Unknown,
    Error,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Offline => "offline",
            Self::Sleeping => "sleeping",
            Self::Charging => "charging",
            Self::Full => "full",
            Self::Unknown => "unknown",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "T: serde::de::DeserializeOwned")
)]
struct StateMapping<T> {
    raw: u16,
    #[serde(deserialize_with = "string_enum")]
    label: T,
}

fn validate_states<T>(states: &[StateMapping<T>], min: u16, max: u16) -> Result<()> {
    if !(1..=32).contains(&states.len()) {
        return Err("状态映射须包含 1 至 32 个状态码".into());
    }
    let mut codes = BTreeSet::new();
    for entry in states {
        if !(min..=max).contains(&entry.raw) || !codes.insert(entry.raw) {
            return Err("状态码须在量程内且不能重复".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusField {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "specified"
    )]
    report: Option<u8>,
    offset: u16,
    #[serde(deserialize_with = "super::portable::mask")]
    mask: u8,
    states: Vec<StateMapping<Status>>,
}

impl StatusField {
    fn read(&self, packet: &[u8]) -> Status {
        let raw = (packet[usize::from(self.offset)] & self.mask) >> self.mask.trailing_zeros();
        self.states
            .iter()
            .find(|s| s.raw == u16::from(raw))
            .map_or(Status::Unknown, |s| s.label)
    }
}

fn specified<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Flag {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "specified"
    )]
    pub(super) report: Option<u8>,
    pub(super) offset: u16,
    #[serde(deserialize_with = "super::portable::mask")]
    pub(super) mask: u8,
    #[serde(default)]
    pub(super) inverted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Voltage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    report: Option<u8>,
    offset: u16,
    #[serde(default)]
    big_endian: bool,
}
impl Flag {
    fn read(self, packet: &[u8]) -> bool {
        (packet[usize::from(self.offset)] & self.mask != 0) ^ self.inverted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Role {
    Left,
    Right,
    Case,
    #[serde(rename = "microphone")]
    Microphone,
}

// Only accept enum names, not null or externally tagged JSON objects.
fn string_enum<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> std::result::Result<T, D::Error> {
    use serde::de::IntoDeserializer;
    T::deserialize(String::deserialize(d)?.into_deserializer())
}

fn explicit_role<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Role>, D::Error> {
    string_enum(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Battery {
    name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "specified"
    )]
    report: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "explicit_role"
    )]
    role: Option<Role>,
    offset: u16,
    #[serde(deserialize_with = "super::portable::mask")]
    mask: u16,
    min: u16,
    max: u16,
    #[serde(default)]
    encoding: Encoding,
    #[serde(
        default,
        skip_serializing_if = "Scale::is_percent",
        deserialize_with = "string_enum"
    )]
    scale: Scale,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "specified"
    )]
    states: Option<Vec<StateMapping<Label>>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "specified"
    )]
    status: Option<StatusField>,
    #[serde(default)]
    inverted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    online: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charge: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    full: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voltage: Option<Voltage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    low: Option<Flag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mute: Option<Flag>,
}

// Each slot owns independent bytes, even when two replies reuse an ID.
struct UsedBits {
    bytes: Vec<u8>,
    start: usize,
    referenced: bool,
}

impl Battery {
    // An explicit 0 on a flag addresses the primary reply even when its
    // battery lives elsewhere. Omitting the slot inherits the battery's.
    fn slot(&self, override_slot: Option<u8>) -> usize {
        usize::from(override_slot.or(self.report).unwrap_or(0))
    }

    pub(super) fn rename(&mut self, name: &str) {
        if self.name != name {
            // Keep implicit Left / Right / Case / TX roles when changing a label.
            self.role = self.effective_role();
            self.name = name.into();
        }
    }

    fn effective_role(&self) -> Option<Role> {
        self.role
            .or_else(|| match self.name.trim().to_ascii_lowercase().as_str() {
                "left" | "左耳" => Some(Role::Left),
                "right" | "右耳" => Some(Role::Right),
                "case" | "充电盒" | "充電盒" => Some(Role::Case),
                name if matches!(name.as_bytes(), [b't', b'x', b'1'..=b'8']) => {
                    Some(Role::Microphone)
                }
                _ => None,
            })
    }

    // Validate the whole layout before reading any bytes. Bit-disjoint fields
    // may share a byte, including bits unused by an adjacent 16-bit reading.
    fn voltage_word(&self) -> bool {
        self.voltage
            .is_some_and(|v| v.offset == self.offset && self.slot(v.report) == self.slot(None))
    }
    fn validate(&self, used: &mut [UsedBits]) -> Result<()> {
        if self.mask == 0 || self.min >= self.max {
            return Err("掩码不能为零，最小值须小于最大值".into());
        }
        let bits = self.mask >> self.mask.trailing_zeros();
        if bits & bits.wrapping_add(1) != 0
            || self.max > bits
            || (self.encoding == Encoding::U8 && self.mask > 255)
        {
            return Err("电量掩码需为连续位，且能表示整个量程".into());
        }
        if self.scale == Scale::Bars && self.max - self.min > 100 {
            return Err("电量格数须为 1 至 100 格".into());
        }
        if self.scale == Scale::State {
            if self.inverted {
                return Err("状态映射不能反向计算".into());
            }
            validate_states(
                self.states.as_deref().unwrap_or_default(),
                self.min,
                self.max,
            )?;
        } else if self.states.is_some() {
            return Err("仅状态模式可配置状态码".into());
        }
        let mut claim = |report: Option<u8>, index: usize, mask: u8| -> Result<()> {
            let slot = used
                .get_mut(self.slot(report))
                .ok_or("字段引用了不存在的报告")?;
            // A two-byte encoding must fit in full even when a mask ignores
            // all bits in the first or last byte of that word.
            let Some(byte) = slot
                .bytes
                .get_mut(index)
                .filter(|byte| index >= slot.start && **byte & mask == 0)
            else {
                return Err("电量或状态位超出报告范围、占用前缀或与其他字段重叠".into());
            };
            *byte |= mask;
            slot.referenced = true;
            Ok(())
        };
        let pos = usize::from(self.offset);
        let [lo, hi] = self.mask.to_le_bytes();
        if self.voltage_word()
            && (self.mask != 255
                || self.min != 0
                || self.max != 100
                || self.encoding != Encoding::U8
                || self.scale != Scale::Percent
                || self.inverted)
        {
            return Err("配置格式错误".into());
        }
        match self.encoding {
            _ if self.voltage_word() => (),
            Encoding::U8 => claim(None, pos, lo)?,
            Encoding::U16Le => {
                claim(None, pos, lo)?;
                claim(None, pos + 1, hi)?;
            }
            Encoding::U16Be => {
                claim(None, pos, hi)?;
                claim(None, pos + 1, lo)?;
            }
        }
        if let Some(status) = &self.status {
            if self.online.is_some() || self.charge.is_some() || self.full.is_some() {
                return Err("独立状态码不能与在线、充电或充满标志同时配置".into());
            }
            let mask = u16::from(status.mask);
            let bits = mask >> status.mask.trailing_zeros();
            if bits == 0 || bits & (bits + 1) != 0 {
                return Err("状态码掩码需为非零连续位".into());
            }
            validate_states(&status.states, 0, bits)?;
            claim(status.report, usize::from(status.offset), status.mask)?;
        }
        if let Some(v) = self.voltage {
            claim(v.report, usize::from(v.offset), 255)?;
            claim(v.report, usize::from(v.offset) + 1, 255)?;
        }
        for f in [self.online, self.charge, self.full, self.mute, self.low]
            .into_iter()
            .flatten()
        {
            if !f.mask.is_power_of_two() {
                return Err("状态掩码只能包含一位".into());
            }
            claim(f.report, usize::from(f.offset), f.mask)?;
        }
        Ok(())
    }

    fn raw(&self, packet: &[u8]) -> u16 {
        let i = usize::from(self.offset);
        let word = match self.encoding {
            Encoding::U8 => u16::from(packet[i]),
            Encoding::U16Le => u16::from_le_bytes([packet[i], packet[i + 1]]),
            Encoding::U16Be => u16::from_be_bytes([packet[i], packet[i + 1]]),
        };
        (word & self.mask) >> self.mask.trailing_zeros()
    }

    fn offline(&self) -> Component {
        Component {
            name: self.name.trim().to_string(),
            status: if self.status.is_some() {
                "offline".into()
            } else {
                String::new()
            },
            online: false,
            percent: -1,
            ..Default::default()
        }
    }

    fn read(&self, packets: &[impl AsRef<[u8]>]) -> Component {
        let packet = |report| packets[self.slot(report)].as_ref();
        let flag = |f: Flag| f.read(packet(f.report));
        let status = self.status.as_ref().map(|s| s.read(packet(s.report)));
        if status == Some(Status::Offline) || self.online.is_some_and(|f| !flag(f)) {
            return self.offline();
        }
        // Unknown levels can still report independent state flags.
        let mut cell = Component {
            name: self.name.trim().to_string(),
            percent: -1,
            status: status.map_or_else(String::new, |s| s.name().into()),
            charging: status == Some(Status::Charging) || self.charge.is_some_and(flag),
            full_signal: self.full.is_some()
                || self
                    .status
                    .as_ref()
                    .is_some_and(|s| s.states.iter().any(|v| v.label == Status::Full)),
            full: status == Some(Status::Full) || self.full.is_some_and(flag),
            muted: self.mute.is_some_and(flag),
            ..Default::default()
        };
        // Preserve explicit charge completion separately from a level that
        // merely rounds to 100%. The monitor can trust this immediately.
        if cell.full && status.is_none() {
            cell.status = "full".into();
        }
        // These states invalidate the battery bytes, which can contain stale values.
        if matches!(
            status,
            Some(Status::Sleeping | Status::Unknown | Status::Error)
        ) {
            return cell;
        }
        if let Some(v) = self.voltage {
            let bytes = packet(v.report);
            let i = usize::from(v.offset);
            let word = [bytes[i], bytes[i + 1]];
            let mv = if v.big_endian {
                u16::from_be_bytes(word)
            } else {
                u16::from_le_bytes(word)
            };
            if (500..=20000).contains(&mv) {
                cell.millivolts = mv.into();
            }
        }
        cell.low_signal = self.low.is_some_and(flag);
        // Voltage-only fields are converted by the validated profile, never treated as a gauge.
        if self.voltage_word() {
            return cell;
        }
        let raw = self.raw(packet(None));
        if !(self.min..=self.max).contains(&raw) {
            return cell;
        }
        if self.scale == Scale::State {
            let label = self
                .states
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|entry| entry.raw == raw)
                .map_or(Label::Unknown, |entry| entry.label);
            if label == Label::Offline {
                return self.offline();
            }
            let (rank, text) = label.reading();
            cell.percent = rank;
            cell.level = text.into();
            // A top level can coexist with active charging. A separate
            // status or full bit takes precedence over the level label.
            cell.full |=
                status.is_none() && self.full.is_none() && !cell.charging && label == Label::Full;
            return cell;
        }

        let range = i32::from(self.max - self.min);
        let delta = i32::from(if self.inverted {
            self.max - raw
        } else {
            raw - self.min
        });
        cell.percent = (delta * 100 + range / 2) / range;
        match self.scale {
            Scale::Bars => cell.level = format!("{delta}/{range}"),
            Scale::Estimate => cell.level = format!("~{}%", cell.percent),
            _ => {}
        }
        cell
    }
}

impl Layout {
    pub(super) fn voltage_field_only(&self) -> bool {
        self.batteries.as_ref().map_or_else(
            || {
                self.voltage
                    .is_some_and(|v| self.offset.is_none_or(|n| v.offset == n))
            },
            |b| b.iter().all(Battery::voltage_word),
        )
    }
    pub(super) fn has_voltage(&self) -> bool {
        self.batteries
            .as_ref()
            .map_or(self.voltage.is_some(), |cells| {
                cells
                    .iter()
                    .all(|c| c.voltage.is_some() && c.scale == Scale::Percent)
            })
    }
    fn headers(&self) -> impl Iterator<Item = (u8, u16, &[u8], &[u8])> {
        std::iter::once((
            self.report_id,
            self.length,
            self.prefix.as_slice(),
            self.prefix_mask.as_slice(),
        ))
        .chain(self.reports.iter().map(|r| {
            (
                r.report_id,
                r.length,
                r.prefix.as_slice(),
                r.prefix_mask.as_slice(),
            )
        }))
    }

    fn fields(&self) -> Result<Cow<'_, [Battery]>> {
        let invalid = "请在单电量字段和多部件列表中选择一种";
        if let Some(batteries) = &self.batteries {
            if self.offset.is_some()
                || self.mask.is_some()
                || self.min.is_some()
                || self.max.is_some()
                || self.charge.is_some()
                || self.voltage.is_some()
                || self.low.is_some()
                || self.full.is_some()
            {
                return Err(invalid.into());
            }
            if !(1..=8).contains(&batteries.len()) {
                return Err("部件数量应为 1 至 8 个".into());
            }
            let mut names = BTreeSet::new();
            let mut roles = BTreeSet::new();
            for field in batteries {
                if !valid_label(&field.name, 24) || !names.insert(field.name.trim().to_lowercase())
                {
                    return Err("部件名称需为 1 至 24 个字符，不能含控制字符或重复".into());
                }
                if let Some(role) = field.effective_role()
                    && role != Role::Microphone
                    && !roles.insert(role)
                {
                    return Err("左耳、右耳和充电盒分别只能添加一次".into());
                }
            }
            return Ok(Cow::Borrowed(batteries));
        }
        if !self.reports.is_empty() {
            return Err("多份报告请使用 batteries 指定每个部件的电量和状态".into());
        }
        let word = self.voltage.filter(|_| {
            self.offset.is_none() && self.mask.is_none() && self.min.is_none() && self.max.is_none()
        });
        Ok(Cow::Owned(vec![Battery {
            name: String::new(),
            report: None,
            role: None,
            offset: self
                .offset
                .or_else(|| word.map(|v| v.offset))
                .ok_or(invalid)?,
            mask: self
                .mask
                .or_else(|| word.map(|_| 255))
                .ok_or(invalid)?
                .into(),
            min: self.min.or_else(|| word.map(|_| 0)).ok_or(invalid)?.into(),
            max: self
                .max
                .or_else(|| word.map(|_| 100))
                .ok_or(invalid)?
                .into(),
            encoding: Encoding::U8,
            scale: Scale::Percent,
            states: None,
            status: None,
            inverted: false,
            online: None,
            charge: self.charge,
            full: self.full,
            low: self.low,
            voltage: self.voltage,
            mute: None,
        }]))
    }

    fn validated(&self) -> Result<Cow<'_, [Battery]>> {
        if let Some(id) = &self.library_rule {
            if native::target(id)? != (self.vid, self.pid) {
                return Err("设备型号、版本或规则状态已变化".into());
            }
        } else if !accepts_product(self.vid, self.pid) && self.shared_input().is_none() {
            return Err("标识无效、属于固件接口或已由内置驱动管理".into());
        }
        // Never send a query to a consumer control collection. IDs are
        // revalidated against the current HID descriptor before each read.
        let consumer = super::consumer_control(self.usage_page, self.usage);
        if consumer && self.has_query() {
            return Err("查询的报告 ID、长度或用途不符合设备声明".into());
        }
        if (self.usage_page < 0xff00 && !consumer)
            || (self.usage == 0
                && !self.library_rule.as_ref().is_some_and(|id| {
                    native::declares_collection(id, (self.usage_page, self.usage))
                }))
        {
            return Err("只可读取厂商自定义用途页及非零用途".into());
        }
        self.validate_reports()?;
        let fields = self.fields()?;
        if fields.iter().any(Battery::voltage_word) && !fields.iter().all(Battery::voltage_word) {
            return Err("配置格式错误".into());
        }
        let mut used = self
            .headers()
            .map(|(_, length, prefix, _)| UsedBits {
                bytes: vec![0; usize::from(length)],
                start: 1 + prefix.len(),
                referenced: false,
            })
            .collect::<Vec<_>>();
        for (i, slot) in used.iter_mut().enumerate() {
            if let Some(s) = self.stream_at(i) {
                slot.bytes.resize(s.min_length, 0);
                slot.start = s.payload;
            }
        }
        if self.session_polls().is_some() {
            used[0].bytes.clear();
        }
        for slot in self.control_slots() {
            used[slot].referenced = true;
        }
        for (dest, tail, start) in self.fragments() {
            let n = used[tail].bytes.len() - start;
            used[dest].bytes.extend(std::iter::repeat_n(0, n));
            used[tail].referenced = true;
            used[tail].bytes.clear();
        }
        for field in fields.iter() {
            field.validate(&mut used)?;
        }
        if used.iter().any(|slot| !slot.referenced) {
            return Err("每份报告必须至少提供一个电量或状态字段".into());
        }
        Ok(fields)
    }

    pub(super) fn validate(&self) -> Result<()> {
        self.validated().map(drop)
    }

    pub(super) fn offline_batteries(&self) -> Vec<Component> {
        self.batteries
            .iter()
            .flatten()
            .map(Battery::offline)
            .collect()
    }

    pub(super) fn decode(&self, packet: &[u8], device: &mut Device) -> Result<()> {
        self.decode_set(&[packet], device)
    }

    pub(super) fn decode_set(
        &self,
        packets: &[impl AsRef<[u8]>],
        device: &mut Device,
    ) -> Result<()> {
        let fields = self.validated()?;
        // Validate the entire set before updating a single component. Missing
        // replies must never be filled in from a previous observation.
        if packets.len() != self.reports.len() + 1 {
            return Err("本次收到的报告数量与配置不符".into());
        }
        for (i, ((id, length, prefix, mask), packet)) in self.headers().zip(packets).enumerate() {
            let packet = packet.as_ref();
            if !self
                .stream_at(i)
                .map_or(packet.len() == usize::from(length), |s| {
                    (s.min_length..=256).contains(&packet.len())
                })
                || packet.first() != Some(&id)
                || !prefix_matches(&packet[1..], prefix, mask)
            {
                return Err("报告长度、报告 ID 或固定前缀不匹配".into());
            }
        }
        self.verify_echoes(packets)?;
        let mut joined = packets
            .iter()
            .map(|p| Cow::Borrowed(p.as_ref()))
            .collect::<Vec<_>>();
        for (dest, tail, start) in self.fragments() {
            joined[dest]
                .to_mut()
                .extend_from_slice(&packets[tail].as_ref()[start..]);
        }
        let packets = &joined;
        if self.batteries.is_none() {
            let cell = fields[0].read(packets);
            if cell.percent < 0 && !fields[0].voltage_word() {
                return Err("原始电量超出量程，已丢弃读数".into());
            }
            device.percent = cell.percent;
            device.charging = cell.charging;
            device.millivolts = cell.millivolts;
            device.full = cell.full;
            device.full_signal = cell.full_signal;
            device.low_signal = cell.low_signal;
            return Ok(());
        }
        device.batteries = fields.iter().map(|f| f.read(packets)).collect();
        device.connected = device.batteries.iter().any(|c| c.online);
        device.asleep = device.connected
            && device
                .batteries
                .iter()
                .all(|c| !c.online || c.status == "sleeping");
        // Prefer the discharging part on ties so a second charging part at
        // the same level cannot silence a low-battery notification.
        device.summarize_batteries();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(parts: Value) -> Value {
        json!({"name":"Headset","kind":"headset","intervalSec":5,"source":{
            "type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
            "reportId":1,"length":12,"prefix":[170],"connection":"2.4g",
            "batteries":parts
        }})
    }

    fn part(name: &str, offset: u16) -> Value {
        json!({"name":name,"offset":offset,"mask":255,"min":0,"max":100})
    }

    #[test]
    fn independent_voltage_and_flags_across_reports() {
        let mut v = split_profile();
        v["source"]["reports"][0]["length"] = json!(8);
        let b = &mut v["source"]["batteries"][0];
        b["voltage"] = json!({"report":1,"offset":4,"bigEndian":true});
        b["low"] = json!({"report":1,"offset":6,"mask":128});
        let p = parse_profile(&json!({"profile":v})).unwrap();
        let mut a = vec![1, 170, 70, 0];
        let mut b = vec![2, 187, 25, 1, 15, 70, 128];
        a.resize(v["source"]["length"].as_u64().unwrap() as usize, 0);
        b.resize(
            v["source"]["reports"][0]["length"].as_u64().unwrap() as usize,
            0,
        );
        let d = p.decode_set("a", &[a, b]).unwrap();
        assert_eq!(d.batteries[0].millivolts, 3910);
        assert!(d.batteries[0].low_signal);
        assert_eq!(d.batteries[1].millivolts, 0);
    }

    fn profile(parts: Value) -> Profile {
        parse_profile(&json!({"profile":setup(parts)})).unwrap()
    }

    fn read_single(p: &Profile, raw: u8, flags: u8) -> Device {
        p.decode("a", &[1, 170, raw, flags, 0, 0, 0, 0, 0, 0, 0, 0])
            .unwrap()
    }

    fn status_field(offset: u16, mask: u8) -> Value {
        json!({"offset":offset,"mask":mask,"states":[
            {"raw":0,"label":"offline"},{"raw":1,"label":"normal"},
            {"raw":2,"label":"charging"},{"raw":3,"label":"full"},
            {"raw":4,"label":"sleeping"},{"raw":5,"label":"error"},
            {"raw":6,"label":"unknown"}
        ]})
    }

    fn split_profile() -> Value {
        let mut left = part("Left", 2);
        left["status"] = status_field(3, 7);
        left["status"]["report"] = json!(1);
        let mut right = part("Right", 2);
        right["report"] = json!(1);
        right["online"] = json!({"offset":3,"mask":8});
        right["charge"] = json!({"report":0,"offset":3,"mask":1});
        right["full"] = json!({"report":0,"offset":3,"mask":2});
        right["mute"] = json!({"offset":3,"mask":16});
        let mut p = setup(json!([left, right]));
        p["source"]["length"] = json!(4);
        p["source"]["reports"] = json!([
            {"type":"input","reportId":2,"length":4,"prefix":[187]}
        ]);
        p
    }

    #[test]
    fn fields_use_local_offsets_and_flags_inherit_the_battery_report() {
        let p = parse_profile(&json!({"profile":split_profile()})).unwrap();
        // Slot 0 owns the left reading and right charge flags, slot 1
        // carries the right reading, left status and right link/mute.
        let read = |a, b| {
            p.decode_set("a", &[vec![1, 170, 70, a], vec![2, 187, 25, b]])
                .unwrap()
        };
        let d = read(1, 0x1a);
        let cells = &d.batteries;
        assert_eq!(
            (cells[0].percent, cells[0].status.as_str()),
            (70, "charging")
        );
        assert!(cells[0].charging && cells[1].charging && cells[1].muted);
        assert_eq!((d.percent, d.charging), (25, true));
        let d = read(2, 0x0c);
        assert_eq!(d.batteries[0].status, "sleeping");
        assert_eq!(d.batteries[0].percent, -1);
        assert!(d.batteries[1].full && !d.batteries[1].charging);
        assert_eq!((d.percent, d.asleep, d.charging), (25, false, false));
        let d = read(0, 4);
        assert!(d.asleep && d.connected && !d.live());
        assert!(!d.batteries[1].online);
        let d = read(0, 0);
        assert!(!d.connected && !d.live());
        let encoded = json!(p);
        assert_eq!(encoded["source"]["batteries"][1]["charge"]["report"], 0);
        assert!(
            encoded["source"]["batteries"][1]["online"]
                .get("report")
                .is_none()
        );
        assert_eq!(parse_profile(&json!({"profile":encoded})).unwrap(), p);
    }

    #[test]
    fn invalid_report_sets_cannot_partially_update_a_reading() {
        let p = parse_profile(&json!({"profile":split_profile()})).unwrap();
        let a = vec![1, 170, 70, 1];
        let b = vec![2, 187, 25, 9];
        let original = p.decode_set("a", &[a.clone(), b.clone()]).unwrap();
        let mut current = original.clone();
        let changed = vec![1, 170, 0, 0];
        for invalid in [
            vec![],
            vec![changed.clone()],
            vec![changed.clone(), b.clone(), b.clone()],
            vec![b, changed.clone()],
            vec![changed.clone(), a.clone()],
            vec![changed.clone(), vec![2, 187, 10]],
            vec![changed.clone(), vec![2, 187, 10, 1, 2]],
            vec![changed.clone(), vec![2, 188, 10, 1]],
            vec![changed, vec![3, 187, 10, 1]],
        ] {
            assert!(p.layout().decode_set(&invalid, &mut current).is_err());
            assert_eq!(current, original);
        }
        assert!(p.decode("a", &a).is_err());
    }

    #[test]
    fn report_references_and_field_ownership_are_validated_before_polling() {
        let reject = |p: Value| assert!(parse_profile(&json!({"profile":p})).is_err(), "{p}");
        for key in ["0/status", "1", "1/charge", "1/full", "1/mute", "1/online"] {
            for report in [json!(2), json!(255), json!(-1), json!(null), json!("1")] {
                let mut p = split_profile();
                p.pointer_mut(&format!("/source/batteries/{key}")).unwrap()["report"] = report;
                reject(p);
            }
        }
        for field in [
            json!({"offset":0,"mask":1}),
            json!({"offset":1,"mask":1}),
            json!({"offset":4,"mask":1}),
            json!({"offset":3,"mask":1}),
            json!({"report":0,"offset":3,"mask":2}),
            json!({"report":0,"offset":2,"mask":4}),
        ] {
            let mut p = split_profile();
            p["source"]["batteries"][1]["mute"] = field;
            reject(p);
        }
        for field in [
            json!({"name":"Extra","report":1,"offset":1,"mask":255,"min":0,"max":100,"encoding":"u16be"}),
            json!({"name":"Extra","report":1,"offset":3,"mask":128,"min":0,"max":1,"encoding":"u16le"}),
        ] {
            let mut p = split_profile();
            p["source"]["batteries"].as_array_mut().unwrap().push(field);
            reject(p);
        }
        for report in [0, 1] {
            let mut p = split_profile();
            let mut only = part("Left", 2);
            only["report"] = json!(report);
            p["source"]["batteries"] = json!([only]);
            reject(p);
        }
        let mut p: Value =
            serde_json::from_str(include_str!("../../../docs/custom-device.example.json")).unwrap();
        p["source"]["reports"] = split_profile()["source"]["reports"].clone();
        p["source"]["charge"]["report"] = json!(1);
        reject(p);
    }

    #[test]
    fn eight_independent_reports_can_share_byte_positions() {
        let mut p = setup(json!([]));
        let mut packets = vec![];
        let mut reports = vec![];
        let mut fields = vec![];
        for slot in 0..8 {
            let mut part = part(&format!("TX{}", slot + 1), 2);
            part["report"] = json!(slot);
            part["status"] = status_field(3, 7);
            fields.push(part);
            if slot != 0 {
                reports.push(json!({"type":"feature","reportId":slot+1,"length":4,"prefix":[170]}));
            }
            packets.push(vec![
                slot + 1,
                170,
                100 - slot,
                if slot == 7 { 2 } else { 1 },
            ]);
        }
        p["source"]["length"] = json!(4);
        p["source"]["batteries"] = json!(fields);
        p["source"]["reports"] = json!(reports);
        let p = parse_profile(&json!({"profile":p})).unwrap();
        let d = p.decode_set("a", &packets).unwrap();
        assert_eq!(d.batteries.len(), 8);
        assert_eq!((d.percent, d.charging), (93, true));
        assert!(d.batteries[..7].iter().all(|c| !c.charging));
        assert!(d.batteries[7].charging);
    }

    #[test]
    fn independent_status_masks_out_stale_levels_and_controls_full_explicitly() {
        let mut a = part("A", 2);
        a["status"] = status_field(3, 0x70);
        a["mute"] = json!({"offset":3,"mask":2});
        let p = profile(json!([a]));
        for (code, status, percent) in [
            (0, "offline", -1),
            (1, "normal", 100),
            (2, "charging", 100),
            (3, "full", 100),
            (4, "sleeping", -1),
            (5, "error", -1),
            (6, "unknown", -1),
            (7, "unknown", -1),
        ] {
            let d = read_single(&p, 100, (code << 4) | 0x8f);
            let c = &d.batteries[0];
            assert_eq!((c.status.as_str(), c.percent), (status, percent));
            assert_eq!(c.online && c.muted, code != 0);
            assert_eq!((c.full, c.charging), (code == 3, code == 2));
            assert_eq!(
                (d.connected, d.asleep, d.percent),
                (code != 0, code == 4, percent)
            );
            assert_eq!(d.live(), percent >= 0);
        }
        let d = read_single(&p, 255, 0x20);
        let c = &d.batteries[0];
        assert!(c.online && c.charging && c.percent == -1 && c.level.is_empty());
        assert!(require_reading(&d).is_err());
        let d = read_single(&p, 97, 0x30);
        assert!(d.batteries[0].full && d.percent == 97);
    }

    #[test]
    fn status_and_level_codes_have_distinct_scopes() {
        let p = profile(json!([
            {"name":"A","offset":2,"mask":15,"min":0,"max":3,"scale":"state",
             "states":[{"raw":0,"label":"offline"},{"raw":1,"label":"full"},
                {"raw":2,"label":"unknown"},{"raw":3,"label":"empty"}],
             "status":status_field(2,0x70)},
            {"name":"B","offset":3,"mask":15,"min":0,"max":4,"scale":"bars",
             "status":status_field(3,0x70)}
        ]));
        let asleep = read_single(&p, 0x40, 0);
        assert!(asleep.connected && asleep.asleep && asleep.percent == -1);
        assert!(read_single(&p, 0x40, 0x42).asleep);
        let mixed = read_single(&p, 0x43, 0x11);
        assert!(mixed.live() && mixed.level == "1/4");
        let no_reading = read_single(&p, 0x40, 0x51);
        assert!(no_reading.connected && !no_reading.asleep && !no_reading.live());
        let offline = read_single(&p, 0x20, 0);
        assert!(!offline.connected && !offline.asleep);
        assert_eq!(offline.batteries[0].status, "offline");
        let charging = read_single(&p, 0x21, 0);
        let c = &charging.batteries[0];
        assert!(c.charging && !c.full && c.level == "Full");
        let unknown = read_single(&p, 0x22, 0);
        assert!(!unknown.live() && unknown.batteries[0].charging);
        let empty = read_single(&p, 0x13, 0x14);
        assert!(empty.live() && empty.percent == 0 && empty.level == "Empty");
    }

    #[test]
    fn status_fields_validate_bit_ownership_and_code_ranges() {
        let mut a = part("A", 2);
        a["status"] = status_field(3, 0x70);
        let accept = |field: Value| {
            parse_profile(&json!({"profile":setup(json!([field,part("B",4)]))})).is_ok()
        };
        for key in ["charge", "full", "online"] {
            let mut conflict = a.clone();
            conflict[key] = json!({"offset":6,"mask":1});
            assert!(!accept(conflict));
        }
        for (offset, mask) in [
            (0, 7),
            (1, 7),
            (2, 7),
            (3, 0),
            (3, 5),
            (3, 3),
            (4, 7),
            (12, 7),
        ] {
            let mut invalid = a.clone();
            invalid["status"] = status_field(offset, mask);
            assert!(!accept(invalid), "{offset} {mask}");
        }
        let mut overlapping = a.clone();
        overlapping["mute"] = json!({"offset":3,"mask":16});
        assert!(!accept(overlapping));
        for states in [
            json!([]),
            json!([{"raw":8,"label":"full"}]),
            json!([{"raw":1,"label":"normal"},{"raw":1,"label":"full"}]),
            json!([{"raw":1,"label":"low"}]),
            json!([{"raw":1,"label":{"full":null}}]),
        ] {
            let mut invalid = a.clone();
            invalid["status"]["states"] = states;
            assert!(!accept(invalid));
        }
        a["status"]["mask"] = json!(255);
        for n in [1, 32, 33] {
            a["status"]["states"] = Value::Array(
                (0..n)
                    .map(|i| json!({"raw":255-i,"label":"normal"}))
                    .collect(),
            );
            assert_eq!(accept(a.clone()), n <= 32);
        }
    }

    #[test]
    fn monitor_keeps_raw_custom_packets_independent_of_display_and_trusts_explicit_full() {
        let mut field = part("Main", 2);
        field["full"] = json!({"offset":3,"mask":1});
        let p = profile(json!([field]));
        let mut tracker = crate::battery::Tracker::default();
        for (now, raw, flag, expected) in [(0, 73, 0, 73), (5, 74, 0, 73), (10, 98, 1, 98)] {
            let mut d = read_single(&p, raw, flag);
            assert_eq!(d.percent, i32::from(raw));
            tracker.adjust(&mut d, now);
            assert_eq!((d.percent, d.batteries[0].percent), (expected, expected));
            assert_eq!(d.batteries[0].full, flag != 0);
            assert_eq!(read_single(&p, raw, flag).percent, i32::from(raw));
        }
    }

    #[test]
    fn exact_readings_keep_the_old_wire_shape() {
        let mut field = part("A", 2);
        let implicit = profile(json!([field]));
        field["scale"] = json!("percent");
        assert_eq!(implicit, profile(json!([field])));
        let encoded = json!(implicit);
        let source = &encoded["source"]["batteries"][0];
        assert!(source.get("scale").is_none() && source.get("states").is_none());
        let d = read_single(&implicit, 100, 0);
        let expected = json!({"name":"A","percent":100,"online":true,
            "charging":false,"muted":false,"full":false});
        assert_eq!(json!(d.batteries[0]), expected);
        assert_eq!(
            serde_json::from_value::<Component>(expected).unwrap(),
            d.batteries[0]
        );
        assert!(d.level.is_empty());
        field["full"] = json!({"offset":3,"mask":1});
        let explicit = profile(json!([field]));
        assert!(!read_single(&explicit, 100, 0).batteries[0].full);
    }

    #[test]
    fn bars_use_the_span_and_estimates_round_without_inferring_full() {
        let mut field = json!({"name":"Main","offset":2,"mask":0x38,"min":2,"max":6,
            "scale":"bars","inverted":true,"charge":{"offset":3,"mask":2}});
        let p = profile(json!([field]));
        for (raw, level, percent) in [
            (1, "", -1),
            (2, "4/4", 100),
            (3, "3/4", 75),
            (4, "2/4", 50),
            (6, "0/4", 0),
            (7, "", -1),
        ] {
            let d = read_single(&p, raw << 3 | 7, 2);
            let c = &d.batteries[0];
            assert_eq!((c.level.as_str(), c.percent), (level, percent));
            assert_eq!((d.level.as_str(), d.percent), (level, percent));
            assert!(c.online && c.charging && !c.full);
            assert_eq!(d.live(), percent >= 0);
        }
        field["inverted"] = json!(false);
        field["full"] = json!({"offset":3,"mask":1});
        let p = profile(json!([field]));
        let d = read_single(&p, 6 << 3, 1);
        assert!(d.batteries[0].full);
        assert_eq!(d.level, "4/4");
        let p = profile(json!([{"name":"Main","offset":2,"mask":65535,"min":3000,
            "max":4200,"scale":"estimate","encoding":"u16be"}]));
        for (raw, level, percent) in [
            (2999u16, "", -1),
            (3000, "~0%", 0),
            (3500, "~42%", 42),
            (4199, "~100%", 100),
            (4200, "~100%", 100),
            (4201, "", -1),
        ] {
            let [a, b] = raw.to_be_bytes();
            let d = read_single(&p, a, b);
            assert_eq!((d.level.as_str(), d.percent), (level, percent));
            assert!(!d.batteries[0].full);
        }
    }

    #[test]
    fn sparse_states_distinguish_unknown_empty_and_disconnected() {
        let labels = [
            (1, "empty", "Empty", 0),
            (3, "critical", "Critical", 5),
            (4, "low", "Low", 15),
            (6, "normal", "Normal", 50),
            (7, "medium", "Medium", 50),
            (8, "high", "High", 80),
            (10, "full", "Full", 100),
            (11, "unknown", "", -1),
            (13, "offline", "", -1),
        ];
        let states = labels.map(|(raw, label, _, _)| json!({"raw":raw,"label":label}));
        let p = profile(
            json!([{"name":"Main","offset":2,"mask":0xf0,"min":1,"max":13,
            "scale":"state","states":states,"online":{"offset":3,"mask":1},
            "charge":{"offset":3,"mask":2},"mute":{"offset":3,"mask":4},
            "full":{"offset":3,"mask":8}}]),
        );
        for (code, label, text, rank) in labels.into_iter().chain([
            (0, "below", "", -1),
            (5, "unmapped", "", -1),
            (14, "above", "", -1),
        ]) {
            let d = read_single(&p, code << 4 | 15, 7);
            let c = &d.batteries[0];
            let online = label != "offline";
            assert_eq!((c.online, c.charging, c.muted), (online, online, online));
            assert!(
                !c.full,
                "the separate full bit is clear, including at {label}"
            );
            assert_eq!((c.level.as_str(), c.percent), (text, rank));
            assert_eq!(
                (d.level.as_str(), d.percent, d.connected),
                (text, rank, online)
            );
            assert_eq!(require_reading(&d).is_ok(), rank >= 0);
        }
        assert!(read_single(&p, 0x80, 9).batteries[0].full);
        let top = read_single(&p, 0xa0, 3);
        assert_eq!(top.reported_full(), Some(false));
        assert!(top.charging);
        assert!(
            crate::alerts::Alert::Full
                .reading("zh-CN", &top)
                .contains("满格")
        );
        assert!(read_single(&p, 0xa0, 9).batteries[0].full);
        let levels_only = profile(
            json!([{"name":"Main","offset":2,"mask":0xf0,"min":1,"max":13,
            "scale":"state","states":states}]),
        );
        assert!(read_single(&levels_only, 0xa0, 0).batteries[0].full);
        let disabled = read_single(&p, 0xa0, 14);
        assert!(!disabled.connected && !disabled.batteries[0].full);
        let readback = parse_profile(&json!({"json":serde_json::to_string(&p).unwrap()})).unwrap();
        assert_eq!(p, readback);
    }

    #[test]
    fn mixed_scales_always_copy_the_selected_part_label_and_charge_state() {
        let p = profile(json!([
            {"name":"A","offset":2,"mask":255,"min":0,"max":4,"scale":"bars",
                "charge":{"offset":5,"mask":1}},
            {"name":"B","offset":3,"mask":65535,"min":0,"max":65535,"encoding":"u16le",
                "scale":"state","states":[{"raw":600,"label":"medium"},{"raw":999,"label":"low"}]},
            part("C",6)
        ]));
        let read = |bars, code: u16, charging, exact| {
            let [lo, hi] = code.to_le_bytes();
            p.decode("a", &[1, 170, bars, lo, hi, charging, exact, 0, 0, 0, 0, 0])
                .unwrap()
        };
        let d = read(2, 600, 1, 66);
        assert_eq!(
            (d.percent, d.level.as_str(), d.charging),
            (50, "Medium", false)
        );
        assert_eq!(d.batteries[0].level, "2/4");
        assert_eq!(read(1, 600, 1, 66).level, "1/4");
        assert_eq!(read(2, 999, 1, 66).level, "Low");
        let exact = read(2, 999, 1, 10);
        assert!(exact.level.is_empty() && exact.percent == 10);
        let missing = read(255, 1000, 1, 255);
        assert!(missing.connected && missing.level.is_empty() && !missing.live());
    }

    #[test]
    fn reject_invalid_scales_and_ambiguous_state_maps() {
        let accept =
            |field: Value| parse_profile(&json!({"profile":setup(json!([field]))})).is_ok();
        let mut field = part("Main", 2);
        field["scale"] = json!("bars");
        assert!(accept(field.clone()));
        field["max"] = json!(101);
        assert!(!accept(field.clone()));
        field["min"] = json!(100);
        assert!(accept(field.clone()));
        field["min"] = json!(101);
        assert!(!accept(field));
        let mapping = json!({"raw":2,"label":"high"});
        let field = json!({"name":"A","offset":2,"mask":255,"min":2,"max":100,
            "scale":"state","states":[mapping]});
        assert!(accept(field.clone()));
        let mut no_states = field.clone();
        no_states.as_object_mut().unwrap().remove("states");
        assert!(!accept(no_states.clone()));
        for scale in [json!("unknown"), json!(null), json!({"state":null})] {
            no_states["scale"] = scale;
            assert!(!accept(no_states.clone()));
        }
        for (key, value) in [
            ("inverted", json!(true)),
            ("scale", json!("percent")),
            ("scale", json!("bars")),
            ("scale", json!("estimate")),
            ("states", json!([])),
            ("states", json!(null)),
            ("states", json!([mapping,{"raw":2,"label":"low"}])),
            ("states", json!([{"raw":1,"label":"low"}])),
            ("states", json!([{"raw":101,"label":"low"}])),
            ("states", json!([{"raw":2,"label":"HIGH"}])),
            ("states", json!([{"raw":2,"label":{"full":null}}])),
            ("states", json!([{"raw":2,"label":"high","percent":100}])),
        ] {
            let mut invalid = field.clone();
            invalid[key] = value;
            assert!(!accept(invalid.clone()), "{invalid}");
        }
        let mut field = field;
        for n in [32, 33] {
            field["states"] = Value::Array(
                (2..2 + n)
                    .map(|raw| json!({"raw":raw,"label":"low"}))
                    .collect(),
            );
            assert_eq!(accept(field.clone()), n == 32);
        }
        let mut old: Value =
            serde_json::from_str(include_str!("../../../docs/custom-device.example.json")).unwrap();
        old["source"]["scale"] = json!("estimate");
        assert!(parse_profile(&json!({"profile":old})).is_err());
    }

    #[test]
    fn roles_are_strict_and_unique_except_for_microphones() {
        let default = profile(json!([part("Left", 2), part("tX8", 3)]));
        let encoded = json!(default);
        assert!(encoded["source"]["batteries"][0].get("role").is_none());
        let fields = default.layout().fields().unwrap();
        assert_eq!(fields[0].effective_role(), Some(Role::Left));
        assert_eq!(fields[1].effective_role(), Some(Role::Microphone));
        for (role, inferred) in [
            ("Left", " lEfT "),
            ("Right", "RIGHT"),
            ("Case", "case"),
            ("Case", "充電盒"),
        ] {
            let mut alias = part("Alias", 2);
            alias["role"] = json!(role);
            let mut other = part("Other", 3);
            other["role"] = json!(role);
            for second in [part(inferred, 3), other] {
                let setup = setup(json!([alias, second]));
                assert!(parse_profile(&json!({"profile":setup})).is_err());
            }
        }
        for role in [
            json!("left"),
            json!("Microphone"),
            json!("TX1"),
            json!(""),
            json!(null),
            json!(1),
            json!({"Left":null}),
        ] {
            let mut field = part("Alias", 2);
            field["role"] = role;
            assert!(parse_profile(&json!({"profile":setup(json!([field]))})).is_err());
        }
    }

    #[test]
    fn sixteen_bit_endianness_inversion_and_shared_status_bits() {
        let p = profile(json!([
            {"name":"Left","encoding":"u16be","offset":2,"mask":65535,"min":3000,"max":4200},
            {"name":"Right","encoding":"u16le","offset":4,"mask":4095,"min":3600,"max":4000,"inverted":true,
                "charge":{"offset":5,"mask":128},
                "online":{"offset":5,"mask":64,"inverted":true},
                "mute":{"offset":5,"mask":32,"inverted":true},
                "full":{"offset":5,"mask":16}},
            {"name":"Case","encoding":"u16le","offset":6,"mask":65535,"min":0,"max":65535}
        ]));
        // 3600 (half), inverted 3900 (one quarter), full 16-bit range.
        let mut packet = [1, 170, 0x0e, 0x10, 0x3c, 0x8f, 255, 255, 0, 0, 0, 0];
        let d = p.decode("a", &packet).unwrap();
        assert_eq!(d.via, "2.4 GHz");
        assert_eq!((d.percent, d.charging), (25, true));
        assert_eq!(d.batteries[0].percent, 50);
        assert_eq!(d.batteries[1].percent, 25);
        assert!(d.batteries[1].muted && !d.batteries[1].full);
        assert_eq!(d.batteries[2].percent, 100);
        assert!(!d.batteries[2].full); // Maximum numeric code, no completion bit.
        packet[5] |= 0x40;
        let d = p.decode("a", &packet).unwrap();
        assert_eq!((d.percent, d.charging), (50, false));
        assert_eq!(
            d.batteries[1],
            Component {
                name: "Right".into(),
                percent: -1,
                online: false,
                ..Default::default()
            }
        );
        assert_eq!(
            p,
            parse_profile(&json!({"json":serde_json::to_string(&p).unwrap()})).unwrap()
        );
    }

    #[test]
    fn shifted_fields_can_share_bytes_but_never_overlap_in_either_byte_order() {
        let mut parts = json!([
            {"name":"A","encoding":"u16be","offset":2,"mask":4080,"min":0,"max":200},
            {"name":"B","offset":2,"mask":240,"min":0,"max":15},
            {"name":"C","offset":3,"mask":15,"min":0,"max":15}
        ]);
        let d = profile(parts.clone())
            .decode("a", &[1, 170, 0xf6, 0x48, 0, 0, 0, 0, 0, 0, 0, 0])
            .unwrap();
        assert_eq!(
            d.batteries.iter().map(|p| p.percent).collect::<Vec<_>>(),
            [50, 100, 53]
        );
        parts[0]["encoding"] = json!("u16le");
        assert!(parse_profile(&json!({"profile":setup(parts)})).is_err());
    }

    #[test]
    fn offline_unknown_and_zero_are_distinct_and_activation_needs_a_current_reading() {
        let mut left = part("Left", 2);
        left["online"] = json!({"offset":4,"mask":1});
        left["charge"] = json!({"offset":5,"mask":1});
        let mut right = part("Right", 3);
        right["online"] = json!({"offset":4,"mask":2});
        let p = profile(json!([left, right]));
        let read = |a, b, links| {
            p.decode("a", &[1, 170, a, b, links, 1, 0, 0, 0, 0, 0, 0])
                .unwrap()
        };
        assert_eq!(read(0, 67, 2).percent, 67);
        assert_eq!(read(255, 67, 3).percent, 67);
        assert_eq!(read(67, 255, 3).percent, 67);
        assert_eq!(read(0, 67, 3).percent, 0);
        let tie = read(12, 12, 3);
        assert!(tie.batteries[0].charging && !tie.charging);
        let unknown = read(255, 101, 3);
        assert!(unknown.connected && unknown.percent == -1 && !unknown.live());
        let offline = read(12, 0, 0);
        assert!(!offline.connected && offline.percent == -1 && !offline.live());
        let r = Record {
            id: "a".to_owned(),
            enabled: false,
            profile: p.clone(),
        };
        assert_eq!(r.offline().batteries, offline.batteries);
        let mut state = State {
            records: vec![r.clone()],
            ..State::default()
        };
        let enable = json!({"id":"a","enabled":true,"confirm":true});
        for stale in [
            unknown,
            offline,
            p.decode("preview", &[1, 170, 10, 11, 3, 1, 0, 0, 0, 0, 0, 0])
                .unwrap(),
        ] {
            state.verify_read(&r, &tie).unwrap();
            assert!(state.verify_read(&r, &stale).is_err());
            assert!(state.replace("toggle", &enable).is_err());
        }
        state.verify_read(&r, &read(0, 67, 3)).unwrap();
        assert!(state.replace("toggle", &enable).unwrap()[0].enabled);
    }

    #[test]
    fn reject_ambiguous_or_unsafe_mappings_before_reading() {
        let parts = json!([part("Left", 2), part("Right", 3)]);
        let data = setup(parts);
        let reject = |p: Value| assert!(parse_profile(&json!({"profile":p})).is_err(), "{p}");
        for (key, value) in [
            ("offset", json!(7)),
            ("min", json!(0)),
            ("max", json!(100)),
            ("mask", json!(255)),
            ("charge", json!({"offset":6,"mask":1})),
            ("connection", json!("ble")),
            ("prefix", json!([0, 1])),
            ("batteries", json!([])),
        ] {
            let mut p = data.clone();
            p["source"][key] = value;
            reject(p);
        }
        for (key, value) in [
            ("name", json!(" RIGHT ")),
            ("name", json!("  ")),
            ("name", json!("\u{202e}")),
            ("name", json!("x".repeat(25))),
            ("encoding", json!("f32")),
            ("offset", json!(1)),
            ("offset", json!(3)),
            ("offset", json!(65535)),
            ("mask", json!(65535)),
            ("mask", json!(0)),
            ("mask", json!(253)),
            ("max", json!(0)),
            ("charge", json!({"offset":4,"mask":3})),
            ("online", json!({"offset":0,"mask":1})),
            ("mute", json!({"offset":1,"mask":1})),
            ("full", json!({"offset":3,"mask":1})),
            ("charge", json!({"offset":12,"mask":1})),
            ("write", json!([1, 2])),
        ] {
            let mut p = data.clone();
            p["source"]["batteries"][0][key] = value;
            reject(p);
        }
        for (offset, encoding, mask) in [(0, "u16le", 65280), (1, "u16be", 255)] {
            reject(setup(
                json!([{"name":"A","encoding":encoding,"offset":offset,"mask":mask,"min":0,"max":100}]),
            ));
        }
        let mut last = part("Last", 11);
        last["encoding"] = json!("u16le");
        reject(setup(json!([last])));
        let mut flags = part("A", 2);
        flags["online"] = json!({"offset":4,"mask":1});
        flags["charge"] = flags["online"].clone();
        reject(setup(json!([flags])));
        let mut fields = (2..=9).map(|n| part(&n.to_string(), n)).collect::<Vec<_>>();
        assert!(profile(json!(fields)).validate().is_ok());
        fields.push(part("ninth", 10));
        reject(setup(json!(fields)));
    }

    #[test]
    fn library_import_uses_the_same_layout_checks() {
        let mut doc = json!({"schema":1,"version":1,"rules":[{
            "id":"test-headset","release":256,"profile":setup(json!([part("Left",2),part("Right",3)]))
        }]});
        assert_eq!(validate_library(doc.to_string().as_bytes()).unwrap(), 1);
        doc["rules"][0]["profile"]["source"]["batteries"][1]["offset"] = json!(2);
        assert!(validate_library(doc.to_string().as_bytes()).is_err());
    }
}
