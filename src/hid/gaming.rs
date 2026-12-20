//! Bloody E-Signal, Pulsar SONiX, PixArt and DELUX families.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, product, query, read_until,
    special::{feature, sibling},
};
use std::{
    sync::atomic::{AtomicU8, Ordering},
    thread,
    time::Duration,
};

const BLOODY: &[(u8, u16, &str)] = &[
    (0x01, 0x3065, "Bloody R72 Ultra"),
    (0x02, 0x3066, "Bloody R72 Pro"),
    (0x03, 0x3067, "Bloody R73 Ultra"),
    (0x04, 0x3068, "Bloody R73 Pro"),
    (0x0B, 0x3046, "Bloody R72 Ultra Duo"),
    (0x0C, 0x3047, "Bloody R72 Pro Duo"),
    (0x0F, 0x3050, "Bloody R73 Ultra Duo"),
    (0x10, 0x3051, "Bloody R73 Pro Duo"),
    (0x15, 0x3078, "Bloody R72 Ultra Duo3"),
    (0x16, 0x3079, "Bloody R72 Pro Duo3"),
    (0x17, 0x3080, "Bloody R73 Ultra Duo3"),
    (0x18, 0x3081, "Bloody R73 Pro Duo3"),
    (0x19, 0x3117, "Bloody R76 Ultra Duo3"),
    (0x1A, 0x3118, "Bloody R76 Pro Duo3"),
    (0x1C, 0x3154, "Bloody R72A2 Ultra"),
    (0x32, 0x3082, "Bloody R72 Ultra3"),
    (0x33, 0x3083, "Bloody R72 Pro3"),
    (0x34, 0x3084, "Bloody R73 Ultra3"),
    (0x35, 0x3085, "Bloody R73 Pro3"),
    (0x36, 0x3115, "Bloody R76 Ultra3"),
    (0x37, 0x3116, "Bloody R76 Pro3"),
    (0x38, 0x3139, "Bloody R77 Ultra3"),
    (0x40, 0x2149, "Bloody R73-61F Ultra"),
    (0x41, 0x2150, "Bloody R73-61F Pro"),
    (0x42, 0x1149, "Bloody R72 Ultra+60E"),
    (0x43, 0x1150, "Bloody R72 Pro+60E"),
    (0x44, 0x3165, "Bloody R72 Ultra3"),
    (0x45, 0x3172, "Bloody R72 Ultra Duo"),
];

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    match vid {
        0x1956 => {
            matches!(pid, 0x3031 | 0x3064 | 0x3088 | 0x2088) || BLOODY.iter().any(|m| m.1 == pid)
        }
        0x3710 => matches!(pid, 0x3402 | 0x3406 | 0x5402..=0x5405 | 0x7401),
        0x248A => matches!(pid, 0x5B2E | 0x5B2F),
        0x093A => matches!(pid, 0x522C | 0x622C),
        0x04F3 => matches!(pid, 0x026E | 0x026F),
        _ => false,
    }
}

#[derive(Default)]
struct Burst {
    battery: Option<Reading>,
    dock: bool,
}
impl Burst {
    fn accept(&mut self, r: &[u8]) -> Option<()> {
        match r {
            [6, 0x56, pct, flag, ..] => self.battery = Reading::new(*pct, *flag != 0),
            [6, 0x58, flag, ..] => self.dock = *flag != 0,
            [6, 0x55, 0xBB, ..] if self.battery.is_some() => return Some(()),
            _ => (),
        }
        None
    }
    fn level(self) -> Option<Reading> {
        let mut reading = self.battery?;
        reading.charging |= self.dock;
        Some(reading)
    }
}
fn bloody(api: &HidApi, c: &DeviceInfo) -> Option<Device> {
    let pid = c.product_id();
    let notify = sibling(api, c, 0xFF01, Some(1))?;
    if lengths(notify)?.0 != 8 {
        return None;
    }
    let cmd = c.open_device(api).ok()?;
    let rx = notify.open_device(api).ok()?;
    let mut model = BLOODY.iter().find(|m| m.1 == pid);
    let cable = model.is_some();
    if !cable {
        cmd.send_feature_report(&[0, 0x80, 0, 0, 0, 0, 0, 0, 0x7F])
            .ok()?;
        let id = read_until(&cmd, 300, |r| match r {
            [0x80, _, _, _, id, link, ..] if *link != 0 => Some(*id),
            _ => None,
        })?;
        model = BLOODY.iter().find(|m| m.0 == id);
    }
    let (_, key, name) = model.copied().unwrap_or((0, pid, "Bloody wireless mouse"));
    cmd.send_feature_report(&[0, 0x80, 255, 0, 0, 0, 0, 0, 0x80])
        .ok()?;
    let mut push = Burst::default();
    read_until(&rx, 500, |r| push.accept(r));
    Some(
        push.level()?
            .device(format!("bloody:{key:04X}"), name, "mouse", cable),
    )
}

fn pulsar_request(register: u8) -> [u8; 65] {
    let mut q = [0; 65];
    q[2..5].copy_from_slice(&[8, register, 1]);
    q[63..].copy_from_slice(&(9 + u16::from(register)).to_le_bytes());
    q
}
fn pulsar(d: &HidDevice, pid: u16) -> Option<Reading> {
    let ask = |reg| {
        let req = pulsar_request(reg);
        for _ in 0..2 {
            d.send_feature_report(&req).ok()?;
            for _ in 0..6 {
                thread::sleep(Duration::from_millis(50));
                let mut r = [0; 65];
                if d.get_feature_report(&mut r).ok()? < 8 || r[2..5] != req[2..5] {
                    continue;
                }
                if r[1] == 1 {
                    return Some(r[7]);
                }
            }
        }
        None
    };
    let pct = ask(0x81)?;
    if pid == 0x5402 && pct == 0 {
        return None;
    }
    Reading::new(pct, pid == 0x5402 && ask(0x83) == Some(1))
}

fn pixart_push(r: &[u8]) -> Option<Reading> {
    let [9, a, b, c, d, e, f, g, ..] = r else {
        return None;
    };
    if a | b | c | d | e | f | g == 0 {
        return None;
    }
    if *a <= 1 && *b <= 100 && *c <= 5 && *d <= 6 && *f == 0 && *g == 0 {
        return Reading::new(*b, *a == 1);
    }
    if b & 15 > 6 || b >> 4 > 5 || c & 63 > 30 {
        return None;
    }
    Reading::new(a & 127, a & 128 != 0)
}

fn pixart(api: &HidApi, c: &DeviceInfo, f: u16) -> Option<Device> {
    let cable = c.product_id() == 0x622C;
    let d = c.open_device(api).ok()?;
    let query = |command, delay| {
        let r = feature(&d, usize::from(f), &[9, command], delay)?;
        if r.len() < 5 || r[1] != command {
            return None;
        }
        Some(r)
    };
    let info = query(0x8F, 100)?;
    let wraith = matches!(info[3], 18 | 20);
    let name = match info[3] {
        18 => "Wraith W1",
        20 => "Wraith W1 Freestyle",
        _ => "Incott mouse",
    };
    let mut pushed = None;
    for i in api.device_list().filter(|i| {
        i.vendor_id() == 0x093A
            && i.product_id() == c.product_id()
            && i.usage_page() == 0xFF05
            && !super::blocked(i)
            && lengths(i).is_some_and(|(n, _, _)| n >= 2)
    }) {
        if let Ok(rx) = i.open_device(api) {
            if wraith {
                // Read a button descriptor. This causes the W1 to send an input
                // status frame. Never transmit the write-configuration command.
                feature(&d, usize::from(f), &[9, 0x86, 0], 150);
            }
            pushed = read_until(&rx, 650, |r| match r {
                [9, p, ..] if wraith => Reading::new(p & 127, p & 128 != 0),
                _ if !wraith => pixart_push(r),
                _ => None,
            });
            if pushed.is_some() {
                break;
            }
        }
    }
    let status = pushed.or_else(|| {
        if wraith || (!cable && (info[2] != 1 || info[4] == 2)) {
            return None;
        }
        let r = query(0x89, 100)?;
        if r[2] | r[3] == 0 {
            return None;
        }
        Reading::new(r[2] & 127, r[2] & 128 != 0)
    })?;
    Some(status.device(format!("pixart:{name}"), name, "mouse", cable))
}

fn delux(d: &HidDevice, len: u16, cable: bool) -> Option<Reading> {
    static SEQUENCE: AtomicU8 = AtomicU8::new(1);
    for _ in 0..2 {
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let r = feature(d, usize::from(len), &[12, 1, 32, 0, seq], 20)?;
        if r.len() < 20 || r[2] != 32 || (!cable && r[6] == 0) {
            continue;
        }
        if r[18] > 100 || r[19] > 2 {
            return None;
        }
        if r[19] == 2 {
            return Reading::new(100, true);
        }
        if r[18] > 0 {
            return Reading::new(r[18], r[19] == 1);
        }
    }
    None
}

pub(super) fn poll(api: &HidApi, c: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (c.vendor_id(), c.product_id());
    let (i, o, f) = lengths(c)?;
    let iface = c.interface_number();
    let open = || c.open_device(api).ok();
    let cable = matches!(pid, 0x5B2E | 0x3402 | 0x3406 | 0x7401 | 0x26E);
    let name = product(c, "Wireless mouse");
    match (vid, pid, usage) {
        (0x1956, _, (0xFF02, 1)) if matches!(i, 64 | 65) && f == 9 => bloody(api, c),
        (0x3710, 0x5405 | 0x7401, (1, 0)) if (i, o) == (65, 65) => {
            let value = query(&open()?, &[0, 0xB4], 1000, |r| match r {
                [0xB4, p, _, _, _, 0x40, ch @ 0..=1, ..] => Reading::new(*p, *ch == 1),
                _ => None,
            })?;
            Some(value.device(
                "pulsar:pro".into(),
                if cable {
                    "Pulsar ZYWOO The Chosen X"
                } else {
                    &name
                },
                "mouse",
                cable,
            ))
        }
        (0x3710, 0x3402 | 0x3406 | 0x5402..=0x5404, (0xFFFF, 1))
            if f == 65
                && (pid != 0x5402 || iface == 3)
                && (pid != 0x5404 || (iface == 3 && i == 65 && o == 65)) =>
        {
            let model = match pid {
                0x3402 => "Pulsar X2 V3",
                0x3406 => "Pulsar X2 V3 eS",
                0x5404 => "Pulsar Feinmann FO1",
                _ => &name,
            };
            Some(pulsar(&open()?, pid)?.device(format!("pulsar:{pid:04X}"), model, "mouse", cable))
        }
        (0x248A, _, (0xFF00, 1)) if (33..=128).contains(&f) => {
            let model = if name.to_lowercase().contains("sora") {
                "Ninjutso Sora"
            } else {
                "Delux M800 Pro"
            };
            Some(delux(&open()?, f, cable)?.device("delux:m800".into(), model, "mouse", cable))
        }
        (0x093A, _, (0xFF05, _)) if (9..=128).contains(&f) => pixart(api, c, f),
        (0x04F3, _, (10, _)) if i == 32 => {
            let value = read_until(&open()?, 1100, |r| match r {
                [4, 1, 1, 1, p, charge @ 0..=1, ..] if r.len() >= 12 => {
                    Reading::new(*p, *charge == 1)
                }
                [4, 0, 1, 1, _, _, ..] => None,
                [4, a, b, c, p, ..] if !cable && a | b | c != 0 => Reading::new(*p, false),
                _ => None,
            })?;
            Some(value.device("elan:026f".into(), &name, "mouse", cable))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bloody_accepts_dock_during_burst() {
        let mut b = Burst::default();
        assert!(b.accept(&[6, 0x55, 0xBB]).is_none());
        b.accept(&[6, 0x56, 38, 0]);
        b.accept(&[6, 0x58, 1]);
        assert!(b.accept(&[6, 0x55, 0xBB]).is_some());
        assert_eq!(b.level(), Reading::new(38, true));
        assert_eq!(BLOODY.len(), 28);
    }
    #[test]
    fn pixart_packed_and_legacy() {
        assert_eq!(
            pixart_push(&[9, 0xA8, 3, 1, 0, 0, 0, 0]),
            Reading::new(40, true)
        );
        assert_eq!(
            pixart_push(&[9, 1, 62, 3, 5, 0, 0, 0]),
            Reading::new(62, true)
        );
        assert_eq!(pixart_push(&[9, 0, 0, 0, 0, 0, 0, 0]), None);
    }
    #[test]
    fn pulsar_checksum_excludes_report_id() {
        let q = pulsar_request(0x81);
        assert_eq!(&q[2..5], &[8, 0x81, 1]);
        assert_eq!(&q[63..], &[0x8A, 0]);
    }
}
