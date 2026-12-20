//! Three unrelated G435 transports. The older Realtek bridge can mute
//! playback briefly. It is opt-in, metered, throttled and always closed.
//! Jieli carries no HID battery data and uses Bluetooth calibration instead.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::Ordering},
};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::Audio::{
        AudioSessionStateActive, DEVICE_STATE_ACTIVE, Endpoints::IAudioMeterInformation,
        IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eAll,
    },
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, STGM_READ,
        StructuredStorage::{PropVariantClear, PropVariantToString},
    },
};

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!((vid, pid), (0x046d, 0x0acb | 0x0adf) | (0x4c4a, 0x4155))
}

fn is_g435(s: &str) -> bool {
    s.split(|c: char| !c.is_alphanumeric())
        .any(|v| v.eq_ignore_ascii_case("G435"))
}

fn audio_active() -> Option<bool> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: exactly one successful initialization on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
    // SAFETY: all COM objects are used on, and dropped before leaving, this
    // apartment. Only read endpoint names, session states and peak meters.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _com = Com;
        let devs: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let list = devs.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE).ok()?;
        let mut meters = Vec::new();
        for i in 0..list.GetCount().ok()? {
            let Ok(dev) = list.Item(i) else {
                continue;
            };
            let Ok(mut name) = dev
                .OpenPropertyStore(STGM_READ)
                .and_then(|props| props.GetValue(&PKEY_Device_FriendlyName))
            else {
                continue;
            };
            let mut b = [0; 512];
            let valid = PropVariantToString(&name, &mut b).is_ok();
            let _ = PropVariantClear(&mut name);
            let s = String::from_utf16_lossy(&b).to_ascii_lowercase();
            if !valid || !is_g435(&s) || s.contains("bluetooth") || s.contains("hands-free") {
                continue;
            }
            if let Ok(m) = dev.Activate::<IAudioMeterInformation>(CLSCTX_INPROC_SERVER, None) {
                meters.push(m);
            }
            if let Ok(sessions) = dev
                .Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None)
                .and_then(|m| m.GetSessionEnumerator())
            {
                for idx in 0..sessions.GetCount().unwrap_or(0) {
                    if sessions.GetSession(idx).and_then(|s| s.GetState())
                        == Ok(AudioSessionStateActive)
                    {
                        return Some(true);
                    }
                }
            }
        }
        if meters.is_empty() {
            return None;
        }
        for i in 0..5 {
            if i > 0 {
                wait(50);
            }
            for m in &meters {
                if m.GetPeakValue().ok()? > 0.0001 {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

fn percent(mv: u16) -> i32 {
    let points = [
        (3400, 0),
        (3500, 5),
        (3550, 10),
        (3600, 15),
        (3650, 25),
        (3700, 35),
        (3750, 45),
        (3800, 55),
        (3850, 62),
        (3900, 70),
        (3950, 75),
        (4000, 80),
        (4050, 85),
        (4100, 90),
        (4150, 95),
        (4200, 100),
    ];
    if mv < 3400 {
        return 0;
    }
    let mv = i32::from(mv);
    for pair in points.windows(2) {
        let ((x, y), (a, b)) = (pair[0], pair[1]);
        if mv <= a {
            return y + ((mv - x) * (b - y) + (a - x) / 2) / (a - x);
        }
    }
    100
}

fn packet(op: u8, body: &[u8]) -> [u8; 65] {
    let mut b = [0; 65];
    b[1] = op;
    b[2] = body.len() as u8;
    b[5..5 + body.len()].copy_from_slice(body);
    let mut crc = 0u16;
    for &v in &b[1..] {
        crc ^= u16::from(v) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    b[3..5].copy_from_slice(&crc.to_le_bytes());
    b
}
fn voltage(r: &[u8], acb: bool) -> Option<u16> {
    r.windows(7).enumerate().find_map(|(i, b)| {
        if b[..3] != [7, 0, 6]
            || b[4] != 0
            || (acb && b[3] & 0x80 == 0)
            || (!acb && (i == 0 || r[i - 1] != 0))
        {
            return None;
        }
        let mv = u16::from_le_bytes([b[5], b[6]]);
        (2500..=if acb { 4600 } else { 4500 })
            .contains(&mv)
            .then_some(mv)
    })
}

struct Session<'a> {
    d: &'a HidDevice,
    acb: bool,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        if self.acb {
            let _ = self.d.write(&[6, 8, 3]);
        } else {
            let _ = self.d.write(&packet(0x85, &[2]));
        }
    }
}

fn adf(d: &HidDevice) -> Option<u16> {
    d.write(&packet(0x84, &[1])).ok()?;
    let _session = Session { d, acb: false };
    wait(50);
    // The PA route is local to this radio session. No pairing, audio
    // parameters or persistent settings are written.
    let setup: &[(u8, &[u8], u64)] = &[
        (0x85, &[1], 50),
        (
            0x80,
            &[
                0x50, 0x41, 6, 1, 13, 0, 0x25, 0x34, 0x12, 0x5a, 0x5a, 1, 0, 0, 0, 0xf0, 0, 0, 0,
            ],
            450,
        ),
        (0x80, &[0x50, 0x41, 14, 2, 1, 0xe0], 120),
        (0x80, &[0x50, 0x41, 14, 3, 2, 0xe1, 1], 120),
        (0x80, &[0x50, 0x41, 14, 4, 1, 0xe0], 120),
    ];
    for &(op, b, ms) in setup {
        d.write(&packet(op, b)).ok()?;
        wait(ms);
    }
    query(
        d,
        &packet(0x80, &[0x50, 0x41, 6, 5, 1, 0, 0x31]),
        250,
        |r| voltage(r, false),
    )
}

fn acb(d: &HidDevice) -> Option<u16> {
    let ack = || read_until(d, 800, |r| matches!(r, [6, 0x5a | 0xfe, ..]).then_some(()));
    let receive = || {
        let mut b = [0; 64];
        b[0] = 6;
        let n = d.get_feature_report(&mut b).ok()?;
        (n >= 2 && b[0] == 6 && b[1] != 255).then_some(b)
    };
    d.write(&[6, 1, 3]).ok()?;
    let _session = Session { d, acb: true };
    ack()?;
    for _ in 0..16 {
        if receive().is_none() {
            break;
        }
    }
    let call = |body: &[u8], parse: fn(&[u8]) -> Option<u16>| {
        let mut b = vec![6, 4, 3, body.len() as u8, 0];
        b.extend_from_slice(body);
        d.write(&b).ok()?;
        ack()?;
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            if let Some(frame) = receive()
                && let Some(v) = parse(&frame)
            {
                return Some(v);
            }
            wait(30);
        }
        None
    };
    // The receiver must complete an online check before a voltage query.
    let online = call(&[0x50, 0x41, 14, 1, 1, 0xe3], |r| {
        r.windows(4)
            .find(|b| b[..3] == [2, 0, 0xe3])
            .map(|b| b[3].into())
    })?;
    if online == 0 {
        return Some(0);
    }
    let read = |seq| call(&[0x50, 0x41, 6, seq, 1, 0, 0x31], |r| voltage(r, true));
    read(2).or_else(|| {
        call(&[0x50, 0x41, 14, 3, 2, 0xe1, 1], |_| Some(0))?;
        read(4)
    })
}

#[derive(Default)]
struct Gate {
    due: Option<Instant>,
    last: Option<(Instant, u16)>,
    peak: u16,
    cached: Option<Device>,
}

impl Gate {
    fn observe(&mut self, mv: u16, now: Instant) -> bool {
        let charging = if let Some((time, last)) = self.last
            && now.duration_since(time).as_secs() <= 7200
        {
            if self.peak > 0 {
                mv + 15 >= self.peak
            } else {
                mv >= last + 30
            }
        } else {
            false
        };
        self.peak = if charging { self.peak.max(mv) } else { 0 };
        self.last = Some((now, mv));
        charging
    }
}

fn old(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());
    if !super::super::safety::EXPERIMENTAL.load(Ordering::Acquire) {
        return None;
    }
    let now = Instant::now();
    let mut gates = GATES.lock().ok()?;
    let g = gates
        .entry(opaque(info.path().to_bytes()))
        .or_insert_with(|| Gate {
            due: Some(now + Duration::from_secs(15)),
            ..Default::default()
        });
    if g.due.is_some_and(|t| t > now) {
        return g.cached.clone();
    }
    let mut s = headset("g435:0acb", "Logitech G435", 1800);
    if audio_active() != Some(false) {
        g.due = Some(now + Duration::from_secs(30));
        s.detail = "等待音频暂停后读取电量".into();
        s.asleep = true;
        return g.cached.clone().or(Some(s));
    }
    let value = info.open_device(api).ok().and_then(|d| acb(&d));
    g.due = Some(Instant::now() + Duration::from_secs(if value.is_some() { 900 } else { 300 }));
    match value {
        Some(0) => s.connected = false,
        Some(mv) => {
            s.millivolts = mv.into();
            s.percent = percent(mv);
            s.charging = g.observe(mv, now);
            if s.charging {
                s.detail = "根据电压上升推测正在充电".into();
            }
        }
        None => return g.cached.clone(),
    }
    g.cached = Some(s.clone());
    Some(s)
}

#[derive(Default)]
struct Bluetooth {
    matched: bool,
    connected: bool,
    hfp: Option<u8>,
    level: Option<u8>,
}
fn bluetooth() -> Option<Bluetooth> {
    use crate::windows_devices::pnp::Devices;
    use windows_sys::{
        Win32::{Devices::Properties::*, Foundation::DEVPROPKEY},
        core::GUID,
    };
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    const ONLINE: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
        pid: 15,
    };
    let mut groups = BTreeMap::<String, Bluetooth>::new();
    for node in Devices::present(None)?.nodes() {
        let Some(instance) = node.instance() else {
            continue;
        };
        let id = instance.to_ascii_uppercase();
        if !id.starts_with("BTHENUM\\") {
            continue;
        }
        let b = groups.entry(node.container(&id)).or_default();
        b.matched |= node
            .string(DEVPKEY_Device_FriendlyName)
            .is_some_and(|s| is_g435(&s));
        if id.starts_with("BTHENUM\\DEV_") {
            b.connected = node
                .value::<1>(ONLINE, DEVPROP_TYPE_BOOLEAN)
                .is_some_and(|v| v[0] != 0);
        }
        if let Some([p @ 0..=100]) = node.value::<1>(BATTERY, DEVPROP_TYPE_BYTE) {
            if id.contains("{0000111E-") {
                b.hfp = Some(p);
            } else {
                b.level = Some(p);
            }
        }
    }
    groups
        .into_values()
        .filter(|v| v.matched)
        .max_by_key(|v| (v.connected, v.hfp.is_some(), v.level.is_some()))
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Estimate {
    real: Option<u8>,
    usage: u64,
    rate: u64,
    #[serde(skip)]
    tick: Option<Instant>,
}

impl Estimate {
    fn update(&mut self, value: Option<u8>, in_use: bool, now: Instant) -> Option<i32> {
        if let Some(p) = value.filter(|n| *n <= 100 && self.real != Some(*n)) {
            if let Some(last) = self.real.filter(|last| *last > p && *last <= 100)
                && self.usage >= 1800
            {
                let rate = (u64::from(last - p) * 3_600_000 / self.usage).clamp(1000, 50000);
                self.rate = if self.rate == 0 {
                    rate
                } else {
                    (self.rate.min(50000) * 7 + rate * 3) / 10
                };
            }
            self.real = Some(p);
            self.usage = 0;
        }
        if in_use && let Some(t) = self.tick {
            self.usage = self
                .usage
                .saturating_add(now.duration_since(t).as_secs().min(300));
        }
        self.tick = Some(now);
        let real = self.real.filter(|v| *v <= 100)?;
        if self.rate == 0 {
            return Some(real.into());
        }
        let loss = self.usage.saturating_mul(self.rate.min(50000)) / 3_600_000;
        Some(i32::from(real.saturating_sub(loss.min(100) as u8).max(1)))
    }
}

fn jieli() -> Option<Device> {
    static STATE: Mutex<Option<Estimate>> = Mutex::new(None);
    let mut state = STATE.lock().ok()?;
    let path = crate::monitor::data_dir().join("g435-estimate.json");
    let st = state.get_or_insert_with(|| {
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    });
    let now = Instant::now();
    if st.tick.is_some_and(|t| now.duration_since(t).as_secs() < 2) {
        return None;
    }
    let bt = bluetooth().unwrap_or_default();
    let active = !bt.connected && audio_active() == Some(true);
    let prev = (st.real, st.usage);
    let level = st.update(bt.hfp.or(bt.level), active, now);
    if (st.real, st.usage) != prev
        && let Ok(data) = serde_json::to_vec(&st)
    {
        let _ = std::fs::create_dir_all(crate::monitor::data_dir());
        let _ = std::fs::write(path, data);
    }
    if !active {
        return None;
    }
    let mut d = headset("g435:jieli", "Logitech G435", 1800);
    if let Some(v) = level {
        d.level = format!("~{v}%");
        d.detail = if st.rate == 0 {
            "上次蓝牙读数"
        } else {
            "根据蓝牙读数和音频使用时长估算"
        }
        .into();
    } else {
        d.detail = "请先通过蓝牙连接一次耳机以校准估算".into();
    }
    Some(d)
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    usage: (u16, u16),
    (i, o, f): (u16, u16, u16),
) -> Option<Device> {
    match (info.product_id(), usage) {
        (0x0adf, (0xff00, 1)) if i == 65 && o == 65 => {
            let mv = adf(&info.open_device(api).ok()?)?;
            let mut d = headset("g435:0adf", "Logitech G435", 1800);
            d.millivolts = mv.into();
            d.percent = percent(mv);
            Some(d)
        }
        (0x0acb, (0xffc0, 1)) if i >= 2 && o >= 64 && f == 64 => old(api, info),
        (0x4155, _) => jieli(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_voltage_and_interpolation() {
        let mut b = [0, 7, 0, 6, 0x82, 0, 0xd2, 0x0f];
        assert_eq!(voltage(&b, true), Some(4050));
        assert_eq!(voltage(&b, false), Some(4050));
        b[4] = 2;
        assert_eq!(voltage(&b, true), None);
        assert_eq!(percent(4050), 85);
        assert_eq!(percent(3825), 59);
        assert!(is_g435("Logitech G435 (USB)"));
        assert!(!is_g435("AG435x"));
    }
    #[test]
    fn charging_and_estimation_gates() {
        let t = Instant::now();
        let mut g = Gate::default();
        assert!(!g.observe(3800, t));
        assert!(g.observe(3830, t));
        assert!(g.observe(3815, t));
        assert!(!g.observe(3814, t));
        let mut est = Estimate::default();
        est.update(Some(75), false, t);
        est.update(None, true, t + Duration::from_secs(1800));
        assert_eq!(est.usage, 300);
        est.usage = 3600;
        est.update(Some(65), false, t + Duration::from_secs(3600));
        assert_eq!(est.rate, 10000);
        est.usage = 7200;
        assert_eq!(
            est.update(None, false, t + Duration::from_secs(10800)),
            Some(45)
        );
    }
}
