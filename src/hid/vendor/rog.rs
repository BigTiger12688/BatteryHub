//! Match an output/input channel, optionally consume its report ID and
//! apply its local template. Never borrow a similarly named template.
use super::{Radio, engine, text};
use crate::{
    Device,
    hid::{lengths, models::Wire, query},
};
use hidapi::{DeviceInfo, HidApi};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Channels {
    min_page: u16,
    min_input: u16,
    min_output: u16,
    timeout_ms: u16,
    grace_sec: u32,
    key: String,
    channels: Vec<Channel>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Channel {
    name: String,
    kind: String,
    canonical: String,
    report: u8,
    interface: i32,
    scale: u16,
    template: String,
    suffix: String,
    min_percent: u8,
    via: String,
    collection_path: String,
    strip_report: bool,
}
impl Channels {
    pub(super) fn valid(&self) -> bool {
        self.min_page >= 0xff00
            && (1..=1024).contains(&self.min_input)
            && (1..=1024).contains(&self.min_output)
            && (1..=5000).contains(&self.timeout_ms)
            && self.grace_sec <= 86400
            && text(&self.key)
            && (1..=16).contains(&self.channels.len())
            && self.channels.iter().all(|c| {
                (1..=100).contains(&c.scale)
                    && c.min_percent <= 100
                    && (-1..=255).contains(&c.interface)
                    && [&c.name, &c.kind, &c.template, &c.suffix, &c.via]
                        .into_iter()
                        .all(|s| text(s))
                    && u16::from_str_radix(&c.canonical, 16).is_ok()
                    && c.collection_path.len() <= 64
            })
    }
    pub(super) fn valid_for(&self, cfg: &engine::Config) -> bool {
        self.channels
            .iter()
            .all(|c| cfg.reports.contains(&c.template))
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.min_page >= b.min_page
            && self.min_input >= b.min_input
            && self.min_output >= b.min_output
            && self.channels.iter().all(|c| {
                b.channels.iter().any(|base| {
                    c.interface == base.interface
                        && c.report == base.report
                        && c.template == base.template
                        && c.collection_path == base.collection_path
                })
            })
    }
    fn parse_input(&self, ch: &Channel, w: &Wire, r: &[u8]) -> Option<Device> {
        let payload = if ch.strip_report {
            r.strip_prefix(&[ch.report])?
        } else {
            r
        };
        let value = w.decode(payload)?;
        let level = u16::from(value.percent).checked_mul(ch.scale)?;
        if !(u16::from(ch.min_percent)..=100).contains(&level) {
            return None;
        }
        let id = u16::from_str_radix(&ch.canonical, 16).ok()?;
        Some(Device {
            key: format!("{}:{id:04x}:{}", self.key, ch.suffix),
            name: ch.name.clone(),
            kind: ch.kind.clone(),
            via: ch.via.clone(),
            percent: level.into(),
            charging: value.charging,
            grace_sec: self.grace_sec,
            ..Device::default()
        })
    }
}
pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pair = (info.vendor_id(), info.product_id());
    let id = engine::key(pair);
    let library = engine::snapshot();
    if !matches!(
        library.configs.get(&id)?.radio.as_deref(),
        Some(Radio::Channels(_))
    ) {
        return None;
    }
    let cfg = engine::config(&id);
    let Radio::Channels(r) = cfg.radio.as_deref()? else {
        return None;
    };
    let (input, output, _) = lengths(info)?;
    if usage.0 < r.min_page || output < r.min_output || input < r.min_input {
        return None;
    }
    let path = info.path().to_string_lossy().to_ascii_lowercase();
    let ch = r.channels.iter().find(|c| {
        (c.interface < 0 || c.interface == info.interface_number())
            && path.contains(&c.collection_path)
    })?;
    let w = engine::report_by_id(&id, &ch.template)?;
    let d = crate::hid::access::open(info, api).ok()?;
    query(
        &d,
        &w.request,
        cfg.timeout_ms.unwrap_or(r.timeout_ms).into(),
        |data| r.parse_input(ch, &w, data),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(id: &str, rid: u8, data: &[u8], min: Option<u8>) -> Option<Device> {
        let mut cfg = engine::BASE.configs[id].clone();
        let Radio::Channels(r) = cfg.radio.as_deref_mut()? else {
            return None;
        };
        let mut ch = r.channels.iter().find(|c| c.report == rid)?.clone();
        if let Some(level) = min {
            ch.min_percent = level
        }
        r.parse_input(&ch, &engine::BASE.wire(id, &ch.template)?, data)
    }
    #[test]
    fn additional_keyboard_channels_respect_report_id_and_battery_range() {
        for (id, report) in [
            ("0B05:196B", 0),
            ("0B05:19F8", 0),
            ("0B05:1DA2", 0),
            ("0B05:1D6A", 2),
            ("0B05:1CE8", 2),
        ] {
            let mut r = [report, 0x12, 1, 0, 0, 0, 45, 0, 0, 1, 0, 0];
            let start = usize::from(report == 0);
            let device = parse(id, report, &r[start..], None).unwrap();
            assert_eq!((device.percent, device.charging), (45, true));
            assert!(parse(id, report, &r[start..5], None).is_none());
            for (offset, value) in [(1, 255), (2, 7), (6, 101), (6, 0)] {
                let mut bad = r;
                bad[offset] = value;
                assert!(parse(id, report, &bad[start..], None).is_none(), "{id}");
            }
            r[1..3].copy_from_slice(&[0xff, 0xaa]);
            assert!(parse(id, report, &r[start..], None).is_none());
        }
    }
    #[test]
    fn tx75_receiver_reports_charging_independently_of_the_level() {
        // #41 and ferloom/Wireless-Device-Battery-Monitor#1369.
        let id = "0B05:1D6A";
        let mut reply = [2, 0x12, 1, 0, 0, 0, 0x5a, 2, 1, 1, 0x0a, 0];
        let read = |bytes: &[u8]| parse(id, 2, bytes, None).map(|d| (d.percent, d.charging));
        assert_eq!(read(&reply), Some((90, true)));
        reply[6] = 0x61;
        assert_eq!(read(&reply), Some((97, true)));
        reply[6] = 0x64;
        reply[9..11].fill(0);
        assert_eq!(read(&reply), Some((100, false)));
        reply[0] = 3;
        assert!(read(&reply).is_none());
    }
    #[test]
    fn rog_uses_report_id_aware_offsets() {
        let mut r = [2, 0x12, 1, 0, 0, 0, 71, 0, 0, 1, 0, 0];
        let k = parse("0B05:1A85", 2, &r, None).unwrap();
        assert_eq!(k.percent, 71);
        assert!(k.charging);
        assert_eq!(parse("0B05:1A83", 0, &r[1..], None).unwrap().key, k.key);
        r[1..3].copy_from_slice(&[0xff, 0xaa]);
        assert!(parse("0B05:1A85", 2, &r, None).is_none());
    }
    #[test]
    fn rog_coarse_mouse_ignores_unavailable_level() {
        let mut r = [0x12, 7, 0, 0, 3, 0, 0, 0, 0, 0, 0];
        assert_eq!(parse("0B05:1960", 0, &r, None).unwrap().percent, 75);
        r[4] = 0;
        assert!(parse("0B05:1960", 0, &r, None).is_none());
        assert_eq!(parse("0B05:1960", 0, &r, Some(0)).unwrap().percent, 0);
        r[4] = 255;
        assert!(parse("0B05:1960", 0, &r, None).is_none());
    }
}
