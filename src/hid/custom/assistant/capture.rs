//! Grant-bound snapshots. Resolve indexes against the same descriptor list on
//! every operation. The private device path never leaves this module.
use super::*;
use std::sync::Arc;
mod transport;
mod wire;

pub(crate) const USB_MAX_MS: u32 = 30_000;
const NO_SNAPSHOT: &str = "当前报告无法直接读取，请在桌面确认查询后试读。";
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

impl CaptureBinding {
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
        let l = trial.profile.layout();
        if trial.profile.ids() != self.pair
            || (l.usage_page, l.usage) != self.collection
            || trial.release != self.release
            || trial.path != self.path
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub(crate) fn can_capture(&self) -> bool {
        // The PC receiver only supplies battery reports after HEART_GET.
        self.pair != (0x3547, 0x0411)
    }

    pub(crate) fn snapshots(&self, indexes: Vec<usize>, count: usize) -> Result<Vec<Vec<Vec<u8>>>> {
        if !(1..=3).contains(&count)
            || indexes.is_empty()
            || indexes.len() > 8
            || indexes.iter().any(|i| !self.selected.contains(i))
        {
            return Err(STALE.into());
        }
        // The PC receiver requires HEART_GET. Passive tools cannot cause a write.
        if !self.can_capture() {
            return Err(NO_SNAPSHOT.into());
        }
        let grant = self.clone();
        let deadline = Instant::now() + Duration::from_millis(1650);
        bounded(move |api| {
            let _guard = Sampling::start(grant.pair)?;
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
    desc.read_id(id, length, input, || {
        if !input
            || blocked(info)
            || Instant::now() >= deadline
            || !desc.safe_ids(HidP_Input).contains(&id)
        {
            return Err(NO_SNAPSHOT.into());
        }
        input_event(api, info, desc, id, length, deadline)
    })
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
    let dev = info.open_device(api).map_err(|_| NO_SNAPSHOT)?;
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
        for other in api.device_list().filter(|c| {
            same(c, self.pair)
                && c.interface_number() == info.interface_number()
                && c.path() != info.path()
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
        Ok((interface, permits))
    }

    pub(crate) fn usb_capture(
        &self,
        ms: u32,
        cancelled: Arc<AtomicBool>,
        confirm_lark: bool,
    ) -> Result<Vec<Value>> {
        use zeroize::Zeroizing;
        if !(2000..=USB_MAX_MS).contains(&ms)
            || (confirm_lark
                && (self.pair != (0x3547, 0x0411) || self.collection != (0xff90, 1) || ms != 5000))
        {
            return Err("USB 采集参数无效。".into());
        }
        let grant = self.clone();
        let budget = Duration::from_millis(ms as u64 + 4500);
        let end = Instant::now() + budget;
        bounded_for(budget, move |api| {
            let _sampling = Sampling::start(grant.pair)?;
            // Do not misattribute our own periodic HEART_GET to the vendor app.
            let _pause = if grant.pair == (0x3547, 0x0411) {
                Some(
                    crate::hid::lark::TRANSACTION
                        .try_lock()
                        .map_err(|_| "LARK A2 正在读取，请稍后重试")?,
                )
            } else {
                None
            };
            let (interface, permits) = grant.usb_scope(api)?;
            if cancelled.load(Ordering::Acquire) || Instant::now() >= end {
                return Err("USB 采集已取消。".into());
            }
            // A desktop confirmation applies only to this receiver, this exact
            // collection, and the built-in read-only query. Never replay trace bytes.
            let device = if confirm_lark {
                if !["input", "output"].into_iter().all(|kind| {
                    permits.contains(&wire::Permit {
                        kind,
                        id: 0x55,
                        length: 64,
                    })
                }) {
                    return Err(STALE.into());
                }
                let info = channel(api, grant.pair, grant.collection)?;
                Some(info.open_device(api).map_err(|_| STALE)?)
            } else {
                None
            };
            let mut heartbeat = || {
                device
                    .as_ref()
                    .ok_or(STALE)?
                    .write(&crate::hid::lark::HEART_GET)
                    .map(|_| ())
                    .map_err(|_| STALE.to_owned())
            };
            let trace = transport::listen(
                grant.pair.0,
                grant.pair.1,
                ms,
                &cancelled,
                if confirm_lark {
                    Some(&mut heartbeat)
                } else {
                    None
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
    #[ignore = "Needs LARK A2 PC. Checks HID descriptors only. No USBPcap driver or queries."]
    fn lark_usb_permission_metadata() {
        let api = HidApi::new().unwrap();
        let pair = (0x3547, 0x0411);
        let target = Inventory::find(&api, pair).unwrap().inspect(pair);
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
