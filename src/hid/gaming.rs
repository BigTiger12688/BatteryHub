//! Bloody E-Signal, Pulsar SONiX, PixArt and DELUX families.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, product, query, read_until,
    special::{feature, sibling},
};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    sync::atomic::{AtomicU8, Ordering},
    thread,
    time::{Duration, Instant},
};

// B4 and Rainy75 may miss immediate replies if the interrupt handle is
// recreated on every read. Drop it on a failed transaction or unplug.
static HANDLES: Mutex<BTreeMap<String, HidDevice>> = Mutex::new(BTreeMap::new());

pub(super) fn sync_handles(api: &HidApi) {
    super::boards::sync(api);
    if let Ok(mut handles) = HANDLES.lock() {
        handles.retain(|key, _| {
            api.device_list()
                .any(|i| !super::blocked(i) && super::opaque(i.path().to_bytes()) == *key)
        });
    }
}

pub(super) fn pooled<T>(
    api: &HidApi,
    info: &DeviceInfo,
    call: impl FnOnce(&HidDevice, bool) -> Option<T>,
) -> Option<T> {
    let key = super::opaque(info.path().to_bytes());
    let mut handles = HANDLES.lock().ok()?;
    let fresh = !handles.contains_key(&key);
    if fresh {
        handles.insert(key.clone(), info.open_device(api).ok()?);
    }
    let d = handles.get(&key)?;
    // Discard any stale responses queued before this transaction.
    if info.vendor_id() == 0x3710 {
        let mut buf = [0; 1024];
        for _ in 0..32 {
            if !matches!(d.read_timeout(&mut buf,1),Ok(n) if n>0) {
                break;
            }
        }
    }
    let result = call(d, fresh);
    if result.is_none() {
        handles.remove(&key);
    }
    result
}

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
    let (category, op) = if register == 0x84 { (1, 4) } else { (8, 1) };
    q[2..5].copy_from_slice(&[category, register, op]);
    let sum = u16::from(category) + u16::from(register) + u16::from(op);
    q[63..].copy_from_slice(&sum.to_le_bytes());
    q
}
fn pulsar(d: &HidDevice, size: usize) -> Option<Option<u8>> {
    let req = pulsar_request(0x81);
    let mut offline = false;
    for _ in 0..3 {
        d.send_feature_report(&req).ok()?;
        for _ in 0..6 {
            thread::sleep(Duration::from_millis(50));
            let mut r = vec![0; size];
            if d.get_feature_report(&mut r).ok()? < 65 || r[2..5] != req[2..5] {
                continue;
            }
            if r[1] == 1 && r[7] <= 100 {
                return Some(Some(r[7]));
            }
            offline |= r[1] == 5;
        }
    }
    offline.then_some(None)
}

fn paired(r: &[u8]) -> Option<&'static str> {
    match r.get(7..11)? {
        [0x10, 0x37, 1, 0x34] => Some("Pulsar Xlite v4"),
        [0x10, 0x37, 9, 0x34] => Some("Pulsar X3"),
        _ => None,
    }
}

// The 1K bridge has one in-flight feature transaction. Never overwrite a
// busy request; only resend when older data persists and time permits.
fn one_k(d: &HidDevice) -> Option<Device> {
    let deadline = Instant::now() + Duration::from_millis(1000);
    let mut previous: Option<[u8; 65]> = None;
    let receive = || {
        let mut r = [0; 65];
        (d.get_feature_report(&mut r).ok()? == 65).then_some(r)
    };
    let mut get = |reg| {
        let req = pulsar_request(reg);
        let last = previous.replace(req);
        if last.is_none() {
            while receive()?[1] == 2 {
                if Instant::now() >= deadline {
                    return None;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        d.send_feature_report(&req).ok()?;
        let (mut stale, mut retries, mut shown) = (0, 0, false);
        while Instant::now() < deadline {
            let r = receive()?;
            if r[2..5] == req[2..5] {
                if matches!(r[1], 1 | 5) {
                    return Some(r);
                }
                shown = true;
                stale = 0;
            } else if r[1] == 1 && (shown || last.is_some_and(|p| r[2..5] == p[2..5])) {
                stale += 1;
                if stale >= 5
                    && retries < 2
                    && Instant::now() + Duration::from_millis(350) < deadline
                {
                    d.send_feature_report(&req).ok()?;
                    stale = 0;
                    retries += 1;
                }
            } else {
                stale = 0;
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    };
    let mut s = Device {
        key: "pulsar:5402".into(),
        name: "Pulsar wireless mouse".into(),
        kind: "mouse".into(),
        via: super::WIRELESS.into(),
        grace_sec: 1800,
        ..Device::default()
    };
    let Some(b) = get(0x81) else {
        s.asleep = true;
        return Some(s);
    };
    if b[1] == 5 {
        s.asleep = true;
    } else if (1..=100).contains(&b[7]) {
        s.percent = b[7].into();
        s.charging = get(0x83).is_some_and(|r| r[1] == 1 && r[7] == 1);
    } else {
        s.connected = false;
    }
    if let Some(name) = get(0x84).filter(|r| r[1] == 1).and_then(|r| paired(&r)) {
        s.name = name.into();
    }
    Some(s)
}

fn elan(r: &[u8], cable: bool, solakaka: bool, name: &str) -> Option<Device> {
    let mut s = Device {
        key: "elan:026f".into(),
        name: name.into(),
        kind: "mouse".into(),
        via: if cable { super::CABLE } else { super::WIRELESS }.into(),
        grace_sec: 1800,
        ..Device::default()
    };
    match r {
        [4, active @ 0..=1, 1, 1, p @ 0..=100, ch @ 0..=1, ..] if solakaka && r.len() >= 12 => {
            if *active == 0 {
                s.asleep = true;
            } else {
                s.percent = (*p).into();
                s.charging = *ch != 0;
            }
        }
        [4, a, b, c, p @ 0..=100, ..] if !cable && a | b | c != 0 => s.percent = (*p).into(),
        _ => return None,
    }
    Some(s)
}

fn pixart_push(r: &[u8], layout: &mut Option<bool>) -> Option<Reading> {
    let [9, a, b, c, d, e, f, g, ..] = r else {
        return None;
    };
    if a | b | c | d | e | f | g == 0 {
        return None;
    }
    let old = *a <= 1 && *b <= 100 && *c <= 5 && *d <= 6 && *f == 0 && *g == 0;
    let packed = a & 127 <= 100 && b & 15 <= 6 && b >> 4 <= 5 && c & 63 <= 30;
    if packed != old {
        *layout = Some(old);
    }
    if old && layout.unwrap_or(true) {
        return Reading::new(*b, *a == 1);
    }
    if !packed {
        return None;
    }
    Reading::new(a & 127, a & 128 != 0)
}

fn pixart(api: &HidApi, c: &DeviceInfo, f: u16) -> Option<Device> {
    let cable = c.product_id() == 0x622C;
    let d = c.open_device(api).ok()?;
    let query = |command| {
        d.send_feature_report(&[9, command]).ok()?;
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(50));
            let mut r = vec![0; usize::from(f)];
            r[0] = 9;
            let n = d.get_feature_report(&mut r).ok()?;
            if n >= 5 && r[0] == 9 && r[1] == command {
                return Some(r);
            }
        }
        None
    };
    let info = query(0x8F)?;
    let wraith = matches!(info[3], 18 | 20);
    let name = match info[3] {
        18 => "Wraith W1",
        20 => "Wraith W1 Freestyle",
        _ => "Incott mouse",
    };
    let key = format!("pixart:{name}");
    let mut readers = Vec::new();
    for i in api.device_list().filter(|i| {
        i.vendor_id() == 0x093A
            && i.product_id() == c.product_id()
            && i.usage_page() == 0xFF05
            && !super::blocked(i)
            && lengths(i).is_some_and(|(n, _, _)| n >= 2)
    }) {
        if wraith {
            if let Ok(rx) = i.open_device(api) {
                readers.push(rx);
            }
        } else {
            let mut layout = None;
            let id = key.clone();
            if let Some(live) = super::events::sample(
                api,
                i,
                if cable || info[4] == 2 { 1000 } else { 100 },
                move |r| {
                    Some(pixart_push(r, &mut layout)?.device(id.clone(), name, "mouse", cable))
                },
            ) {
                return Some(live);
            }
        }
    }
    if wraith && !readers.is_empty() {
        // Only the read descriptor command is needed to trigger W1 reports.
        thread::sleep(Duration::from_millis(200));
        for attempt in 0..5 {
            let buttons: &[u8] = if attempt == 0 { &[0, 1, 2, 4, 3] } else { &[0] };
            for &button in buttons {
                feature(&d, usize::from(f), &[9, 0x86, button], 150);
            }
            let deadline =
                Instant::now() + Duration::from_millis(if attempt == 0 { 400 } else { 550 });
            while Instant::now() < deadline {
                for reader in &readers {
                    if let Some(v) = read_until(reader, 50, |r| match r {
                        [9, p, ..] => Reading::new(p & 127, p & 128 != 0),
                        _ => None,
                    }) {
                        let mut out = v.device(key, name, "mouse", cable);
                        if !cable && !v.charging && v.percent == 0 {
                            out.percent = -1;
                            out.connected = false;
                        }
                        return Some(out);
                    }
                }
            }
        }
    }
    if wraith || (!cable && info[2] == 1 && info[4] == 2) {
        // Incott 8K answers 89 with a stale receiver value.
        return Some(Device {
            key,
            name: name.into(),
            kind: "mouse".into(),
            via: if cable { super::CABLE } else { super::WIRELESS }.into(),
            asleep: true,
            grace_sec: 1800,
            ..Device::default()
        });
    }
    if !cable && info[2] != 1 {
        return None;
    }
    let r = query(0x89)?;
    if r[2] | r[3] == 0 {
        return None;
    }
    let mut out = Reading::new(r[2] & 127, r[2] & 128 != 0)?.device(key, name, "mouse", cable);
    if !cable && !out.charging && out.percent == 0 {
        out.percent = -1;
        out.connected = false;
    }
    Some(out)
}

fn delux(d: &HidDevice, len: u16, cable: bool) -> Option<Reading> {
    static SEQUENCE: AtomicU8 = AtomicU8::new(1);
    for attempt in 0..2 {
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let r = feature(d, usize::from(len), &[12, 1, 32, 0, seq], 20)?;
        if r.len() < 20 || r[2] != 32 || (!cable && r[6] == 0 && attempt == 0) {
            continue;
        }
        if r[18] > 100 || r[19] > 2 {
            return None;
        }
        if r[19] == 2 {
            return Reading::new(100, false).map(Reading::completed);
        }
        if r[18] > 0 {
            let mut value = Reading::new(r[18], r[19] == 1)?;
            value.full = Some(false);
            return Some(value);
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
            let value = pooled(api, c, |d, _| {
                query(d, &[0, 0xB4], 1000, |r| match r {
                    [0xB4, p, _, _, _, 0x40, ch @ 0..=1, ..] => Reading::new(*p, *ch == 1),
                    _ => None,
                })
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
        (0x3710, 0x5402, (0xffff, 1)) if iface == 3 && f == 65 => one_k(&open()?),
        (0x3710, 0x3402 | 0x3406 | 0x5403 | 0x5404, _)
            if (65..=1024).contains(&f)
                && (pid != 0x5404
                    || (iface == 3 && i == 65 && o == 65 && usage == (0xffff, 1))) =>
        {
            let model = match pid {
                0x3402 => "Pulsar X2 V3",
                0x3406 => "Pulsar X2 V3 eS",
                0x5404 => "Pulsar Feinmann FO1",
                _ => &name,
            };
            let pct = pulsar(&open()?, f.into())?;
            Some(Device {
                key: format!("pulsar:{pid:04X}"),
                name: model.into(),
                kind: "mouse".into(),
                via: if cable { super::CABLE } else { super::WIRELESS }.into(),
                percent: pct.filter(|n| cable || *n > 0).map_or(-1, i32::from),
                charging: cable,
                connected: cable || pct.is_some_and(|p| p > 0),
                grace_sec: 1800,
                ..Device::default()
            })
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
            let solakaka = usage.1 == 0 && !name.to_lowercase().contains("x23");
            if cable && !solakaka {
                return None;
            }
            let name = if name == "Wireless mouse" {
                if solakaka {
                    "Solakaka SM809 Pro"
                } else {
                    "EWEADN X23 Pro"
                }
                .to_owned()
            } else {
                name
            };
            super::events::sample(api, c, if solakaka { 5000 } else { 6000 }, move |r| {
                elan(r, cable, solakaka, &name)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_and_elan_sentinels() {
        let mut r = pulsar_request(0x84);
        assert_eq!(&r[2..5], &[1, 0x84, 4]);
        r[7..11].copy_from_slice(&[0x10, 0x37, 9, 0x34]);
        assert_eq!(paired(&r), Some("Pulsar X3"));
        let frame = [4, 0, 1, 1, 42, 1, 0, 0, 0, 0, 0, 0];
        assert!(elan(&frame, false, true, "SM809").unwrap().asleep);
        assert_eq!(elan(&frame, false, false, "X23").unwrap().percent, 42);
    }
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
            pixart_push(&[9, 0xA8, 3, 1, 0, 0, 0, 0], &mut None),
            Reading::new(40, true)
        );
        assert_eq!(
            pixart_push(&[9, 1, 62, 3, 5, 0, 0, 0], &mut None),
            Reading::new(62, true)
        );
        assert_eq!(pixart_push(&[9, 0, 0, 0, 0, 0, 0, 0], &mut None), None);
        let mut layout = None;
        pixart_push(&[9, 42, 3, 1, 0, 1, 0, 0], &mut layout);
        assert_eq!(
            pixart_push(&[9, 1, 3, 1, 0, 0, 0, 0], &mut layout),
            Reading::new(1, false)
        );
    }
    #[test]
    fn pulsar_checksum_excludes_report_id() {
        let q = pulsar_request(0x81);
        assert_eq!(&q[2..5], &[8, 0x81, 1]);
        assert_eq!(&q[63..], &[0x8A, 0]);
    }
}
