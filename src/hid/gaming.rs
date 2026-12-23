//! Bloody E-Signal, Pulsar SONiX, PixArt and DELUX families.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, read_until, special::feature,
};
use std::{
    collections::BTreeMap,
    sync::Mutex,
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
    drain: Option<[u16; 2]>,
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
    if let Some([count, wait]) = drain {
        let mut buf = [0; 1024];
        for _ in 0..count {
            if !matches!(d.read_timeout(&mut buf,wait.into()),Ok(n) if n>0) {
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

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::flow::adapter(vid, pid, "Gaming")
}
fn pulsar_request(register: u8) -> [u8; 65] {
    let mut q = [0; 65];
    let (category, op) = if register == 0x84 { (1, 4) } else { (8, 1) };
    q[2..5].copy_from_slice(&[category, register, op]);
    let sum = u16::from(category) + u16::from(register) + u16::from(op);
    q[63..].copy_from_slice(&sum.to_le_bytes());
    q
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

pub(super) fn poll(api: &HidApi, c: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (c.vendor_id(), c.product_id());
    let (_, _, f) = lengths(c)?;
    let iface = c.interface_number();
    let open = || c.open_device(api).ok();
    match (vid, pid, usage) {
        (0x3710, 0x5402, (0xffff, 1)) if iface == 3 && f == 65 => one_k(&open()?),
        (0x093A, _, (0xFF05, _)) if (9..=128).contains(&f) => pixart(api, c, f),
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
        let cfg = super::super::engine::config("04F3:026F");
        assert!(cfg.flows[0].simulate(&frame).unwrap().1.asleep);
        assert_eq!(cfg.flows[1].simulate(&frame).unwrap().1.percent, 42);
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
