//! A single HID reply can describe several independently powered parts.
//! Resolve ranges in report coordinates, including the report ID at byte 0.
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
    offset: u16,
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
    pub(super) offset: u16,
    pub(super) mask: u8,
    #[serde(default)]
    pub(super) inverted: bool,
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
        deserialize_with = "explicit_role"
    )]
    role: Option<Role>,
    offset: u16,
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
    mute: Option<Flag>,
}

impl Battery {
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
    fn validate(&self, used: &mut [u8]) -> Result<()> {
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
        let mut claim = |index: usize, mask: u8| -> Result<()> {
            let Some(byte) = used.get_mut(index).filter(|byte| **byte & mask == 0) else {
                return Err("电量或状态位超出报告范围、占用前缀或与其他字段重叠".into());
            };
            *byte |= mask;
            Ok(())
        };
        let pos = usize::from(self.offset);
        let [lo, hi] = self.mask.to_le_bytes();
        match self.encoding {
            Encoding::U8 => claim(pos, lo)?,
            Encoding::U16Le => {
                claim(pos, lo)?;
                claim(pos + 1, hi)?;
            }
            Encoding::U16Be => {
                claim(pos, hi)?;
                claim(pos + 1, lo)?;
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
            claim(usize::from(status.offset), status.mask)?;
        }
        for f in [self.online, self.charge, self.full, self.mute]
            .into_iter()
            .flatten()
        {
            if !f.mask.is_power_of_two() {
                return Err("状态掩码只能包含一位".into());
            }
            claim(usize::from(f.offset), f.mask)?;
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

    fn read(&self, packet: &[u8]) -> Component {
        let status = self.status.as_ref().map(|s| s.read(packet));
        if status == Some(Status::Offline) || self.online.is_some_and(|f| !f.read(packet)) {
            return self.offline();
        }
        // Unknown levels can still report independent state flags.
        let mut cell = Component {
            name: self.name.trim().to_string(),
            percent: -1,
            status: status.map_or_else(String::new, |s| s.name().into()),
            charging: status == Some(Status::Charging)
                || self.charge.is_some_and(|f| f.read(packet)),
            full: status == Some(Status::Full) || self.full.is_some_and(|f| f.read(packet)),
            muted: self.mute.is_some_and(|f| f.read(packet)),
            ..Default::default()
        };
        // These states invalidate the battery bytes, which can contain stale values.
        if matches!(
            status,
            Some(Status::Sleeping | Status::Unknown | Status::Error)
        ) {
            return cell;
        }
        let raw = self.raw(packet);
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
            Scale::Percent if self.full.is_none() && status.is_none() => {
                cell.full = cell.percent == 100
            }
            _ => {}
        }
        cell
    }
}

impl Layout {
    fn fields(&self) -> Result<Cow<'_, [Battery]>> {
        let invalid = "请在单电量字段和多部件列表中选择一种";
        if let Some(batteries) = &self.batteries {
            if self.offset.is_some()
                || self.mask.is_some()
                || self.min.is_some()
                || self.max.is_some()
                || self.charge.is_some()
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
        Ok(Cow::Owned(vec![Battery {
            name: String::new(),
            role: None,
            offset: self.offset.ok_or(invalid)?,
            mask: self.mask.ok_or(invalid)?.into(),
            min: self.min.ok_or(invalid)?.into(),
            max: self.max.ok_or(invalid)?.into(),
            encoding: Encoding::U8,
            scale: Scale::Percent,
            states: None,
            status: None,
            inverted: false,
            online: None,
            charge: self.charge,
            full: None,
            mute: None,
        }]))
    }

    fn validated(&self) -> Result<Cow<'_, [Battery]>> {
        if !accepts_product(self.vid, self.pid) {
            return Err("标识无效、属于固件接口或已由内置驱动管理".into());
        }
        if self.usage_page < 0xff00 || self.usage == 0 {
            return Err("只可读取厂商自定义用途页及非零用途".into());
        }
        if !(2..=256).contains(&self.length) {
            return Err("报告长度应为 2 至 256，电量偏移须在报告 ID 之后且小于长度".into());
        }
        if self.prefix.len() > 16 || self.prefix.len() + 1 >= usize::from(self.length) {
            return Err("固定前缀最多 16 字节，不能覆盖电量字节".into());
        }
        let fields = self.fields()?;
        let mut used = [0u8; 256];
        used[..=self.prefix.len()].fill(255);
        for field in fields.iter() {
            if usize::from(field.offset) <= self.prefix.len() {
                return Err("固定前缀最多 16 字节，不能覆盖电量字节".into());
            }
            field.validate(&mut used[..usize::from(self.length)])?;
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
        let fields = self.validated()?;
        if packet.len() != usize::from(self.length)
            || packet[0] != self.report_id
            || !packet[1..].starts_with(&self.prefix)
        {
            return Err("报告长度、报告 ID 或固定前缀不匹配".into());
        }
        if self.batteries.is_none() {
            let cell = fields[0].read(packet);
            if cell.percent < 0 {
                return Err("原始电量超出量程，已丢弃读数".into());
            }
            device.percent = cell.percent;
            device.charging = cell.charging;
            return Ok(());
        }
        device.batteries = fields.iter().map(|f| f.read(packet)).collect();
        device.connected = device.batteries.iter().any(|c| c.online);
        device.asleep = device.connected
            && device
                .batteries
                .iter()
                .all(|c| !c.online || c.status == "sleeping");
        // Prefer the discharging part on ties so a second charging part at
        // the same level cannot silence a low-battery notification.
        let lowest = device
            .batteries
            .iter()
            .filter(|c| c.online && c.percent >= 0)
            .min_by_key(|c| (c.percent, c.charging));
        device.percent = lowest.map_or(-1, |c| c.percent);
        device.level = lowest.map_or_else(String::new, |c| c.level.clone());
        device.charging = lowest.is_some_and(|c| c.charging);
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
    fn exact_readings_keep_the_old_wire_shape() {
        let mut field = part("A", 2);
        let implicit = profile(json!([field]));
        field["scale"] = json!("percent");
        assert_eq!(implicit, profile(json!([field])));
        let encoded = json!(implicit);
        let source = &encoded["source"]["batteries"][0];
        assert!(source.get("scale").is_none() && source.get("states").is_none());
        let d = read_single(&implicit, 100, 0);
        let legacy = json!({"name":"A","percent":100,"online":true,
            "charging":false,"muted":false,"full":true});
        assert_eq!(json!(d.batteries[0]), legacy);
        assert_eq!(
            serde_json::from_value::<Component>(legacy).unwrap(),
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
        assert!(d.batteries[2].full);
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
