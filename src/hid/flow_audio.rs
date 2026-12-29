//! Metered audio reads and Bluetooth usage estimates.
use super::*;
use crate::hid::discovery::Attachment;
use std::time::Instant;
use std::{collections::BTreeMap, sync::Mutex};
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

fn matches_token(s: &str, token: &str) -> bool {
    s.split(|c: char| !c.is_alphanumeric())
        .any(|v| v.eq_ignore_ascii_case(token))
}

fn audio_active(token: &str) -> Option<bool> {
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
            if !valid
                || !matches_token(&s, token)
                || s.contains("bluetooth")
                || s.contains("hands-free")
            {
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
                thread::sleep(Duration::from_millis(50));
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

#[derive(Default)]
struct Gate {
    flow: Option<Box<Flow>>,
    attachment: Attachment,
    due: Option<Instant>,
    last: Option<(Instant, u16)>,
    peak: u16,
    cached: Option<Device>,
}
static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());

pub(super) fn sync_receivers(api: &HidApi) {
    if let Ok(mut gates) = GATES.lock()
        && !gates.is_empty()
    {
        let present: std::collections::BTreeSet<_> = api
            .device_list()
            .filter(|c| !super::super::blocked(c))
            .map(super::super::identity::cache_key)
            .collect();
        gates.retain(|path, gate| present.contains(path) && gate.attachment.current());
    }
}

impl Gate {
    // A path may survive a receiver swap, and a rule can change its decoder
    // without changing the device key. Keep unrelated edits off this clock.
    fn bind(&mut self, pair: (u16, u16), flow: &Flow, startup: u16, now: Instant) {
        if self.flow.as_deref() == Some(flow) && self.attachment.current() {
            return;
        }
        *self = Self {
            flow: Some(Box::new(flow.clone())),
            attachment: Attachment::capture(pair),
            due: Some(now + Duration::from_secs(startup.into())),
            ..Default::default()
        };
    }

    fn waiting(&mut self, now: Instant) -> bool {
        if self.due.is_some_and(|t| t > now) {
            return true;
        }
        // Once the next read is due, neither an audio deferral nor a failed
        // transaction may re-arm the successful sample's replay window.
        self.cached = None;
        false
    }
    fn observe(&mut self, mv: u16, now: Instant, [ttl, rise, fall]: [u16; 3]) -> bool {
        let charging = if let Some((time, last)) = self.last
            && now.duration_since(time).as_secs() <= ttl.into()
        {
            if self.peak > 0 {
                mv.saturating_add(fall) >= self.peak
            } else {
                mv >= last.saturating_add(rise)
            }
        } else {
            false
        };
        self.peak = if charging { self.peak.max(mv) } else { 0 };
        self.last = Some((now, mv));
        charging
    }
}

pub(super) fn gate(
    info: &DeviceInfo,
    flow: &Flow,
    (token, [startup, busy, success, miss, ttl, rise, fall]): &(String, [u16; 7]),
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    if !crate::hid::access::permitted(info) {
        return None;
    }
    let now = Instant::now();
    let mut gates = GATES.lock().ok()?;
    let pair = (info.vendor_id(), info.product_id());
    let g = gates
        .entry(super::super::identity::cache_key(info))
        .or_default();
    g.bind(pair, flow, *startup, now);
    if g.waiting(now) {
        return g.cached.clone();
    }
    let mut s = shell(flow);
    if audio_active(token) != Some(false) {
        g.due = Some(now + Duration::from_secs((*busy).into()));
        s.detail = "等待音频暂停后读取电量".into();
        s.asleep = true;
        return Some(s);
    }
    if !g.attachment.current() {
        return None;
    }
    let probe = crate::hid::access::Probe::start(info, &engine::key(pair))?;
    let value = read();
    if !g.attachment.current() {
        return None;
    }
    if value.is_some() {
        probe.success();
    }
    g.due = Some(
        Instant::now() + Duration::from_secs(if value.is_some() { *success } else { *miss }.into()),
    );
    let mut s = value?;
    if s.millivolts > 0 {
        s.charging = g.observe(s.millivolts.try_into().ok()?, now, [*ttl, *rise, *fall]);
        if s.charging {
            s.detail = "根据电压上升推测正在充电".into()
        }
    }
    g.cached = Some(Device {
        replayed: true,
        ..s.clone()
    });
    Some(s)
}

#[derive(Default)]
struct Bluetooth {
    matched: bool,
    connected: bool,
    hfp: Option<u8>,
    level: Option<u8>,
}
fn bluetooth(token: &str) -> Option<Bluetooth> {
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
            .is_some_and(|s| matches_token(&s, token));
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

fn shell(flow: &Flow) -> Device {
    Device {
        key: flow.key.clone(),
        name: flow.name.clone(),
        kind: flow.kind.clone(),
        via: super::super::WIRELESS.into(),
        grace_sec: flow.grace.unwrap_or(1800),
        ..Device::default()
    }
}
pub(super) fn estimate(
    flow: &Flow,
    (token, file, period): &(String, String, u16),
) -> Option<Device> {
    static STATE: Mutex<BTreeMap<String, Estimate>> = Mutex::new(BTreeMap::new());
    if !file.chars().all(|v| v.is_ascii_alphanumeric() || v == '-') {
        return None;
    }
    let mut state = STATE.lock().ok()?;
    let path = crate::monitor::data_dir().join(format!("{file}.json"));
    let st = state.entry(file.clone()).or_insert_with(|| {
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    });
    let now = Instant::now();
    if st
        .tick
        .is_some_and(|t| now.duration_since(t).as_secs() < (*period).into())
    {
        return None;
    }
    let bt = bluetooth(token).unwrap_or_default();
    let active = !bt.connected && audio_active(token) == Some(true);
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
    let mut d = shell(flow);
    if let Some(v) = level {
        let v = flow.execute(|_, _, _, test| {
            let r = vec![v.try_into().ok()?];
            test(&r).then_some(r)
        })?;
        d.batteries = v.batteries;
        d.level = format!("~{}%", v.percent);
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

#[cfg(test)]
mod tests {
    use super::*;
    fn test_flow() -> Flow {
        serde_json::from_value(serde_json::json!({
            "key": "test:audio", "kind": "headset", "name": "Test headset",
            "audioGate": ["Test", [15, 30, 900, 300, 7200, 30, 15]],
            "steps": [{"op": "output", "request": [6, 1], "min": 2}],
            "fields": [{"from": [0, 1]}]
        }))
        .unwrap()
    }

    #[test]
    fn replacing_the_decoder_under_the_same_key_restarts_only_the_startup_delay() {
        let now = Instant::now();
        let pair = (1, 2);
        let mut flow = test_flow();
        let mut gate = Gate::default();
        gate.bind(pair, &flow, 15, now);
        let received = now + Duration::from_secs(15);
        assert!(!gate.waiting(received));
        gate.cached = Some(Device {
            percent: 54,
            replayed: true,
            ..Default::default()
        });
        gate.due = Some(received + Duration::from_secs(900));
        gate.observe(3800, received, [7200, 30, 15]);
        gate.observe(3840, received, [7200, 30, 15]);
        assert_eq!(gate.peak, 3840);

        flow.fields[0].mask = 127;
        gate.bind(pair, &flow, 15, received);
        assert!(gate.cached.is_none() && gate.last.is_none());
        assert_eq!(gate.peak, 0);
        assert!(gate.waiting(received + Duration::from_secs(14)));
        assert!(!gate.waiting(received + Duration::from_secs(15)));
        assert!(!gate.observe(3900, received + Duration::from_secs(15), [7200, 30, 15]));
    }

    #[test]
    fn reloading_an_unchanged_audio_flow_preserves_all_deadlines() {
        let now = Instant::now();
        let mut gate = Gate::default();
        let flow = test_flow();
        gate.bind((1, 2), &flow, 15, now);
        for seconds in [15, 30, 300, 900] {
            let due = now + Duration::from_secs(seconds);
            gate.due = Some(due);
            if seconds == 900 {
                gate.cached = Some(Device {
                    percent: 54,
                    replayed: true,
                    ..Default::default()
                });
            }
            // The library may have been recreated by an unrelated edit.
            gate.bind((1, 2), &test_flow(), 15, due - Duration::from_secs(1));
            assert_eq!(gate.due, Some(due));
            assert_eq!(gate.cached.is_some(), seconds == 900);
            assert!(!gate.waiting(due));
        }
    }

    #[test]
    fn audio_deferral_cannot_renew_a_previous_reading() {
        let now = Instant::now();
        let due = now + Duration::from_secs(900);
        let mut gate = Gate {
            due: Some(due),
            cached: Some(Device {
                percent: 53,
                replayed: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(gate.waiting(now));
        assert!(gate.cached.as_ref().unwrap().replayed);
        assert!(!gate.waiting(due));
        gate.due = Some(due + Duration::from_secs(30));
        assert!(gate.waiting(due));
        assert!(gate.cached.is_none());
    }
    #[test]
    fn bridge_voltage_and_interpolation() {
        let cfg = engine::config("046D:0ADF");
        let f = &cfg.flows[0];
        let mut frames = vec![vec![]; 6];
        frames.push(vec![0, 7, 0, 6, 130, 0, 210, 15]);
        assert_eq!(f.decode_samples(&frames).unwrap().percent, 85);
        assert_eq!(
            super::super::super::special::interpolate(3825, &f.fields[0].curve),
            59
        );
        assert!(matches_token("Logitech G435 (USB)", "G435"));
        assert!(!matches_token("AG435x", "G435"));
    }
    #[test]
    fn charging_and_estimation_gates() {
        let t = Instant::now();
        let mut g = Gate::default();
        assert!(!g.observe(3800, t, [7200, 30, 15]));
        assert!(g.observe(3830, t, [7200, 30, 15]));
        assert!(g.observe(3815, t, [7200, 30, 15]));
        assert!(!g.observe(3814, t, [7200, 30, 15]));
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
