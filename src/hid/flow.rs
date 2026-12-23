//! Bounded HID transactions. A route is selected before opening the collection.
//! Each step has its own reply slot. Only earlier slots can supply request bytes.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, engine, lengths, read_until};
use serde::{Deserialize, Serialize};
use std::{thread, time::Duration};

type Condition = [u16; 5]; // report, offset, min, max, mask
type Replies = Vec<Vec<u8>>;
fn matches(replies: &[Vec<u8>], tests: &[Condition]) -> bool {
    tests.iter().all(|&[slot, pos, lo, hi, mask]| {
        replies
            .get(slot as usize)
            .and_then(|r| r.get(pos as usize))
            .is_some_and(|v| (lo..=hi).contains(&(u16::from(*v) & mask)))
    })
}
fn valid(tests: &[Condition], count: usize) -> bool {
    tests.len() <= 48
        && tests.iter().all(|&[s, i, a, b, m]| {
            usize::from(s) < count && i < 1024 && a <= b && b <= 255 && (1..=255).contains(&m)
        })
}
fn one() -> u8 {
    1
}
fn all() -> u8 {
    255
}
fn timeout() -> u16 {
    700
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Op {
    Burst,
    Input,
    Output,
    Feature,
    Get,
    Send,
    Prime,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Step {
    op: Op,
    #[serde(default)]
    unix_seconds: Option<u16>,
    #[serde(default)]
    fragments: Option<super::flow_stream::Stream>,
    #[serde(default)]
    burst: Option<Burst>,
    #[serde(default)]
    only_if: Vec<Condition>,
    #[serde(default)]
    request: Vec<u8>,
    #[serde(default)]
    copy: Vec<[u16; 4]>,
    #[serde(default)]
    skip_if: Vec<Condition>,
    #[serde(default)]
    skip_cable: bool,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    delay: u16,
    #[serde(default = "timeout")]
    timeout: u16,
    #[serde(default)]
    size: u16,
    #[serde(default)]
    min: u16,
    #[serde(default)]
    exact: bool,
    #[serde(default = "one")]
    attempts: u8,
    #[serde(default)]
    accept: Vec<Condition>,
    #[serde(default)]
    reject: Vec<Condition>,
    #[serde(default)]
    sum: Option<[u16; 3]>,
    #[serde(default)]
    length_at: Option<u16>,
    #[serde(default)]
    xor: bool,
    #[serde(default)]
    trailer: bool,
    #[serde(default)]
    abort: Vec<Condition>,
    #[serde(default)]
    stop: Vec<Condition>,
}
impl Step {
    fn valid(&self, index: usize) -> bool {
        self.request.len() <= 1024
            && self
                .unix_seconds
                .is_none_or(|i| usize::from(i) + 8 <= self.request.len())
            && self
                .fragments
                .as_ref()
                .is_none_or(|f| self.op == Op::Output && f.valid())
            && self.size <= 1024
            && self.min <= 1024
            && self.delay <= 1000
            && (1..=5000).contains(&self.timeout)
            && (1..=8).contains(&self.attempts)
            && self.copy.len() <= 16
            && self.copy.iter().all(|&[s, i, o, n]| {
                usize::from(s) < index
                    && o > 0
                    && n > 0
                    && usize::from(i) + usize::from(n) <= 1024
                    && usize::from(o) + usize::from(n) <= self.request.len()
            })
            && valid(&self.skip_if, index)
            && valid(&self.only_if, index)
            && (self.op == Op::Burst) == self.burst.is_some()
            && self.burst.as_ref().is_none_or(Burst::valid)
            && valid(&self.accept, 1)
            && valid(&self.reject, 1)
            && valid(&self.abort, 1)
            && valid(&self.stop, 1)
            && self
                .sum
                .is_none_or(|[start, end, target]| start < end && end <= 1024 && target <= 1279)
            && (matches!(self.op, Op::Input) || !self.request.is_empty())
    }
    fn build(&self, slots: &[Vec<u8>]) -> Option<Vec<u8>> {
        let mut q = self.request.clone();
        if let Some(i) = self.unix_seconds {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            q.get_mut(i as usize..i as usize + 8)?
                .copy_from_slice(&seconds.to_le_bytes());
        }
        for &[s, i, o, n] in &self.copy {
            let (i, o, n) = (i as usize, o as usize, n as usize);
            q.get_mut(o..o + n)?
                .copy_from_slice(slots.get(usize::from(s))?.get(i..i + n)?);
        }
        Some(q)
    }
    fn accepts(&self, r: &[u8]) -> bool {
        if r.len() < usize::from(self.min) || (self.exact && r.len() != usize::from(self.min)) {
            return false;
        }
        let test = |conditions: &[Condition]| {
            conditions.iter().all(|&[_, i, lo, hi, m]| {
                r.get(i as usize)
                    .is_some_and(|v| (lo..=hi).contains(&(u16::from(*v) & m)))
            })
        };
        test(&self.accept)
            && (self.reject.is_empty() || !test(&self.reject))
            && self.sum.is_none_or(|[a, b, to]| {
                let end = b as usize
                    + match self.length_at {
                        Some(i) => match r.get(i as usize) {
                            Some(v) => usize::from(*v),
                            None => return false,
                        },
                        None => 0,
                    };
                let expected = if self.trailer {
                    r.get(end).copied()
                } else if to >= 1024 {
                    Some((to - 1024) as u8)
                } else {
                    r.get(to as usize).copied()
                };
                expected.is_some_and(|v| {
                    r.get(a as usize..end).is_some_and(|s| {
                        s.iter().fold(
                            0u8,
                            |a, b| if self.xor { a ^ *b } else { a.wrapping_add(*b) },
                        ) == v
                    })
                })
            })
    }
    fn transfer(
        &self,
        d: &HidDevice,
        q: &[u8],
        feature: u16,
        attempt: u8,
        accept: impl Fn(&[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        match self.op {
            Op::Output | Op::Send => {
                d.write(q).ok()?;
            }
            Op::Feature => {
                d.send_feature_report(q).ok()?;
            }
            _ => {}
        }
        if self.delay != 0 {
            thread::sleep(Duration::from_millis(self.delay.into()))
        }
        if self.op == Op::Send {
            return Some(vec![]);
        }
        if matches!(self.op, Op::Get | Op::Prime) || self.op == Op::Feature && self.size > 0 {
            let size = if self.size == 0 || self.op == Op::Get && attempt > 0 {
                feature
            } else {
                self.size
            };
            if !(1..=1024).contains(&size) {
                return None;
            }
            let mut reply = vec![0; size.into()];
            reply[0] = *q.first()?;
            let n = d.get_feature_report(&mut reply).ok()?;
            reply.truncate(n);
            return accept(&reply).then_some(reply);
        }
        read_until(d, self.timeout.into(), |r| accept(r).then(|| r.to_vec()))
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Field {
    #[serde(default)]
    when: Vec<Condition>,
    #[serde(default)]
    charging: Vec<Condition>,
    #[serde(default)]
    full: Vec<Condition>,
    #[serde(default)]
    charge_always: bool,
    #[serde(default)]
    labels: Vec<String>,
    from: [u16; 2],
    #[serde(default = "all")]
    mask: u8,
    #[serde(default)]
    shift: u8,
    #[serde(default = "one")]
    scale: u8,
    #[serde(default = "one")]
    divide: u8,
    #[serde(default)]
    offline: bool,
    #[serde(default)]
    add: i16,
    #[serde(default)]
    clamp: bool,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    voltage: Option<[u16; 3]>,
}
impl Field {
    fn valid(&self, n: usize) -> bool {
        self.shift < 8
            && self.divide > 0
            && self.from[1] < 1024
            && usize::from(self.from[0]) < n
            && self.mask != 0
            && self
                .voltage
                .is_none_or(|[s, h, l]| usize::from(s) < n && h < 1024 && l < 1024)
            && self.labels.len() <= 256
            && self.labels.iter().all(|s| s.len() <= 80)
            && self.label.as_ref().is_none_or(|s| {
                !s.trim().is_empty() && s.chars().count() <= 40 && !s.chars().any(char::is_control)
            })
            && [&self.when, &self.charging, &self.full]
                .iter()
                .all(|v| valid(v, n))
    }
    fn value(&self, slots: &[Vec<u8>]) -> Option<(Reading, String)> {
        if !matches(slots, &self.when) {
            return None;
        }
        let [s, i] = self.from;
        let v = (slots.get(s as usize)?.get(i as usize)? & self.mask) >> self.shift;
        let mut pct = i32::from(v) * i32::from(self.scale) + i32::from(self.add);
        pct /= i32::from(self.divide);
        if self.clamp {
            pct = pct.clamp(0, 100)
        }
        let ch = self.charge_always || !self.charging.is_empty() && matches(slots, &self.charging);
        let mut r = Reading::new(pct.try_into().ok()?, ch)?;
        if let Some([s, h, l]) = self.voltage {
            let frame = slots.get(s as usize)?;
            r = r.voltage(u16::from_be_bytes([
                *frame.get(h as usize)?,
                *frame.get(l as usize)?,
            ]));
        }
        let label = if self.labels.is_empty() {
            String::new()
        } else {
            self.labels.get(v as usize)?.clone()
        };
        Some((
            if !self.full.is_empty() && matches(slots, &self.full) {
                r.completed()
            } else {
                r
            },
            label,
        ))
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Flow {
    pub key: String,
    name: String,
    kind: String,
    #[serde(default)]
    product_name: bool,
    #[serde(default)]
    path: bool,
    #[serde(default)]
    via: Option<String>,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    full_signal: bool,
    #[serde(default)]
    grace: Option<u32>,
    #[serde(default)]
    wired: bool,
    #[serde(default)]
    cable_if: Vec<Condition>,
    #[serde(default)]
    cable_unless: Vec<[u16; 3]>,
    #[serde(default)]
    bluetooth: Option<bool>,
    #[serde(default)]
    interface: Option<i32>,
    #[serde(default)]
    page: Option<u16>,
    #[serde(default)]
    min_page: u16,
    #[serde(default)]
    models: Vec<(u8, String, String)>,
    #[serde(default)]
    model_at: Option<[u16; 2]>,
    #[serde(default)]
    usages: Vec<u16>,
    #[serde(default)]
    sizes: Vec<[u16; 3]>,
    #[serde(default)]
    keyboard: Option<bool>,
    #[serde(default)]
    hide_charging: bool,
    #[serde(default)]
    deadline_ms: Option<u16>,
    #[serde(default)]
    interval: Option<u16>,
    #[serde(default)]
    identity_from: Option<u16>,
    steps: Vec<Step>,
    fields: Vec<Field>,
}
impl Flow {
    pub fn valid(&self) -> bool {
        let n = self.steps.len();
        (1..=16).contains(&n)
            && self.interval.is_none_or(|v| (1..=3600).contains(&v))
            && self.deadline_ms.is_none_or(|ms| (1..=5000).contains(&ms))
            && self.identity_from.is_none_or(|i| (i as usize) < n)
            && self
                .steps
                .iter()
                .all(|s| s.fragments.is_none() || self.deadline_ms.is_some())
            && self.steps.iter().enumerate().all(|(i, s)| s.valid(i))
            && (1..=24).contains(&self.fields.len())
            && self.fields.iter().all(|f| f.valid(n))
            && self.sizes.iter().all(|&[i, a, b]| i < 3 && a <= b)
            && valid(&self.cable_if, n)
            && self
                .cable_unless
                .iter()
                .all(|&[s, i, _]| usize::from(s) < n && i < 1023)
    }
    pub fn compatible(&self, base: &Self) -> bool {
        let mut copy = self.clone();
        copy.fields.clone_from(&base.fields);
        if self.interval.is_some() && base.interval.is_some() {
            copy.interval = base.interval;
        }
        for (s, b) in copy.steps.iter_mut().zip(&base.steps) {
            s.timeout = b.timeout;
            s.delay = b.delay;
            s.attempts = b.attempts;
            s.accept.clone_from(&b.accept);
            s.reject.clone_from(&b.reject);
            s.only_if.clone_from(&b.only_if);
            s.skip_if.clone_from(&b.skip_if);
            s.copy.clone_from(&b.copy);
            if let (Some(f), Some(template)) = (&mut s.fragments, &b.fragments)
                && f.next.len() == template.next.len()
                && f.next.first() == template.next.first()
            {
                f.next.clone_from(&template.next);
            }
            if s.request.len() == b.request.len() && s.request.first() == b.request.first() {
                s.request.clone_from(&b.request);
            }
        }
        copy == *base && self.valid()
    }
    fn accepts(&self, api: &HidApi, info: &DeviceInfo, sizes: [u16; 3]) -> bool {
        if info.usage_page() < self.min_page
            || self.page.is_some_and(|x| x != info.usage_page())
            || !self.usages.is_empty() && !self.usages.contains(&info.usage())
            || self.interface.is_some_and(|x| x != info.interface_number())
            || self.bluetooth.is_some_and(|x| {
                x != (matches!(info.bus_type(), hidapi::BusType::Bluetooth) || sizes[0] > 64)
            })
            || !self
                .sizes
                .iter()
                .all(|&[i, a, b]| (a..=b).contains(&sizes[i as usize]))
        {
            return false;
        }
        if let Some(keyboard) = self.keyboard {
            let has = |u| {
                api.device_list().any(|c| {
                    c.vendor_id() == info.vendor_id()
                        && c.product_id() == info.product_id()
                        && c.usage_page() == 1
                        && c.usage() == u
                })
            };
            if has(6) != keyboard || keyboard && (has(4) || has(5)) {
                return false;
            }
        }
        true
    }
    fn cable(&self, slots: &[Vec<u8>]) -> bool {
        self.wired
            || !self.cable_if.is_empty()
                && matches(slots, &self.cable_if)
                && !self.cable_unless.iter().any(|&[slot, i, id]| {
                    slots
                        .get(slot as usize)
                        .and_then(|r| r.get(i as usize..i as usize + 2))
                        .is_some_and(|bytes| bytes == id.to_le_bytes())
                })
    }
    fn execute(
        &self,
        mut exchange: impl FnMut(&Step, &[u8], u8, &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        let mut slots: Replies = Vec::new();
        for (i, step) in self.steps.iter().enumerate() {
            if !matches(&slots, &step.only_if)
                || step.skip_cable && self.cable(&slots)
                || !step.skip_if.is_empty() && matches(&slots, &step.skip_if)
            {
                slots.push(Vec::new());
                continue;
            }
            let q = step.build(&slots)?;
            let last = i + 1 == self.steps.len();
            let accept = |r: &[u8]| {
                (!step.stop.is_empty() && matches(&[r.to_vec()], &step.stop))
                    || step.accepts(r)
                        && (!last || {
                            let mut copy = slots.clone();
                            copy.push(r.to_vec());
                            self.fields.iter().any(|f| f.value(&copy).is_some())
                        })
            };
            let r = (0..step.attempts).find_map(|a| exchange(step, &q, a, &accept));
            let r = if step.optional {
                r.unwrap_or_default()
            } else {
                r?
            };
            if !step.stop.is_empty() && matches(std::slice::from_ref(&r), &step.stop) {
                return None;
            }
            if !step.abort.is_empty() && matches(std::slice::from_ref(&r), &step.abort) {
                return None;
            }
            slots.push(r);
        }
        let wired = self.cable(&slots);
        let (field, (mut value, label)) = self
            .fields
            .iter()
            .find_map(|f| f.value(&slots).map(|r| (f, r)))?;
        if !self.cable_if.is_empty() && wired {
            value.charging = true
        }
        let mut d = value.device(self.key.clone(), &self.name, &self.kind, wired);
        if field.offline {
            d.connected = false;
            d.percent = -1;
            d.charging = false;
        }
        if let Some([s, i]) = self.model_at
            && let Some(id) = slots.get(s as usize).and_then(|r| r.get(i as usize))
            && let Some((_, key, name)) = self.models.iter().find(|v| v.0 == *id)
        {
            d.key.clone_from(key);
            d.name.clone_from(name)
        }
        if let Some(s) = self.identity_from
            && let Some(frame) = slots.get(s as usize)
        {
            if let Some([_, _, lo, hi, ..]) = frame.get(..4) {
                let id = u16::from_le_bytes([*lo, *hi]);
                if id > 0
                    && let Some((prefix, _)) = self.key.rsplit_once(':')
                {
                    d.key = format!("{prefix}:{id:04X}")
                }
            }
            if let Some(name) = frame
                .get(4..)
                .and_then(|b| std::str::from_utf8(b).ok())
                .filter(|v| !v.is_empty() && v.len() < 80 && !v.chars().any(char::is_control))
            {
                d.name = name.to_string()
            }
        }
        d.level = label;
        d.full_signal |= self.full_signal;
        if let Some(v) = &self.via {
            d.via = v.clone()
        }
        if let Some(v) = self.grace {
            d.grace_sec = v
        }
        if self.hide_charging && d.charging {
            d.percent = -1
        }
        d.detail.clone_from(&self.detail);
        for f in &self.fields {
            if !field.offline
                && let Some(name) = &f.label
                && let Some((battery, level)) = f.value(&slots)
            {
                d.batteries.push(crate::Component {
                    name: name.clone(),
                    level,
                    percent: battery.percent.into(),
                    charging: battery.charging,
                    online: true,
                    full_signal: battery.full.is_some(),
                    full: battery.full.unwrap_or(false),
                    muted: false,
                    inferred_full: false,
                    status: String::new(),
                });
            }
        }
        if !d.batteries.is_empty() {
            d.battery_summary = crate::BatterySummary::FirstLowest;
            d.summarize_batteries()
        }
        Some(d)
    }
}
pub(super) fn poll(api: &HidApi, info: &DeviceInfo, flows: &[Flow]) -> Option<Device> {
    let (i, o, f) = lengths(info)?;
    let flow = flows.iter().find(|v| v.accepts(api, info, [i, o, f]))?;
    if flow
        .interval
        .is_some_and(|n| !super::boards::due(info, n.into()))
    {
        return None;
    }
    let dev = info.open_device(api).ok()?;
    let sibling = flow
        .steps
        .iter()
        .find_map(|s| s.burst.as_ref())
        .map(|burst| {
            let [page, usage, length] = burst.channel;
            let peer = super::special::sibling(api, info, page, Some(usage))?;
            if lengths(peer)?.0 != length {
                return None;
            }
            peer.open_device(api).ok()
        });
    if matches!(sibling, Some(None)) {
        return None;
    }
    let end = flow
        .deadline_ms
        .map(|ms| std::time::Instant::now() + Duration::from_millis(ms.into()));
    let mut d = flow.execute(|step, q, a, accept| {
        if let Some(s) = &step.fragments {
            dev.write(q).ok()?;
            let data = s.read(&dev, step.timeout, end?)?;
            return accept(&data).then_some(data);
        }
        if let Some(b) = &step.burst {
            let rx = sibling.as_ref()?.as_ref()?;
            dev.send_feature_report(q).ok()?;
            let mut data = b.seed.clone();
            read_until(rx, step.timeout.into(), |r| b.feed(&mut data, r));
            return accept(&data).then_some(data);
        }
        step.transfer(&dev, q, f, a, accept)
    })?;
    if flow.product_name {
        d.name = super::product(info, &d.name)
    }
    if flow.path {
        d.key.push_str(&super::opaque(info.path().to_bytes()))
    }
    if d.via == super::WIRELESS_OR_USB && matches!(info.bus_type(), hidapi::BusType::Bluetooth) {
        d.via = "Bluetooth".into()
    }
    Some(d)
}
pub(super) fn adapter(v: u16, p: u16, name: &str) -> bool {
    engine::snapshot()
        .adapters
        .get(&engine::key((v, p)))
        .is_some_and(|a| a.adapter == name)
}
pub(super) fn ambiguous(vid: u16, pid: u16) -> bool {
    engine::config(&engine::key((vid, pid)))
        .flows
        .iter()
        .any(|v| v.keyboard.is_some())
}

/// Accumulate fragments arriving on a sibling collection until the end marker.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Burst {
    channel: [u16; 3],
    seed: Vec<u8>,
    fragments: Vec<(Vec<u8>, Vec<[u16; 2]>)>,
    end: Vec<u8>,
    ready: Vec<Condition>,
}
impl Burst {
    fn valid(&self) -> bool {
        !self.seed.is_empty()
            && self.seed.len() <= 1024
            && valid(&self.ready, 1)
            && self.fragments.iter().all(|(prefix, fields)| {
                !prefix.is_empty()
                    && fields
                        .iter()
                        .all(|&[src, dst]| src < 1024 && (dst as usize) < self.seed.len())
            })
    }
    fn feed(&self, data: &mut Vec<u8>, r: &[u8]) -> Option<()> {
        if r.starts_with(&self.end) && matches(std::slice::from_ref(data), &self.ready) {
            return Some(());
        }
        let (_, fields) = self
            .fragments
            .iter()
            .find(|(prefix, _)| r.starts_with(prefix))?;
        if fields.iter().all(|[src, _]| (*src as usize) < r.len()) {
            for &[src, dst] in fields {
                data[dst as usize] = r[src as usize]
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route(id: &str, i: usize) -> Flow {
        engine::BASE.configs[id].flows[i].clone()
    }
    fn replay(flow: &Flow, packets: &[&[u8]]) -> Option<Device> {
        let mut it = packets.iter();
        flow.execute(|_, _, _, accept| it.by_ref().find(|r| accept(r)).map(|r| r.to_vec()))
    }
    #[test]
    fn wired_and_radio_reports_share_a_key_but_not_offsets() {
        let mut r = [0; 78];
        r[0] = 1;
        r[53] = 0x15;
        let first = route("054C:0CE6", 0);
        let second = route("054C:0CE6", 1);
        assert_eq!(first.key, second.key);
        assert_eq!(replay(&first, &[&r]).unwrap().percent, 55);
        assert!(replay(&second, &[&r]).is_none());
        r[0] = 0x31;
        r[54] = 0x1a;
        assert_eq!(replay(&second, &[&r]).unwrap().percent, 100);
        r[54] = 0x20;
        let d = replay(&second, &[&r]).unwrap();
        assert!(d.full && !d.charging);
        r[54] = 0xa0;
        assert!(replay(&second, &[&r]).is_none());
        r[0] = 0x11;
        r[32] = 7;
        assert_eq!(replay(&route("054C:09CC", 1), &[&r]).unwrap().percent, 75);
        r[0] = 1;
        for id in ["054C:0BA0", "054C:05C4"] {
            assert!(replay(&route(id, 0), &[&r]).is_none())
        }
        r[30] = 0x17;
        assert_eq!(replay(&route("054C:05C4", 0), &[&r]).unwrap().percent, 70);
    }
    #[test]
    fn passive_levels_and_truncated_gamepad_frames() {
        let mut r = [0; 34];
        r[2] = 0x70;
        let f = route("057E:2009", 0);
        assert!(replay(&f, &[&r]).is_none());
        r[0] = 0x30;
        let d = replay(&f, &[&r]).unwrap();
        assert!(d.charging);
        assert_eq!((d.level.as_str(), d.percent), ("Medium", 75));
        r[2] = 255;
        assert!(replay(&f, &[&r]).is_none());
        r[..4].copy_from_slice(&[1, 0, 4, 11]);
        r[14] = 42;
        assert_eq!(replay(&route("28DE:1142", 0), &[&r]).unwrap().percent, 42);
        let steam = route("28DE:1304", 0);
        assert!(replay(&steam, &[&r]).is_none());
        r[..3].copy_from_slice(&[0x43, 2, 81]);
        assert!(replay(&steam, &[&r]).unwrap().charging);
        r[0] = 4;
        r[14] = 201;
        let f = route("2DC8:6012", 2);
        assert!(replay(&f, &[&r[..15]]).is_none());
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 73);
        r[14] = 255;
        assert!(replay(&f, &[&r]).is_none());
        assert!(!engine::BASE.configs.contains_key("2DC8:5204"));
    }
    #[test]
    fn length_dependent_sum_and_xor_use_bounded_ranges() {
        let mut r = [0; 64];
        r[..5].copy_from_slice(&[170, 5, 0, 0, 56]);
        r[40] = 132;
        let f = route("3837:300D", 0);
        assert!(replay(&f, &[&r]).is_none());
        r[3] = 188;
        let v = replay(&f, &[&r]).unwrap();
        assert_eq!(v.percent, 4);
        assert!(v.charging);
        r[4] = 255;
        assert!(replay(&f, &[&r]).is_none());
        let f = route("3837:1015", 0);
        let mut r = [0; 29];
        r[..12].copy_from_slice(&[77, 1, 0, 20, 0, 9, 0, 0, 55, 56, 35, 32]);
        r[18] = 1;
        r[20] = 80;
        r[28] = r[2..28].iter().fold(0, |a, b| a ^ b);
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 80);
        r[3] = 255;
        assert!(replay(&f, &[&r]).is_none());
    }
    #[test]
    fn fragmented_json_and_binary_envelopes() {
        let f = route("1915:232A", 0);
        let get = |i: usize| f.steps[i].fragments.as_ref().unwrap();
        let mut buf = Vec::new();
        assert!(get(1).feed(&mut buf, &[192, 191, 0]).is_none());
        assert!(buf.is_empty());
        assert!(
            get(1)
                .feed(&mut buf, &[192, 134, 255, 255, 255, 255, 2, 16])
                .is_none()
        );
        let mut frame = vec![192, 142];
        frame.extend_from_slice(br#"{"battery":52}"#);
        assert_eq!(get(1).feed(&mut buf, &frame).unwrap()[0], 52);
        assert!(buf.is_empty());
        assert_eq!(
            get(0)
                .feed(&mut buf, &[137, 255, 255, 255, 255, 11, 5, 23, 75, 1])
                .unwrap(),
            [75, 1]
        );
    }
    #[test]
    fn handshake_branches_and_dynamic_request_use_local_slots() {
        let f = route("2DC8:6012", 0);
        let run = |pid: u16, online: bool| {
            let mut sent = Vec::new();
            let d = f.execute(|_, q, _, accept| {
                sent.push(q[2]);
                let mut reply = [0; 24];
                reply[0] = 2;
                reply[1] = 4;
                reply[4] = q[2];
                reply[5] = 1;
                reply[22..24].copy_from_slice(&pid.to_le_bytes());
                reply[18] = if q[2] == 32 { u8::from(online) } else { 73 };
                accept(&reply).then(|| reply.to_vec())
            });
            (sent, d)
        };
        let (s, d) = run(0x6013, true);
        assert_eq!(s, [0, 32, 33]);
        assert_eq!(d.unwrap().percent, 73);
        let (s, d) = run(0x3109, false);
        assert_eq!(s, [0, 32]);
        assert!(d.is_none());
        let (s, d) = run(0x1111, false);
        assert_eq!(s, [0, 33]);
        assert!(d.unwrap().charging);
        let mut next = f.steps[1].clone();
        next.copy = vec![[0, 1, 4, 2]];
        assert!(next.valid(1));
        assert!(!next.valid(0));
        assert!(next.build(&[vec![0, 1]]).is_none());
        assert_eq!(&next.build(&[vec![0, 33, 70]]).unwrap()[4..6], &[33, 70]);
    }
    #[test]
    fn headset_error_status_and_shared_model() {
        let f = route("0ECB:218D", 0);
        assert_eq!(f.key, route("0ECB:218E", 0).key);
        let mut r = [134, 0, 221, 1, 0, 1, 0, 0, 0, 0, 0, 13, 0, 1, 0, 184];
        let d = replay(&f, &[&r]).unwrap();
        assert_eq!(d.percent, 56);
        assert!(d.charging);
        r[10] = 128;
        assert!(replay(&f, &[&r]).is_none());
    }
    #[test]
    fn multi_battery_and_offline_frames() {
        let d = replay(&route("1038:2232", 0), &[&[176, 2, 0, 255, 1, 0, 0]]).unwrap();
        assert!(!d.charging && !d.connected && d.percent == -1);
        let d = replay(&route("1038:2202", 0), &[&[176, 0, 3, 2, 0, 0, 0]]).unwrap();
        assert_eq!(d.percent, 75);
        assert!(d.charging);
        let f = route("1038:230A", 0);
        let d = replay(&f, &[&[176, 0, 0, 3, 3, 84, 30]]).unwrap();
        assert_eq!(d.percent, 30);
        assert_eq!(d.batteries.len(), 2);
        assert_eq!(
            replay(&f, &[&[176, 0, 0, 3, 0, 84, 30]]).unwrap().percent,
            84
        );
        assert!(replay(&f, &[&[176, 0]]).is_none());
        assert!(!replay(&f, &[&[176, 0, 0, 0, 0, 84, 30]]).unwrap().connected);
    }
    #[test]
    fn steps_echo_and_sleep() {
        let f = route("1038:1838", 0);
        assert_eq!(f.interface, Some(3));
        assert_eq!(replay(&f, &[&[210, 10]]).unwrap().percent, 45);
        assert_eq!(
            replay(&route("1038:183A", 0), &[&[146, 139]])
                .unwrap()
                .percent,
            50
        );
        let f = route("1038:1890", 0);
        assert!(replay(&f, &[&[210, 2, 100]]).unwrap().charging);
        for r in [[146, 139, 0], [210, 0, 0], [210, 0, 255]] {
            assert!(replay(&f, &[&r]).is_none())
        }
        assert!(replay(&f, &[&[64, 255], &[210, 2, 100]]).is_none());
    }
    #[test]
    fn dock_status_and_level_on_sibling() {
        let f = route("1956:3031", 0);
        assert_eq!(f.models.len(), 28);
        let b = f.steps[1].burst.as_ref().unwrap();
        let mut frame = b.seed.clone();
        assert!(b.feed(&mut frame, &[6, 85, 187]).is_none());
        b.feed(&mut frame, &[6, 86, 38, 0]);
        b.feed(&mut frame, &[6, 88, 1]);
        assert!(b.feed(&mut frame, &[6, 85, 187]).is_some());
        let d = replay(&f, &[&[128, 0, 0, 0, 1, 1], &frame]).unwrap();
        assert!(d.charging);
        assert_eq!(d.percent, 38);
        assert_eq!(d.key, "bloody:3065");
    }
}
