//! Grant-bound snapshots. Resolve indexes against the same descriptor list on
//! every operation. The private device path never leaves this module.
use super::*;
use std::sync::Arc;
mod transport;
mod wire;

pub(crate) const USB_MAX_MS: u32 = 60_000;
pub(crate) struct UsbProgress {
    pub(crate) finish: AtomicBool,
    started: Instant,
    adaptive: bool,
    counts: std::sync::Mutex<(u64, u64, u64)>,
}
impl UsbProgress {
    pub(crate) fn new(adaptive: bool) -> Self {
        Self {
            finish: AtomicBool::new(false),
            started: Instant::now(),
            adaptive,
            counts: Default::default(),
        }
    }
    pub(crate) fn view(&self) -> Value {
        let (incoming, outgoing, pairs) = self.counts.lock().map(|v| *v).unwrap_or_default();
        json!({"elapsedMs":self.started.elapsed().as_millis(),"incoming":incoming,"outgoing":outgoing,"pairs":pairs})
    }
    fn update(&self, events: Vec<Value>) -> bool {
        let full = events.len() >= 128;
        let mut sends = events.iter().filter(|e| e["incoming"] == false);
        let multiple = sends.next().is_some_and(|first| {
            sends.any(|e| e["kind"] != first["kind"] || e["hex"] != first["hex"])
        });
        let last_is_reply = events.last().is_some_and(|e| e["incoming"] == true);
        let stats = crate::assist::usb_analysis::analyze(&[json!({"seq":1,"events":events})]);
        if let Ok(mut value) = self.counts.lock() {
            *value = (
                stats["incoming"].as_u64().unwrap_or(0),
                stats["outgoing"].as_u64().unwrap_or(0),
                stats["pairs"].as_u64().unwrap_or(0),
            );
        }
        // A chatty single step must not end a multi-query observation before
        // the rest of the cycle arrives. Keep the existing time and size caps.
        if multiple && !full {
            let candidates = stats["cycles"].as_array().unwrap();
            let widest = candidates
                .iter()
                .filter_map(|c| c["requests"].as_array().map(Vec::len))
                .max();
            return self.adaptive
                && last_is_reply
                && self.started.elapsed() >= Duration::from_secs(8)
                && candidates.iter().any(|c| {
                    c["requests"].as_array().map(Vec::len) == widest
                        && c["repeats"].as_u64().is_some_and(|n| n >= 3)
                });
        }
        full || (self.adaptive
            && self.started.elapsed() >= Duration::from_secs(8)
            && stats["groups"].as_array().is_some_and(|groups| {
                groups.iter().any(|g| {
                    g["count"].as_u64().is_some_and(|n| n >= 3)
                        && (g["request"].is_array() || stats["outgoing"] == 0)
                })
            }))
    }
}

const NO_SNAPSHOT: &str =
    "本次没有读到所选报告。可重试或用 usbCapture 观察厂商通信，无需重新授权。";
const STALE: &str = "设备接口已变化或存在同型号设备，请重新选择。";

#[derive(Clone)]
pub(crate) struct CaptureBinding {
    pair: Product,
    collection: (u16, u16),
    path: Vec<u8>,
    release: u16,
    target: Value,
    selected: Vec<usize>,
}

fn inventory(api: &HidApi, target: &Value) -> Result<Inventory> {
    let pair = super::target(target)?;
    let inv = Inventory::find(api, pair)?;
    inv.require_available()?;
    let current = inv.inspect(pair);
    if current["name"] != target["name"] || current["reports"] != target["reports"] {
        return Err(STALE.into());
    }
    Ok(inv)
}

fn channel(api: &HidApi, pair: Product, collection: (u16, u16)) -> Result<&DeviceInfo> {
    let mut all = candidates(api)
        .into_iter()
        .filter(|c| identity(c) == (pair.0, pair.1, collection.0, collection.1));
    let info = all.next().ok_or(STALE)?;
    if all.next().is_some() || blocked(info) {
        return Err(STALE.into());
    }
    Ok(info)
}

fn check_siblings(
    api: &HidApi,
    pair: Product,
    info: &DeviceInfo,
    permits: &[wire::Permit],
) -> Result<()> {
    for other in api.device_list().filter(|c| {
        same(c, pair) && c.interface_number() == info.interface_number() && c.path() != info.path()
    }) {
        let sibling = Descriptor::open(other).ok_or(STALE)?;
        for (kind, ty, len) in [
            ("input", HidP_Input, sibling.caps.InputReportByteLength),
            (
                "feature",
                HidP_Feature,
                sibling.caps.FeatureReportByteLength,
            ),
            ("output", HidP_Output, sibling.caps.OutputReportByteLength),
        ] {
            if len == 0 {
                continue;
            }
            let fields = sibling.fields(ty).ok_or(STALE)?;
            if permits.iter().filter(|p| p.kind == kind).any(|p| {
                fields
                    .values
                    .iter()
                    .any(|c| c.ReportID == 0 || p.id == 0 || c.ReportID == p.id)
                    || fields
                        .buttons
                        .iter()
                        .any(|c| c.ReportID == 0 || p.id == 0 || c.ReportID == p.id)
            }) {
                return Err("同一 USB 接口有多个无法区分的报告，请使用普通采样。".into());
            }
        }
    }
    Ok(())
}
/// Recheck descriptor permissions and the physical path before sending and after capture.
#[derive(PartialEq, Eq)]
struct DetailScope {
    path: Vec<u8>,
    release: u16,
    interface: u8,
    permits: Vec<wire::Permit>,
}
fn detail_scopes(api: &HidApi, pair: Product) -> Result<Vec<DetailScope>> {
    let mut scopes = Vec::new();
    for info in api.device_list().filter(|c| {
        same(c, pair)
            && matches!(c.bus_type(), hidapi::BusType::Usb)
            && c.usage_page() >= 0xff00
            && c.usage() != 0
            && !blocked(c)
    }) {
        let interface = match info.interface_number() {
            -1 => u8::MAX,
            n @ 0..=254 => n as u8,
            _ => continue,
        };
        let Some(desc) = Descriptor::open(info) else {
            continue;
        };
        if desc.release != info.release_number() {
            return Err(STALE.into());
        }
        let mut permits = vec![];
        for (kind, ty, length) in [
            ("input", HidP_Input, desc.caps.InputReportByteLength),
            ("output", HidP_Output, desc.caps.OutputReportByteLength),
            ("feature", HidP_Feature, desc.caps.FeatureReportByteLength),
        ] {
            // Manual trace/send uses the actual HID caps. The smaller rule
            // engine limits apply only to its own sampling path below.
            if length >= 2 {
                for id in desc.safe_ids(ty) {
                    permits.push(wire::Permit { kind, id, length })
                }
            }
        }
        if permits.is_empty() || check_siblings(api, pair, info, &permits).is_err() {
            continue;
        }
        scopes.push(DetailScope {
            path: info.path().to_bytes().to_owned(),
            release: desc.release,
            interface,
            permits,
        });
    }
    if scopes.is_empty() {
        return Err("无法唯一确认所选 USB HID 接口。".into());
    }
    scopes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(scopes)
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    interface: u8,
    kind: String,
    id: u8,
    length: u16,
    release: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendOnce {
    endpoint: Endpoint,
    frame: Vec<u8>,
}
fn endpoints(scopes: &[DetailScope]) -> Vec<(usize, Endpoint)> {
    let mut all = vec![];
    for (index, scope) in scopes.iter().enumerate() {
        for permit in &scope.permits {
            if matches!(permit.kind, "output" | "feature") {
                all.push((
                    index,
                    Endpoint {
                        interface: scope.interface,
                        kind: permit.kind.to_owned(),
                        id: permit.id,
                        length: permit.length,
                        release: scope.release,
                    },
                ));
            }
        }
    }
    all
}
fn prepare(scopes: &[DetailScope], send: &SendOnce) -> Result<(usize, Vec<u8>)> {
    let e = &send.endpoint;
    let found = endpoints(scopes)
        .into_iter()
        .filter(|(_, v)| v == e)
        .collect::<Vec<_>>();
    let [(index, _)] = found.as_slice() else {
        return Err(STALE.into());
    };
    let placeholder = usize::from(e.id == 0);
    if send.frame.is_empty()
        || send.frame.len() + placeholder != usize::from(e.length)
        || (e.id != 0 && send.frame.first() != Some(&e.id))
    {
        return Err("USB 采集参数无效。".into());
    }
    // Only Windows requires a placeholder for unnumbered reports. Never
    // change a supplied byte, append padding, or split a user's report.
    let mut bytes = Vec::with_capacity(usize::from(e.length));
    if e.id == 0 {
        bytes.push(0);
    }
    bytes.extend_from_slice(&send.frame);
    Ok((*index, bytes))
}
fn token(pair: Product, scopes: &[DetailScope]) -> String {
    let mut data = vec![];
    for scope in scopes {
        data.extend(&scope.path);
        data.push(0);
        data.extend(scope.release.to_le_bytes());
    }
    format!(
        "{}-{}",
        crate::hid::engine::key(pair),
        crate::hid::opaque(&data)
    )
}
pub fn device_targets() -> Result<Value> {
    let api = HidApi::new().map_err(|_| STALE)?;
    let mut rows = BTreeMap::new();
    for info in api.device_list().filter(|i| {
        matches!(i.bus_type(), hidapi::BusType::Usb) && i.usage_page() >= 0xff00 && !blocked(i)
    }) {
        let pair = (info.vendor_id(), info.product_id());
        rows.entry(pair)
            .or_insert_with(|| crate::hid::product(info, "USB HID"));
    }
    Ok(Value::Array(rows.into_iter().filter_map(|(pair,name)|{
 let scopes=detail_scopes(&api,pair).ok()?;
 Some(json!({"key":token(pair,&scopes),"title":format!("{name} · {}",crate::hid::engine::key(pair))}))
 }).collect()))
}
pub fn resolve_device(key: &str) -> Result<Product> {
    let (id, _) = key.split_once('-').ok_or(STALE)?;
    let (v, p) = id.split_once(':').ok_or(STALE)?;
    let pair = (
        u16::from_str_radix(v, 16).map_err(|_| STALE)?,
        u16::from_str_radix(p, 16).map_err(|_| STALE)?,
    );
    let scopes = detail_scopes(&HidApi::new().map_err(|_| STALE)?, pair)?;
    if token(pair, &scopes) != key {
        return Err(STALE.into());
    }
    Ok(pair)
}
pub fn device_reports(pair: Product) -> Result<Value> {
    let scopes = detail_scopes(&HidApi::new().map_err(|_| STALE)?, pair)?;
    let all = endpoints(&scopes);
    Ok(json!(
        all.iter()
            .filter(|(_, e)| all.iter().filter(|(_, v)| v == e).count() == 1)
            .map(|(_, e)| e)
            .collect::<Vec<_>>()
    ))
}
pub fn device_send(pair: Product, key: &str, data: Value) -> Result<Value> {
    let s: SendOnce = serde_json::from_value(data).map_err(|_| "USB 采集参数无效。")?;
    let api = HidApi::new().map_err(|_| STALE)?;
    let scopes = detail_scopes(&api, pair)?;
    if token(pair, &scopes) != key {
        return Err(STALE.into());
    }
    let (index, bytes) = prepare(&scopes, &s)?;
    let info = api
        .device_list()
        .find(|d| same(d, pair) && d.path().to_bytes() == scopes[index].path)
        .ok_or(STALE)?;
    let d = info.open_device(&api).map_err(|_| STALE)?;
    let failed = "USB 发送失败。";
    if s.endpoint.kind == "output" {
        let n = d.write(&bytes).map_err(|_| failed)?;
        if n != 0 && n != bytes.len() {
            return Err(failed.into());
        }
    } else {
        d.send_feature_report(&bytes).map_err(|_| failed)?;
    }
    // The caller reports the HID data length, excluding Windows' placeholder.
    Ok(json!(bytes.len() - usize::from(s.endpoint.id == 0)))
}
static FINISH: AtomicBool = AtomicBool::new(false);
pub fn finish_detail_capture() {
    FINISH.store(true, Ordering::Release);
}
fn trace_event(interface: u8, p: wire::Packet) -> Value {
    let hex = |bytes: &[u8]| {
        use std::fmt::Write;
        let mut output = String::with_capacity(bytes.len() * 3);
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 {
                output.push(' ');
            }
            write!(output, "{b:02X}").unwrap();
        }
        output
    };
    json!({
        "ms": p.ms, "interface": interface, "kind": p.kind, "incoming": p.incoming,
        "reportId": p.id, "byteLength": p.bytes.len(), "hex": hex(&p.bytes),
        "setup": p.setup.as_ref().map(|s| hex(s))
    })
}

pub fn capture_device(
    pair: Product,
    ms: u32,
    mut live: impl FnMut(Value) -> Result<()>,
) -> Result<Value> {
    if !matches!(ms, 0 | 5000 | 15000 | 30000) {
        return Err("USB 采集参数无效。".into());
    }
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("正在抓取厂商通信，请稍后重试。".into());
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release)
        }
    }
    let _guard = Guard;
    FINISH.store(false, Ordering::Release);
    let api = HidApi::new().map_err(|_| STALE)?;
    let scopes = detail_scopes(&api, pair)?;
    // Keep input collections open between standalone Output writes. Windows
    // may otherwise cancel queued interrupt reads as the last handle closes.
    let _listeners: Vec<_> = api
        .device_list()
        .filter(|i| {
            same(i, pair)
                && scopes.iter().any(|s| {
                    s.path == i.path().to_bytes() && s.permits.iter().any(|p| p.kind == "input")
                })
        })
        .filter_map(|i| i.open_device(&api).ok())
        .collect();
    let mut streams = vec![];
    let mut started = None;
    let mut recent = std::collections::VecDeque::new();
    let mut check = Instant::now();
    transport::stream(
        pair.0,
        pair.1,
        (ms != 0).then_some(ms),
        |buf, address, config| {
            let t = started.get_or_insert_with(Instant::now);
            if streams.is_empty() {
                for scope in &scopes {
                    streams.push((
                        wire::Stream::live(config, scope.interface)?,
                        zeroize::Zeroizing::new(Vec::new()),
                    ));
                }
            }
            let mut events = vec![];
            for ((stream, pending), scope) in streams.iter_mut().zip(&scopes) {
                pending.extend_from_slice(buf);
                if pending.len() < 24 {
                    continue;
                }
                for p in stream.consume(pending, address, &scope.permits, usize::MAX)? {
                    events.push(trace_event(scope.interface, p));
                }
            }
            zeroize::Zeroize::zeroize(buf);
            if check.elapsed() >= Duration::from_secs(1) || !events.is_empty() {
                if detail_scopes(&HidApi::new().map_err(|_| STALE)?, pair)? != scopes {
                    return Err(STALE.into());
                }
                check = Instant::now();
            }
            events.sort_by_key(|p| p["ms"].as_u64());
            for row in &events {
                if recent.len() == 1000 {
                    recent.pop_front();
                }
                recent.push_back(row.clone());
            }
            live(json!({"elapsed":t.elapsed().as_millis() as u64,"packets":events}))?;
            Ok(FINISH.load(Ordering::Acquire))
        },
    )?;
    Ok(json!(recent))
}

#[test]
#[ignore = "Read-only inventory of vendor report metadata on attached USB devices"]
fn attached_sender_inventory() {
    let api = HidApi::new().unwrap();
    for t in device_targets().unwrap().as_array().unwrap() {
        let key = t["key"].as_str().unwrap();
        let pair = resolve_device(key).unwrap();
        let scopes = detail_scopes(&api, pair).unwrap();
        for scope in &scopes {
            for r in &scope.permits {
                println!(
                    "HID {:04X}:{:04X} IF {} {} ID {:02X} Windows {} B",
                    pair.0, pair.1, scope.interface, r.kind, r.id, r.length
                );
            }
        }
        let reports = device_reports(pair).unwrap();
        println!("available {:04X}:{:04X} {}", pair.0, pair.1, reports);
        for row in reports.as_array().unwrap() {
            let endpoint: Endpoint = serde_json::from_value(row.clone()).unwrap();
            let size = usize::from(endpoint.length);
            let id = endpoint.id;
            // Exercise the real encoder but never open a write handle.
            let mut frame = vec![0xaa; size - usize::from(id == 0)];
            if id != 0 {
                frame[0] = id;
            }
            let mut send = SendOnce { endpoint, frame };
            let (_, bytes) = prepare(&scopes, &send).unwrap();
            assert_eq!(bytes.len(), size);
            assert_eq!(&bytes[..2], &[id, 0xaa]);
            assert_eq!(&bytes[usize::from(id == 0)..], send.frame);
            send.frame.pop();
            assert!(prepare(&scopes, &send).is_err());
            send.frame.extend([0, 0]);
            assert!(prepare(&scopes, &send).is_err());
        }
    }
}

#[test]
fn only_unmixed_vendor_arrays_are_data_reports() {
    let field = HIDP_BUTTON_CAPS {
        UsagePage: 0xff90,
        LinkUsagePage: 0xff90,
        ReportID: 0x23,
        ..Default::default()
    };
    let ids = |buttons| {
        ReportCaps {
            values: vec![],
            buttons,
        }
        .ids(true)
    };
    assert_eq!(ids(vec![field]), [0x23]);
    for other in [
        HIDP_BUTTON_CAPS {
            UsagePage: 9,
            ..field
        },
        HIDP_BUTTON_CAPS {
            LinkUsagePage: 1,
            ..field
        },
        HIDP_BUTTON_CAPS {
            BitField: 2,
            ..field
        },
        HIDP_BUTTON_CAPS {
            BitField: 1,
            ..field
        },
        HIDP_BUTTON_CAPS {
            IsRange: true,
            ..field
        },
    ] {
        assert!(ids(vec![other]).is_empty());
        assert!(ids(vec![field, other]).is_empty());
        assert_eq!(
            ids(vec![
                field,
                HIDP_BUTTON_CAPS {
                    ReportID: 3,
                    ..other
                }
            ]),
            [0x23]
        );
    }
    assert!(
        ReportCaps {
            values: vec![HIDP_VALUE_CAPS {
                ReportID: field.ReportID,
                UsagePage: field.UsagePage,
                ..Default::default()
            }],
            buttons: vec![field]
        }
        .ids(true)
        .is_empty()
    );
}

#[test]
fn sends_are_exact_unique_and_descriptor_bound() {
    let scope = || DetailScope {
        interface: 3,
        release: 6,
        path: vec![1],
        permits: vec![
            wire::Permit {
                kind: "output",
                id: 0,
                length: 5,
            },
            wire::Permit {
                kind: "feature",
                id: 5,
                length: 4,
            },
            wire::Permit {
                kind: "input",
                id: 1,
                length: 8,
            },
        ],
    };
    let mut s = SendOnce {
        endpoint: endpoints(&[scope()])[0].1.clone(),
        frame: vec![9, 7, 0, 0],
    };
    assert_eq!(prepare(&[scope()], &s).unwrap().1, [0, 9, 7, 0, 0]);
    assert!(prepare(&[scope(), scope()], &s).is_err());
    let mut numbered = scope();
    numbered.permits[0].id = 0x41;
    numbered.permits[0].length = 64;
    let mut frame = vec![0; 64];
    frame[0] = 0x41;
    let numbered = [numbered];
    let request = SendOnce {
        endpoint: endpoints(&numbered)[0].1.clone(),
        frame,
    };
    assert_eq!(prepare(&numbered, &request).unwrap().1, request.frame);
    let mut large = scope();
    large.permits[0].length = 1025;
    let mut long_send = SendOnce {
        endpoint: endpoints(std::slice::from_ref(&large))[0].1.clone(),
        frame: vec![0xab; 1024],
    };
    let (_, frame) = prepare(std::slice::from_ref(&large), &long_send).unwrap();
    assert_eq!(frame.len(), 1025);
    assert_eq!(&frame[1..], long_send.frame);
    long_send.frame.push(0);
    assert!(prepare(&[large], &long_send).is_err());
    s.endpoint = endpoints(&[scope()])[1].1.clone();
    assert!(prepare(&[scope()], &s).is_err()); // correct size, wrong report ID
    s.frame = vec![5, 9, 7];
    assert!(prepare(&[scope()], &s).is_err()); // no implicit zero padding
    s.frame.push(0);
    assert_eq!(prepare(&[scope()], &s).unwrap().1, [5, 9, 7, 0]);
    s.endpoint.kind = "input".into();
    assert!(prepare(&[scope()], &s).is_err());
    s.endpoint.kind = "feature".into();
    s.endpoint.release += 1;
    assert!(prepare(&[scope()], &s).is_err());
}
#[test]
#[ignore = "Read-only slot and power queries on the selected, awake test receiver"]
fn attached_detail_send() {
    assert_eq!(
        std::env::var("BATTERYHUB_TEST_USB").as_deref(),
        Ok("3434:D030")
    );
    let pair = (0x3434, 0xd030);
    let data = device_reports(pair).unwrap();
    let e = data
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["interface"] == 3 && x["kind"] == "output" && x["length"] == 33 && x["id"] == 0)
        .expect("missing output");
    let report = crate::hid::engine::report(pair, "QMK");
    assert_eq!(report.request, [0, 0xa4]);
    let api = HidApi::new().unwrap();
    let key = token(pair, &detail_scopes(&api, pair).unwrap());
    let listener = api
        .device_list()
        .find(|i| {
            same(i, pair)
                && i.interface_number() == 3
                && i.usage_page() == 0xff60
                && i.usage() == 0x61
        })
        .unwrap()
        .open_device(&api)
        .unwrap();
    let mut hid_power = 0;
    let mut hid_slots = 0;
    let mut queries = 0;
    let start = Instant::now();
    let mut last = Instant::now();
    let mut tick = 0;
    let mut observed = false;
    let mut stopping = false;
    let events = capture_device(pair, 0, |update| {
        tick += 1;
        for _ in 0..8 {
            let mut bytes = [0; 64];
            let n = listener.read_timeout(&mut bytes, 2).map_err(|_| STALE)?;
            if n == 0 {
                break;
            }
            let input = &bytes[..n];
            hid_slots += usize::from(input.first() == Some(&0xb2));
            hid_power += usize::from(report.decode(input).is_some());
        }
        if tick == 1
            || (queries == 0 && (hid_slots > 0 || last.elapsed() >= Duration::from_millis(600)))
            || (queries == 1 && hid_power == 0 && last.elapsed() >= Duration::from_millis(1500))
        {
            let mut frame = [0u8; 32];
            frame[0] = if tick == 1 { 178 } else { 164 };
            device_send(pair, &key, json!({"endpoint":e,"frame":frame}))?;
            if tick != 1 {
                queries += 1;
            }
            last = Instant::now();
        }
        if start.elapsed() >= Duration::from_secs(7) && !stopping {
            finish_detail_capture();
            stopping = true;
        }
        if update["packets"]
            .as_array()
            .is_some_and(|v| v.iter().any(|r| r["incoming"] == true))
        {
            observed = true
        }
        Ok(())
    })
    .unwrap();
    let mut ordered = events.as_array().unwrap().clone();
    ordered.sort_by_key(|r| r["ms"].as_u64());
    let events = &ordered;
    let mut sent = 0;
    let mut decoded = 0;
    let mut slots = 0;
    let mut levels = 0;
    for row in events {
        if row["interface"] != 3 {
            continue;
        }
        let bytes: Vec<_> = row["hex"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .map(|s| u8::from_str_radix(s, 16).unwrap())
            .collect();
        let payload = bytes.as_slice();
        if row["incoming"] == false && payload.starts_with(&[0xa4]) {
            sent += 1
        }
        if row["incoming"] == true {
            slots += usize::from(payload.starts_with(&[178]));
            levels += usize::from(payload.starts_with(&[164]));
        }
        if sent > 0 && row["incoming"] == true && report.decode(payload).is_some() {
            decoded += 1
        }
    }
    eprintln!(
        "HID slots {hid_slots}, HID battery {hid_power}, attempts {queries}, USB slot replies {slots}, battery frames {levels}, outgoing {sent}, matched battery replies {decoded}, inbound {}",
        events.iter().filter(|p| p["incoming"] == true).count()
    );
    assert!(sent >= 1 && slots >= 1 && levels >= 1 && decoded >= 1 && observed && stopping);
}
#[test]
#[ignore = "Requires a connected USB HID device and USBPcap"]
fn attached_detail_capture() {
    let product = std::env::var("BATTERYHUB_TEST_USB").expect("choose VID:PID");
    let (vid, pid) = product.split_once(':').unwrap();
    let pair = (
        u16::from_str_radix(vid, 16).unwrap(),
        u16::from_str_radix(pid, 16).unwrap(),
    );
    eprintln!("USBPcap {} {:04X}:{:04X}", usb_status(), pair.0, pair.1);
    let poll = std::env::var_os("BATTERYHUB_TEST_POLL").map(|_| {
        std::thread::spawn(move || {
            for _ in 0..2 {
                std::thread::sleep(Duration::from_secs(2));
                let found = crate::hid::scan()
                    .iter()
                    .any(|d| d.usb_id == Some(pair) && d.live());
                eprintln!("live battery reading: {found}");
            }
        })
    });
    let rows = capture_device(pair, 15000, |_| Ok(())).unwrap();
    if let Some(worker) = poll {
        worker.join().unwrap()
    }
    let events = rows.as_array().unwrap();
    let inbound = events.iter().filter(|p| p["incoming"] == true).count();
    eprintln!("incoming {inbound}, outgoing {}", events.len() - inbound);
    assert!(rows.as_array().is_some_and(|p| !p.is_empty()));
}

impl CaptureBinding {
    #[cfg(test)]
    pub(crate) fn offline_fixture() -> Self {
        Self {
            pair: (0, 0),
            collection: (0, 0),
            path: vec![],
            release: 0,
            target: Value::Null,
            selected: vec![],
        }
    }

    pub(crate) fn bind(target: Value, selected: Vec<usize>) -> Result<Self> {
        let pair = super::target(&target)?;
        bounded(move |api| {
            let _guard = Sampling::start(pair)?;
            let inv = inventory(api, &target)?;
            let first = inv
                .reports
                .get(*selected.first().ok_or(STALE)?)
                .ok_or(STALE)?;
            let collection = (first.usage_page, first.usage);
            if selected.len() > 8
                || selected.iter().any(|&i| {
                    inv.reports
                        .get(i)
                        .is_none_or(|r| (r.usage_page, r.usage) != collection)
                })
            {
                return Err(STALE.into());
            }
            let info = channel(api, pair, collection)?;
            Ok(Self {
                pair,
                collection,
                path: info.path().to_bytes().to_vec(),
                release: info.release_number(),
                target,
                selected,
            })
        })
    }

    pub(super) fn check_trial(&self, trial: &Trial) -> Result<()> {
        self.check_target(&trial.profile, &trial.path, trial.release)
    }
    pub(super) fn check_target(&self, profile: &Profile, path: &[u8], release: u16) -> Result<()> {
        let l = profile.layout();
        if profile.ids() != self.pair
            || (l.usage_page, l.usage) != self.collection
            || release != self.release
            || path != self.path
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub(crate) fn snapshots(&self, indexes: Vec<usize>, count: usize) -> Result<Vec<Vec<Vec<u8>>>> {
        if !(1..=3).contains(&count)
            || indexes.is_empty()
            || indexes.len() > 8
            || indexes.iter().any(|i| !self.selected.contains(i))
        {
            return Err(STALE.into());
        }
        let grant = self.clone();
        let deadline = Instant::now() + Duration::from_millis(1650);
        bounded(move |api| {
            let _guard = Sampling::start(grant.pair)?;
            // A shared poll owns the pipe only during its transaction. Pause it
            // for this read, without using any of its commands or cached data.
            let _pause = profile_policy::pause(grant.pair)?;
            let inv = inventory(api, &grant.target)?;
            let info = channel(api, grant.pair, grant.collection)?;
            let desc = Descriptor::open(info).ok_or(STALE)?;
            if info.path().to_bytes() != grant.path
                || info.release_number() != grant.release
                || desc.release != grant.release
            {
                return Err(STALE.into());
            }
            let selected = indexes
                .iter()
                .map(|&idx| {
                    let r = inv.reports.get(idx).ok_or(STALE)?;
                    if !desc.safe_ids(r.ty()).contains(&r.report_id) {
                        return Err(STALE.into());
                    }
                    Ok(r)
                })
                .collect::<Result<Vec<_>>>()?;
            let mut result = Vec::with_capacity(count);
            for n in 0..count {
                if n > 0 {
                    std::thread::sleep(Duration::from_millis(80));
                }
                let mut frames = vec![];
                for r in &selected {
                    if Instant::now() >= deadline || blocked(info) {
                        return Err(STALE.into());
                    }
                    let frame = read_passive(
                        api,
                        info,
                        &desc,
                        r.report_id,
                        r.length,
                        r.mode == "input",
                        deadline,
                    )?;
                    frames.push(frame);
                }
                result.push(frames);
            }
            if Instant::now() >= deadline || blocked(info) {
                return Err(STALE.into());
            }
            Ok(result)
        })
    }
}

// Use the same read path for discovery, validation and the saved profile.
// Only a failed Windows read can trigger fallback, never a descriptor or ID mismatch.
pub(in crate::hid::custom) fn read_passive(
    api: &HidApi,
    info: &DeviceInfo,
    desc: &Descriptor,
    id: u8,
    length: u16,
    input: bool,
    deadline: Instant,
) -> Result<Vec<u8>> {
    if let Some(frame) = snapshot(info, desc, id, length, input, deadline)? {
        return Ok(frame);
    }
    input_event(api, info, desc, id, length, deadline)
}

pub(in crate::hid::custom) fn snapshot(
    info: &DeviceInfo,
    desc: &Descriptor,
    id: u8,
    length: u16,
    input: bool,
    deadline: Instant,
) -> Result<Option<Vec<u8>>> {
    let frame = desc.read_id(id, length, input, || {
        if !input
            || blocked(info)
            || Instant::now() >= deadline
            || !desc.safe_ids(HidP_Input).contains(&id)
        {
            return Err(NO_SNAPSHOT.into());
        }
        super::super::transaction::interrupt_fallback();
        // Valid snapshots always include a report ID byte.
        Ok(Vec::new())
    })?;
    Ok((!frame.is_empty()).then_some(frame))
}

// Some vendor devices implement interrupt input only. Use a fresh, short-lived
// queue and discard other IDs. Never open a stream containing keyboard, mouse,
// button or mixed application input.
fn input_event(
    api: &HidApi,
    info: &DeviceInfo,
    desc: &Descriptor,
    report_id: u8,
    length: u16,
    deadline: Instant,
) -> Result<Vec<u8>> {
    let fields = desc.fields(HidP_Input).ok_or(STALE)?;
    if !fields.buttons.is_empty() || fields.values.iter().any(|v| v.UsagePage < 0xff00) {
        return Err(NO_SNAPSHOT.into());
    }
    let dev = crate::hid::access::open(info, api).map_err(|_| NO_SNAPSHOT)?;
    let end = deadline.min(Instant::now() + Duration::from_millis(350));
    let skip = usize::from(report_id == 0);
    for _ in 0..32 {
        let wait = end
            .checked_duration_since(Instant::now())
            .ok_or(NO_SNAPSHOT)?;
        let mut packet = vec![0; 257];
        let n = dev
            .read_timeout(&mut packet[skip..], wait.as_millis().max(1) as i32)
            .map_err(|_| NO_SNAPSHOT)?;
        if n == 0 {
            break;
        }
        if packet[0] == report_id && n + skip == usize::from(length) {
            packet.truncate(n + skip);
            return Ok(packet);
        }
    }
    Err(NO_SNAPSHOT.into())
}

pub(crate) fn captured_test(
    grant: &CaptureBinding,
    data: &Value,
    output: &mut Vec<Vec<u8>>,
) -> Result<Value> {
    let pair = target(data)?;
    if pair != grant.pair || data["confirmQuery"] != true {
        return Err(STALE.into());
    }
    test(
        data,
        pair,
        false,
        Instant::now() + Duration::from_millis(1650),
        Some((grant, output)),
    )
}

pub fn usb_status() -> &'static str {
    transport::status()
}

impl CaptureBinding {
    // Check collection identity on both sides of the time window. An extra
    // collection on the same USB interface may share endpoints. Its report
    // IDs must never leak into a vendor trace.
    fn usb_scope(&self, api: &HidApi) -> Result<(u8, Vec<wire::Permit>)> {
        let inv = inventory(api, &self.target)?;
        let info = channel(api, self.pair, self.collection)?;
        let interface = match info.interface_number() {
            -1 => u8::MAX, // Only accepted for a single, non-boot HID interface.
            n @ 0..=254 => n as u8,
            _ => return Err(STALE.into()),
        };
        let desc = Descriptor::open(info).ok_or(STALE)?;
        if info.path().to_bytes() != self.path
            || info.release_number() != self.release
            || desc.release != self.release
        {
            return Err(STALE.into());
        }
        let mut permits = Vec::new();
        for &index in &self.selected {
            let r = inv.reports.get(index).ok_or(STALE)?;
            if !desc.safe_ids(r.ty()).contains(&r.report_id) {
                return Err(STALE.into());
            }
            permits.push(wire::Permit {
                kind: r.mode,
                id: r.report_id,
                length: r.length,
            });
        }
        for (kind, ty, length) in [
            ("output", HidP_Output, desc.caps.OutputReportByteLength),
            ("feature", HidP_Feature, desc.caps.FeatureReportByteLength),
        ] {
            if !(2..=256).contains(&length) {
                continue;
            }
            for id in desc.safe_ids(ty) {
                if !permits.iter().any(|p| p.kind == kind && p.id == id) {
                    permits.push(wire::Permit { kind, id, length });
                }
            }
        }
        check_siblings(api, self.pair, info, &permits)?;
        Ok((interface, permits))
    }

    pub(crate) fn usb_capture(
        &self,
        ms: u32,
        cancelled: Arc<AtomicBool>,
        progress: Arc<UsbProgress>,
    ) -> Result<Vec<Value>> {
        use zeroize::Zeroizing;
        if !(2000..=USB_MAX_MS).contains(&ms) {
            return Err("USB 采集参数无效。".into());
        }
        #[cfg(test)]
        if self.pair == (0, 0) && self.target.is_null() {
            return Ok((0..3).flat_map(|j| [
                json!({"ms":j*300,"incoming":false,"kind":"output","hex":"0A 32 00"}),
                json!({"ms":j*300+5,"incoming":true,"kind":"input","hex":"01 32 4B 00 00 00 00 00"})
            ]).collect());
        }
        let grant = self.clone();
        let budget = Duration::from_millis(ms as u64 + 4500);
        let end = Instant::now() + budget;
        bounded_for(budget, move |api| {
            let _sampling = Sampling::start(grant.pair)?;
            // Exclude BatteryHub's own requests from the vendor evidence.
            // A built-in poll may be finishing when the user starts a trace.
            // Let it finish before listening so it cannot contaminate evidence.
            let wait_until = Instant::now() + Duration::from_millis(1100);
            let _pause = loop {
                match profile_policy::pause(grant.pair) {
                    Ok(guard) => break guard,
                    Err(_) if Instant::now() < wait_until && !cancelled.load(Ordering::Acquire) => {
                        std::thread::sleep(Duration::from_millis(25))
                    }
                    Err(e) => return Err(e),
                }
            };
            let (interface, permits) = grant.usb_scope(api)?;
            if cancelled.load(Ordering::Acquire) || Instant::now() >= end {
                return Err("USB 采集已取消。".into());
            }
            let trace = transport::listen(
                grant.pair.0,
                grant.pair.1,
                ms,
                &cancelled,
                |pcap, address, config| {
                    if progress.finish.load(Ordering::Acquire) {
                        return Ok(true);
                    }
                    if pcap.len() < 24 {
                        return Ok(false);
                    }
                    let packets = wire::parse(pcap, address, config, interface, &permits)?;
                    Ok(progress.update(grant.usb_events(packets)))
                },
            )?;
            let data = Zeroizing::new(trace.pcap);
            if cancelled.load(Ordering::Acquire) || Instant::now() >= end {
                return Err("USB 采集已取消。".into());
            }
            let fresh = HidApi::new().map_err(|_| STALE)?;
            let (after, verified) = grant.usb_scope(&fresh)?;
            if after != interface || verified != permits {
                return Err(STALE.into());
            }
            if data.is_empty() && progress.finish.load(Ordering::Acquire) {
                return Ok(vec![]);
            }
            let packets = wire::parse(&data, trace.address, &trace.config, interface, &permits)?;
            Ok(grant.usb_events(packets))
        })
    }

    fn usb_events(&self, packets: Vec<wire::Packet>) -> Vec<Value> {
        let reports = &self.target["reports"];
        packets
            .into_iter()
            .filter(|packet| {
                // Feature IDs may be visible to the parser for host SET_REPORT.
                // Return GET_REPORT payloads only for explicitly selected IDs.
                !packet.incoming
                    || self.selected.iter().any(|&i| {
                        let desc = &reports[i];
                        desc["type"] == packet.kind
                            && desc["length"] == packet.bytes.len()
                            && packet
                                .bytes
                                .first()
                                .is_some_and(|id| desc["reportId"] == *id)
                    })
            })
            .map(|p| {
                json!({"ms":p.ms,"kind":p.kind,"incoming":p.incoming,
            "hex":p.bytes.iter().map(|b|format!("{b:02X}")).collect::<Vec<_>>().join(" ")})
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_capture_waits_for_all_steps_of_a_repeating_poll() {
        let mut progress = UsbProgress::new(true);
        progress.started -= Duration::from_secs(9);
        let mut events = vec![];
        for round in 0..3 {
            for step in 0..3 {
                let ms = round * 2000 + step * 100;
                events.push(
                    json!({"ms":ms,"incoming":false,"kind":"output","hex":format!("02 0{step}")}),
                );
                assert!(!progress.update(events.clone()));
                events.push(json!({"ms":ms+10,"incoming":true,"kind":"input","hex":"05 0A"}));
                assert_eq!(progress.update(events.clone()), round == 2 && step == 2);
            }
        }
        progress.adaptive = false;
        assert!(!progress.update(events));
    }

    #[test]
    #[ignore = "Needs LARK A2 PC. Checks HID descriptors only. No USBPcap driver or queries."]
    fn lark_usb_permission_metadata() {
        let api = HidApi::new().unwrap();
        let pair = (0x3547, 0x0411);
        let target = Inventory::find(&api, pair).unwrap().inspect(pair);
        assert_eq!(target["canSample"], true);
        let i = target["reports"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["type"] == "input" && r["reportId"] == 0x55)
            .unwrap();
        let grant = CaptureBinding::bind(target, vec![i]).unwrap();
        let (_, permits) = grant.usb_scope(&api).unwrap();
        for kind in ["input", "output"] {
            assert!(permits.contains(&wire::Permit {
                kind,
                id: 0x55,
                length: 64
            }));
        }
        assert!(!permits.iter().any(|p| p.id != 0x55 && p.kind == "input"));
    }
}
