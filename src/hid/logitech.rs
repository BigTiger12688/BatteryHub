//! Logitech HID++ 1.0 and 2.0. A single physical receiver can expose the
//! short and long endpoints separately and relay replies through either.

use super::{Device, DeviceInfo, HidApi, HidDevice, lengths, opaque, product};
use hidapi::BusType;
use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::Ordering, mpsc::Sender},
    time::{Duration, Instant},
};

const SW: u8 = 0x0D;
const PING: [u8; 3] = [0, 0, 0x5A];

pub(super) fn known(pid: u16) -> bool {
    super::models::lookup(0x046D, pid).is_some_and(|b| b.driver == super::models::Driver::Logitech)
}

// Unknown Logitech products may only use the HID++ collections when the
// user has explicitly opted into experimental discovery. Never try an OEM
// protocol or a second vendor-specific driver on these dongles.
pub(super) fn eligible(c: &DeviceInfo) -> bool {
    if c.vendor_id() != 0x046D || super::blocked(c) {
        return false;
    }
    let pid = c.product_id();
    known(pid)
        || (!matches!(pid, 0 | 0xFFFF)
            && super::safety::EXPERIMENTAL.load(Ordering::Acquire)
            && !super::matched(0x046D, pid))
}

fn physical_key(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.split('#').skip(1);
    let hardware = parts.next().unwrap_or(&lower);
    let device = parts.next().unwrap_or("");
    let model = hardware.split("&col").next().unwrap_or(hardware);
    let index = device.rsplit_once('&').map_or(device, |(prefix, _)| prefix);
    opaque(format!("{model}#{index}").as_bytes())
}

#[derive(Default)]
struct Endpoints<'a> {
    short: Option<&'a DeviceInfo>,
    long: Option<&'a DeviceInfo>,
}

struct Radio {
    short: Option<HidDevice>,
    long: Option<HidDevice>,
}

#[derive(Debug, PartialEq)]
enum Reply {
    Data(Vec<u8>),
    Error(u8),
}

fn parse(r: &[u8], slot: u8, feature: u8, op: u8) -> Option<Reply> {
    if r.len() < 7 || !matches!(r[0], 0x10 | 0x11) || r[1] != slot {
        return None;
    }
    if r[2] == feature && r[3] == op {
        Some(Reply::Data(r[4..].to_vec()))
    } else if matches!(r[2], 0xFF | 0x8F) && r[3] == feature && r[4] == op {
        Some(Reply::Error(r[5]))
    } else {
        None
    }
}

impl Radio {
    fn request(
        &self,
        slot: u8,
        feature: u8,
        op: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Option<Reply> {
        let long = self.long.is_some() && feature != 0x81;
        let target = if long {
            self.long.as_ref()?
        } else {
            self.short.as_ref()?
        };
        let mut request = [0u8; 20];
        request[..4].copy_from_slice(&[if long { 0x11 } else { 0x10 }, slot, feature, op]);
        request[4..4 + params.len()].copy_from_slice(params);
        let n = if long { 20 } else { 7 };
        target.write(&request[..n]).ok()?;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut report = [0; 20];
        while Instant::now() < deadline {
            for device in [&self.long, &self.short].into_iter().flatten() {
                let size = device.read_timeout(&mut report, 15).ok()?;
                if let Some(reply) = parse(&report[..size], slot, feature, op) {
                    return Some(reply);
                }
            }
        }
        None
    }

    fn ping(&self, slot: u8) -> Option<Reply> {
        self.request(
            slot,
            0,
            0x10 | SW,
            &PING,
            if slot == 0xFF { 400 } else { 1000 },
        )
    }

    fn call(&self, slot: u8, feature: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
        match self.request(slot, feature, (function << 4) | SW, params, 500)? {
            Reply::Data(bytes) => Some(bytes),
            Reply::Error(_) => None,
        }
    }

    fn lookup(&self, slot: u8, feature_id: u16) -> Option<u8> {
        let index = self.call(slot, 0, 0, &feature_id.to_be_bytes())?[0];
        (index > 0 && index < 0x80).then_some(index)
    }

    fn battery(
        &self,
        slot: u8,
        pid: u16,
        legacy: bool,
        plans: &[super::flow::Flow],
        device: &mut Device,
    ) -> Option<()> {
        read_plans(pid, legacy, plans, device, |q, ms| {
            let (feature, op) = match *q {
                [reg, op] if legacy => (reg, op),
                [hi, lo, func] if !legacy && func < 16 => (
                    self.lookup(slot, u16::from_be_bytes([hi, lo]))?,
                    (func << 4) | SW,
                ),
                _ => return None,
            };
            match self.request(slot, feature, op, &[], ms)? {
                Reply::Data(p) => Some(p),
                _ => None,
            }
        })
    }

    fn identify(&self, slot: u8, d: &mut Device) {
        if let Some(f) = self.lookup(slot, 0x0003)
            && let Some(p) = self.call(slot, f, 0, &[])
            && let Some(unit) = p.get(1..5)
            && unit.iter().any(|x| *x != 0)
        {
            d.key = format!("logi:unit:{}", opaque(unit));
        }
        let Some(feature) = self.lookup(slot, 5) else {
            return;
        };
        if let Some(p) = self.call(slot, feature, 2, &[]) {
            d.kind = match p[0] {
                0 | 2 => "keyboard",
                3..=5 => "mouse",
                8 => "headset",
                0x0B | 0x0C => "gamepad",
                _ => &d.kind,
            }
            .into();
        }
        let Some(length) = self.call(slot, feature, 0, &[]) else {
            return;
        };
        let len = length[0] as usize;
        if !(1..=96).contains(&len) {
            return;
        }
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            let Some(chunk) = self.call(slot, feature, 1, &[name.len() as u8]) else {
                return;
            };
            let count = chunk.len().min(len - name.len());
            if count == 0 {
                return;
            }
            name.extend_from_slice(&chunk[..count]);
        }
        if let Ok(raw) = std::str::from_utf8(&name) {
            let name = raw.trim_matches(char::from(0)).trim();
            if !name.is_empty() && !name.chars().any(char::is_control) {
                d.name = if name.starts_with("Logitech") {
                    name.into()
                } else {
                    format!("Logitech {name}")
                };
            }
        }
    }
}

fn read_plans(
    pid: u16,
    legacy: bool,
    plans: &[super::flow::Flow],
    device: &mut Device,
    mut send: impl FnMut(&[u8], u64) -> Option<Vec<u8>>,
) -> Option<()> {
    for plan in plans {
        let mut calibrated = false;
        let Some(mut v) = plan.call(legacy, |q, ms| {
            calibrated = q.starts_with(&[31, 32]);
            send(q, ms)
        }) else {
            continue;
        };
        if v.millivolts != 0 || v.percent == 0 && plan.voltage_field() {
            let mv = v.millivolts;
            if !(2500..=4800).contains(&mv) {
                continue;
            }
            v.voltage_only = true;
            v.percent = voltage_percent(mv, calibrated.then_some(pid));
            v.detail = format!("Estimated from {mv} mV");
        }
        v.key.clone_from(&device.key);
        v.name.clone_from(&device.name);
        v.kind.clone_from(&device.kind);
        v.via.clone_from(&device.via);
        v.grace_sec = device.grace_sec;
        *device = v;
        return Some(());
    }
    None
}

// Piecewise linear estimates based on upstream's device-specific discharge
// curves. Charging voltage is less reliable than a real state-of-charge field.
fn voltage_percent(mv: i32, headset: Option<u16>) -> i32 {
    if let Some(pid) = headset
        && let Some(p) = crate::battery::calibration::lookup(Some((0x046d, pid))).voltage(mv)
    {
        return p;
    }
    let curve: &[(i32, i32)] = match headset {
        None => &[
            (4186, 100),
            (4067, 90),
            (3989, 80),
            (3922, 70),
            (3859, 60),
            (3811, 50),
            (3778, 40),
            (3751, 30),
            (3717, 20),
            (3671, 10),
            (3646, 5),
            (3579, 2),
            (3500, 0),
        ],
        _ => &[
            (4100, 100),
            (3850, 50),
            (3780, 30),
            (3730, 20),
            (3650, 5),
            (3300, 0),
        ],
    };
    if mv >= curve[0].0 {
        return 100;
    }
    for pair in curve.windows(2) {
        let (hi, high_pct) = pair[0];
        let (lo, low_pct) = pair[1];
        if mv >= lo {
            let span = hi - lo;
            return low_pct + ((mv - lo) * (high_pct - low_pct) + span / 2) / span;
        }
    }
    0
}

fn slots<'a>(
    pid: u16,
    bt: bool,
    receiver: bool,
    ping: Option<&Reply>,
    overrides: &'a [u8],
) -> &'a [u8] {
    if !overrides.is_empty() {
        return overrides;
    }
    if bt
        || (!receiver
            && (matches!(ping,Some(Reply::Data(p)) if p.len()>=3 && p[0]>=2)
                || (known(pid) && pid < 0xC000)))
    {
        &[0xFF]
    } else {
        &[1, 2, 3, 4, 5, 6]
    }
}

pub(super) fn poll(api: &HidApi, tx: &Sender<Device>) {
    static RETRY_AFTER: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
    let mut groups: BTreeMap<String, Endpoints> = BTreeMap::new();
    for info in api.device_list().filter(|i| eligible(i)) {
        let passthrough = info.product_id() == 0xC54F;
        let short = match (info.usage_page(), info.usage()) {
            (0xFF00, 1) => true,
            (0xFF00, 2) | (0xFF43, 0x0202) => false,
            (0xFF43, 0x0301) if passthrough => true,
            (0xFF43, 0x0302) if passthrough => false,
            _ => continue,
        };
        let expected = if short { 7 } else { 20 };
        let Some((input, output, _)) = lengths(info) else {
            continue;
        };
        if output != expected || input < expected {
            continue;
        }
        let key = physical_key(&info.path().to_string_lossy());
        let group = groups.entry(key).or_default();
        if short {
            group.short = Some(info)
        } else {
            group.long = Some(info)
        }
    }
    for (key, endpoint) in groups {
        let Some(info) = endpoint.long.or(endpoint.short) else {
            continue;
        };
        let pid = info.product_id();
        if !eligible(info) {
            continue;
        }
        if !known(pid)
            && let Ok(mut retry) = RETRY_AFTER.lock()
        {
            retry.retain(|_, t| t.elapsed() < Duration::from_secs(600));
            if retry.contains_key(&key) {
                continue;
            }
            retry.insert(key.clone(), Instant::now());
        }
        let radio = Radio {
            short: endpoint.short.and_then(|i| i.open_device(api).ok()),
            long: endpoint.long.and_then(|i| i.open_device(api).ok()),
        };
        let path = info.path().to_string_lossy();
        let via_bt = matches!(info.bus_type(), BusType::Bluetooth)
            || path.contains("{00001812-")
            || path.contains("{00001124-");
        let receiver = (0xC500..=0xC5FF).contains(&pid)
            || product(info, "").to_ascii_lowercase().contains("receiver");
        let mut direct_ping = if !receiver && !via_bt {
            radio.ping(0xFF)
        } else {
            None
        };
        let plans = if known(pid) {
            super::engine::config(&super::engine::key((0x046d, pid))).flows
        } else {
            super::engine::BASE
                .configs
                .values()
                .find(|c| {
                    c.flows
                        .first()
                        .is_some_and(|f| f.external() && f.slots.is_empty() && !f.retry_ping)
                })
                .map(|c| c.flows.clone())
                .unwrap_or_default()
        };
        let Some(first) = plans.first() else { continue };
        let indices = slots(pid, via_bt, receiver, direct_ping.as_ref(), &first.slots);
        let mut retry = first.retry_ping;
        for &slot in indices {
            if !eligible(info) {
                break;
            }
            let direct = slot == 0xFF;
            let mut d = Device {
                key: format!("logi:{pid:04X}:{key}:{slot}"),
                name: if direct {
                    product(info, "Logitech")
                } else {
                    "Logitech wireless device".into()
                },
                via: if via_bt {
                    "Bluetooth"
                } else if direct {
                    super::CABLE
                } else {
                    super::WIRELESS
                }
                .into(),
                kind: if !first.slots.is_empty() {
                    "mouse"
                } else if pid < 0x1000 || info.usage_page() == 0xFF43 {
                    "headset"
                } else {
                    "other"
                }
                .into(),
                grace_sec: if direct && !via_bt { 60 } else { 1800 },
                ..Device::default()
            };
            let mut ping = direct_ping
                .take()
                .filter(|_| direct)
                .or_else(|| radio.ping(slot));
            if ping.is_none() && retry {
                retry = false;
                ping = radio.ping(slot);
            }
            match ping {
                Some(Reply::Data(p)) if p[0] >= 2 => {
                    if radio.battery(slot, pid, false, &plans, &mut d).is_none() {
                        continue;
                    }
                    radio.identify(slot, &mut d);
                }
                Some(Reply::Error(1)) => {
                    if radio.battery(slot, pid, true, &plans, &mut d).is_none() {
                        continue;
                    }
                }
                _ => continue,
            }
            if !known(pid) {
                super::safety::detected(0x046D, pid);
                if let Ok(mut retry) = RETRY_AFTER.lock() {
                    retry.remove(&key);
                }
            }
            if tx.send(d.with_product((0x046D, pid))).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_hidpp_legacy_and_dynamic_feature_selection() {
        let plans = &super::super::engine::BASE.configs["046D:C547"].flows;
        let mut d = Device::default();
        let mut requests = vec![];
        read_plans(0, true, plans, &mut d, |q, _| {
            requests.push(q.to_vec());
            Some(if q[1] == 13 {
                vec![0, 0, 0]
            } else {
                vec![6, 33, 0]
            })
        })
        .unwrap();
        assert_eq!(requests, [vec![129, 13], vec![129, 7]]);
        assert_eq!(d.percent, 75);
        assert!(d.charging);
    }
    fn battery_data(id: u16, pid: u16, p: &[u8], d: &mut Device) -> Option<()> {
        let plans = &super::super::engine::BASE.configs["046D:C547"].flows;
        read_plans(pid, false, plans, d, |q, _| {
            q.starts_with(&id.to_be_bytes()).then(|| p.to_vec())
        })
    }
    #[test]
    fn cable_bluetooth_passthrough_and_receiver_slots() {
        let slots = |pid, bt, rx, ping: Option<&Reply>| {
            super::slots(
                pid,
                bt,
                rx,
                ping,
                super::super::engine::BASE
                    .configs
                    .get(&super::super::engine::key((0x046d, pid)))
                    .and_then(|c| c.flows.first())
                    .map_or(&[][..], |v| &v.slots),
            )
        };
        let data = Reply::Data(vec![2, 1, 0x5A]);
        assert_eq!(slots(0xC54F, false, true, Some(&data)), [1]);
        assert_eq!(slots(0xC547, false, true, None), [1, 2, 3, 4, 5, 6]);
        assert_eq!(slots(0xC090, false, false, Some(&data)), [255]);
        assert_eq!(slots(0xB013, true, false, None), [255]);
        let mut d = Device::default();
        battery_data(0x1004, 0, &[0, 7, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.level.as_str()), (60, "Good"));
    }

    #[test]
    fn foreign_replies_and_explicit_errors() {
        let ping = [0x10, 1, 0, 0x1D, 2, 0, 0x5A];
        assert_eq!(
            parse(&ping, 1, 0, 0x1D),
            Some(Reply::Data(vec![2, 0, 0x5A]))
        );
        assert!(parse(&ping, 2, 0, 0x1D).is_none());
        assert!(parse(&ping, 1, 0, 0x1A).is_none());
        assert_eq!(
            parse(&[0x10, 3, 0x8F, 0, 0x1D, 1, 0], 3, 0, 0x1D),
            Some(Reply::Error(1))
        );
    }

    #[test]
    fn separate_physical_receivers_but_join_endpoints() {
        let p1 = physical_key("hid#vid_046d&pid_c547&mi_02&col01#8&abcd&0&0000#guid");
        let p2 = physical_key("hid#vid_046d&pid_c547&mi_02&col02#8&abcd&0&0001#guid");
        let p3 = physical_key("hid#vid_046d&pid_c547&mi_02&col02#8&dcba&0&0001#guid");
        assert_eq!(p1, p2);
        assert_ne!(p1, p3);
    }

    #[test]
    fn feature_decoding_and_voltage_curve() {
        let mut d = Device::default();
        battery_data(0x1004, 0, &[0, 4, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.level.as_str()), (60, "Good"));
        battery_data(0x1000, 0, &[0, 0, 3], &mut d).unwrap();
        assert_eq!(d.percent, 100);
        assert!(d.full && !d.charging);
        for id in [0x1004, 0x1000] {
            let mut device = Device::default();
            battery_data(id, 0, &[100, 8, 1], &mut device).unwrap();
            assert!(!device.full && device.charging);
            battery_data(id, 0, &[100, 8, 3], &mut device).unwrap();
            assert!(device.full && !device.charging);
        }
        assert!(battery_data(0x1001, 0, &[0, 0, 0], &mut d).is_none());
        assert_eq!(voltage_percent(4300, None), 100);
        assert_eq!(voltage_percent(3579, None), 2);
        assert_eq!(voltage_percent(3758, Some(0x0ABA)), 50);
        for pid in [None, Some(0x0AB5), Some(0x0A66), Some(0x0AAA)] {
            for mv in 3000..4300 {
                assert!(voltage_percent(mv, pid) <= voltage_percent(mv + 1, pid));
            }
        }
    }
}
