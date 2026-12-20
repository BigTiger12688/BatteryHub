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

// A missing field permits inference. If present, accept only a role string,
// never null or an externally tagged JSON object.
fn explicit_role<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Role>, D::Error> {
    use serde::de::IntoDeserializer;
    let name = String::deserialize(d)?;
    Role::deserialize(name.into_deserializer()).map(Some)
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

    fn percent(&self, packet: &[u8]) -> Option<i32> {
        let i = usize::from(self.offset);
        let word = match self.encoding {
            Encoding::U8 => u16::from(packet[i]),
            Encoding::U16Le => u16::from_le_bytes([packet[i], packet[i + 1]]),
            Encoding::U16Be => u16::from_be_bytes([packet[i], packet[i + 1]]),
        };
        let raw = (word & self.mask) >> self.mask.trailing_zeros();
        if !(self.min..=self.max).contains(&raw) {
            return None;
        }
        let range = i32::from(self.max - self.min);
        let delta = if self.inverted {
            self.max - raw
        } else {
            raw - self.min
        };
        Some((i32::from(delta) * 100 + range / 2) / range)
    }

    fn offline(&self) -> Component {
        Component {
            name: self.name.trim().to_string(),
            online: false,
            percent: -1,
            ..Default::default()
        }
    }

    fn read(&self, packet: &[u8]) -> Component {
        if self.online.is_some_and(|f| !f.read(packet)) {
            return self.offline();
        }
        // An invalid value such as 0xff does not invalidate the other parts.
        // Keep online distinct from a valid, completely empty battery.
        let percent = self.percent(packet).unwrap_or(-1);
        Component {
            name: self.name.trim().to_string(),
            percent,
            online: true,
            charging: self.charge.is_some_and(|f| f.read(packet)),
            full: self.full.map_or(percent == 100, |f| f.read(packet)),
            muted: self.mute.is_some_and(|f| f.read(packet)),
        }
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
            let field = &fields[0];
            device.percent = field
                .percent(packet)
                .ok_or("原始电量超出量程，已丢弃读数")?;
            device.charging = field.charge.is_some_and(|f| f.read(packet));
            return Ok(());
        }
        device.batteries = fields.iter().map(|f| f.read(packet)).collect();
        device.connected = device.batteries.iter().any(|c| c.online);
        // Prefer the discharging part on ties so a second charging part at
        // the same level cannot silence a low-battery notification.
        let lowest = device
            .batteries
            .iter()
            .filter(|c| c.online && c.percent >= 0)
            .min_by_key(|c| (c.percent, c.charging));
        device.percent = lowest.map_or(-1, |c| c.percent);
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
