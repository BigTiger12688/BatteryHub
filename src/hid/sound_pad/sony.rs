//! Sony PlayStation Link and the passive 0xB0 Pulse family.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub(super) fn model(vid: u16, pid: u16) -> Option<(&'static str, &'static str)> {
    Some(match (vid, pid) {
        (0x054c, 0x0ecc) => ("pslink:0ecc", "PULSE Explore"),
        (0x054c, 0x0d5e) => ("sony:pulse3d", "Sony PULSE 3D"),
        (0x12ba, 0x0035) => ("sony:gold-wireless", "Sony Gold Wireless"),
        (0x12ba, 0x0050) => ("sony:platinum-wireless", "Sony Platinum Wireless"),
        _ => return None,
    })
}

fn explore(device: &mut Device, levels: u8) {
    let percent = |v: u8| (i32::from(v) * 100 + 7) / 15;
    let (l, r) = (percent(levels & 15), percent(levels >> 4));
    device.battery_summary = crate::BatterySummary::Pair;
    device.batteries = [("L", l), ("R", r)]
        .map(|(name, percent)| crate::Component {
            name: name.into(),
            percent,
            ..Default::default()
        })
        .to_vec();
    device.summarize_batteries();
}

fn link(d: &HidDevice, size: usize, mut device: Device) -> Option<Device> {
    let get = |id| {
        let mut b = vec![0; size];
        b[0] = id;
        let n = d.get_feature_report(&mut b).ok()?;
        b.truncate(n);
        (b.len() > 1 && b[0] == id).then_some(b)
    };
    if get(0x82)?[1] == 0 {
        device.connected = false;
        return Some(device);
    }
    let name = get(0xa0)?;
    let ascii: Vec<_> = name[1..]
        .iter()
        .copied()
        .take_while(|v| (32..127).contains(v))
        .collect();
    if ascii != b"PULSE Explore" {
        return None;
    }
    explore(&mut device, *get(0xb0)?.get(55)?);
    Some(device)
}

#[derive(Default, Clone, Copy, PartialEq)]
struct Pulse {
    level: Option<u8>,
    charging: bool,
    connected: bool,
}
impl Pulse {
    fn update(&mut self, r: &[u8]) -> bool {
        if r.len() < 8 || r[0] != 0xb0 {
            return false;
        }
        self.connected = r[4] & 8 != 0;
        self.charging = r[3] == 128;
        if r[3] <= 100 {
            self.level = Some(r[3]);
        }
        true
    }
}

struct Slot {
    seen: Instant,
    pulse: Pulse,
    ready: bool,
    done: bool,
}
type Slots = BTreeMap<String, Arc<Mutex<Slot>>>;

// Status frames can be minutes apart. Reuse a single passive handle between
// scans and expire it after 120s without enumeration or after an unplug.
fn pulse(api: &HidApi, info: &DeviceInfo, size: usize, mut device: Device) -> Option<Device> {
    static SLOTS: Mutex<Slots> = Mutex::new(BTreeMap::new());
    let key = opaque(info.path().to_bytes());
    let mut slots = SLOTS.lock().ok()?;
    slots.retain(|_, slot| {
        slot.lock()
            .is_ok_and(|s| !s.done && s.seen.elapsed().as_secs() < 120)
    });
    if !slots.contains_key(&key) {
        let d = info.open_device(api).ok()?;
        let mut value = Pulse::default();
        let ready = Control::open(api, info)
            .and_then(|c| c.input(0xb0, size))
            .is_some_and(|r| value.update(&r));
        let slot = Arc::new(Mutex::new(Slot {
            seen: Instant::now(),
            pulse: value,
            ready,
            done: false,
        }));
        let listener = slot.clone();
        let ids = (info.vendor_id(), info.product_id());
        std::thread::Builder::new()
            .name("pulse-status".into())
            .spawn(move || {
                let mut b = [0; 1024];
                loop {
                    let received = d.read_timeout(&mut b, 2000);
                    let Ok(mut s) = listener.lock() else {
                        break;
                    };
                    if received.is_err()
                        || s.seen.elapsed().as_secs() >= 120
                        || super::super::ignored(ids.0, ids.1)
                    {
                        s.done = true;
                        break;
                    }
                    let previous = s.pulse;
                    if s.pulse.update(&b[..received.unwrap_or_default()]) {
                        if !s.ready || previous != s.pulse {
                            super::super::notify_change();
                        }
                        s.ready = true;
                    }
                }
            })
            .ok()?;
        slots.insert(key.clone(), slot);
    }
    let mut slot = slots.get(&key)?.lock().ok()?;
    slot.seen = Instant::now();
    if !slot.ready {
        return None;
    }
    device.percent = slot.pulse.level.map(i32::from).unwrap_or(-1);
    device.charging = slot.pulse.charging;
    device.connected = slot.pulse.connected;
    Some(device)
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    (key, name): (&str, &str),
    usage: (u16, u16),
    (i, _, f): (u16, u16, u16),
) -> Option<Device> {
    if usage != (0xff01, 0x20) {
        return None;
    }
    let d = headset(key, name, 3600);
    match info.product_id() {
        0x0ecc if (64..=1024).contains(&f) => link(&info.open_device(api).ok()?, f.into(), d),
        0x0ecc => None,
        _ if (8..=1024).contains(&i) => pulse(api, info, i.into(), d),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_and_pulse_reports() {
        let mut d = Device::default();
        explore(&mut d, 0xf7);
        assert_eq!(d.percent, 47);
        assert_eq!(d.batteries[1].percent, 100);
        let mut p = Pulse::default();
        assert!(!p.update(&[0xb0, 0, 0, 72]));
        assert!(p.update(&[0xb0, 0, 0, 72, 8, 0, 0, 0]));
        assert!(p.connected);
        p.update(&[0xb0, 0, 0, 0x80, 8, 0, 0, 0]);
        assert_eq!(p.level, Some(72));
        assert!(p.charging);
    }
}
