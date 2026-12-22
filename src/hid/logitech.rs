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
    matches!(
        pid,
        0xC52B
            | 0xC52F
            | 0xC531
            | 0xC532
            | 0xC534
            | 0xC537
            | 0xC539
            | 0xC53A
            | 0xC53F
            | 0xC540
            | 0xC541
            | 0xC545
            | 0xC547
            | 0xC548
            | 0xC54F
            | 0x0A66
            | 0x0AC4
            | 0x0A5C
            | 0x0A89
            | 0x0A5B
            | 0x0A87
            | 0x0AFE
            | 0x0AB5
            | 0x0AAA
            | 0x0ABA
            | 0x0AA7
            | 0x0AFB
            | 0xB34C
    )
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

    fn legacy(&self, slot: u8, device: &mut Device) -> Option<()> {
        for register in [0x0D, 0x07] {
            let Some(Reply::Data(p)) = self.request(slot, 0x81, register, &[], 450) else {
                continue;
            };
            if p[0] == 0 {
                continue;
            }
            if register == 0x0D {
                if p[0] > 100 {
                    continue;
                }
                device.percent = p[0].into();
                device.charging = matches!(p[2], 0x21..=0x26);
            } else {
                device.percent = *[0, 5, 10, 20, 35, 50, 75, 100].get(p[0] as usize)?;
                device.level = match p[0] {
                    7 => "Full",
                    5..=6 => "Good",
                    3..=4 => "Low",
                    _ => "Critical",
                }
                .into();
                device.charging = matches!(p[1], 0x21..=0x26);
            }
            return Some(());
        }
        None
    }

    fn battery(&self, slot: u8, pid: u16, device: &mut Device) -> Option<()> {
        for (id, function) in [(0x1004, 1), (0x1000, 0), (0x1001, 0), (0x1F20, 0)] {
            let Some(feature) = self.lookup(slot, id) else {
                continue;
            };
            let Some(p) = self.call(slot, feature, function, &[]) else {
                continue;
            };
            if battery_data(id, pid, &p, device).is_some() {
                return Some(());
            }
        }
        None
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

fn battery_data(id: u16, pid: u16, p: &[u8], d: &mut Device) -> Option<()> {
    let &[a, b, state, ..] = p else { return None };
    match id {
        0x1004 => {
            if (1..=100).contains(&a) {
                d.percent = a.into();
            } else {
                let (level, label) = match b & 15 {
                    8..=15 => (100, "Full"),
                    4..=7 => (60, "Good"),
                    2..=3 => (20, "Low"),
                    1 => (5, "Critical"),
                    0 if state == 3 => (100, "Full"),
                    _ => return None,
                };
                d.percent = level;
                d.level = label.into();
            }
            d.charging = matches!(state, 1..=3);
        }
        0x1000 if a <= 100 => {
            d.percent = if a == 0 && state == 3 { 100 } else { a.into() };
            d.charging = matches!(state, 1..=4);
        }
        0x1001 | 0x1F20 => {
            let mv = i32::from(u16::from_be_bytes([a, b]));
            if !(2500..=4800).contains(&mv) {
                return None;
            }
            d.millivolts = mv;
            d.charging = if id == 0x1001 {
                state & 0x80 != 0
            } else {
                state == 3
            };
            d.percent = voltage_percent(mv, if id == 0x1F20 { Some(pid) } else { None });
            d.detail = format!("Estimated from {mv} mV");
        }
        _ => return None,
    }
    Some(())
}

// Piecewise linear estimates based on upstream's device-specific discharge
// curves. Charging voltage is less reliable than a real state-of-charge field.
fn voltage_percent(mv: i32, headset: Option<u16>) -> i32 {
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
        Some(0x0A66) => &[
            (4200, 100),
            (3850, 50),
            (3790, 30),
            (3750, 20),
            (3680, 5),
            (3330, 0),
        ],
        Some(0x0AC4) => &[
            (4175, 100),
            (3817, 50),
            (3766, 30),
            (3730, 20),
            (3664, 5),
            (3310, 0),
        ],
        Some(0x0A5C | 0x0A89 | 0x0A5B | 0x0A87 | 0x0AFE) => &[
            (4100, 100),
            (3950, 80),
            (3850, 60),
            (3750, 40),
            (3650, 20),
            (3500, 10),
            (3300, 5),
            (3150, 0),
        ],
        Some(0x0AB5) => &[
            (4175, 100),
            (4127, 95),
            (4086, 90),
            (4054, 85),
            (4001, 80),
            (3968, 75),
            (3944, 70),
            (3914, 65),
            (3875, 60),
            (3840, 55),
            (3818, 50),
            (3800, 45),
            (3783, 40),
            (3771, 35),
            (3759, 30),
            (3744, 25),
            (3725, 20),
            (3695, 15),
            (3675, 10),
            (3630, 5),
            (3341, 0),
        ],
        Some(0x0AAA | 0x0ABA) => &[
            (4102, 100),
            (4046, 95),
            (3993, 90),
            (3950, 85),
            (3915, 80),
            (3877, 75),
            (3838, 70),
            (3809, 65),
            (3789, 60),
            (3772, 55),
            (3758, 50),
            (3747, 45),
            (3736, 40),
            (3722, 35),
            (3707, 30),
            (3687, 25),
            (3661, 20),
            (3644, 15),
            (3548, 10),
            (3426, 5),
            (3293, 0),
        ],
        Some(0x0AA7 | 0x0AFB) => &[
            (4150, 100),
            (3830, 50),
            (3780, 30),
            (3740, 20),
            (3670, 5),
            (3320, 0),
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

fn slots(pid: u16, bt: bool, receiver: bool, ping: Option<&Reply>) -> &'static [u8] {
    if pid == 0xC54F {
        return &[1];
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
        let indices = slots(pid, via_bt, receiver, direct_ping.as_ref());
        let mut retry = pid == 0xC534;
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
                kind: if pid == 0xC54F {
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
                    if radio.battery(slot, pid, &mut d).is_none() {
                        continue;
                    }
                    radio.identify(slot, &mut d);
                }
                Some(Reply::Error(1)) => {
                    if radio.legacy(slot, &mut d).is_none() {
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
            super::voltage_charge::apply(&mut d, pid);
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
    fn cable_bluetooth_passthrough_and_receiver_slots() {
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
        assert!(d.charging);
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
