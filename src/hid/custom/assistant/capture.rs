//! Grant-bound snapshots. Resolve indexes against the same descriptor list on
//! every operation. The private device path never leaves this module.
use super::*;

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

    pub(crate) fn snapshots(&self, indexes: Vec<usize>, count: usize) -> Result<Vec<Vec<Vec<u8>>>> {
        if !(1..=3).contains(&count)
            || indexes.is_empty()
            || indexes.len() > 8
            || indexes.iter().any(|i| !self.selected.contains(i))
        {
            return Err(STALE.into());
        }
        // The PC receiver requires HEART_GET. Passive tools cannot cause a write.
        if self.pair == (0x3547, 0x0411) {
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
