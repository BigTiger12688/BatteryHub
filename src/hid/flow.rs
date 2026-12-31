//! Bounded HID transactions. A route is selected before opening the collection.
//! Each step has its own reply slot. Only earlier slots can supply request bytes.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, engine, lengths, read_until};
use crate::hid::traffic::{self, MonitorIo as _, Stage};
use serde::{Deserialize, Serialize};
use std::{thread, time::Duration};

#[path = "flow_ack.rs"]
mod ack;
#[path = "flow_audio.rs"]
mod audio;
#[path = "flow_bus.rs"]
pub(super) mod bus;
#[path = "flow_cache.rs"]
mod cache;
#[cfg(test)]
#[path = "flow_coverage_tests.rs"]
mod coverage_tests;
#[path = "flow_extensions.rs"]
mod extensions;
#[cfg(test)]
#[path = "flow_headsets_tests.rs"]
mod headsets_tests;
#[path = "flow_inputs.rs"]
mod inputs;
#[path = "flow_interval.rs"]
pub(super) mod interval;
#[cfg(test)]
#[path = "flow_known_receivers.rs"]
mod known_receivers;
#[path = "flow_merge.rs"]
mod merge;
#[path = "flow_peer.rs"]
mod peer;
#[path = "flow_presence.rs"]
mod presence;
#[path = "flow_probe.rs"]
mod probe;
#[cfg(test)]
#[path = "flow_request_tests.rs"]
mod request_tests;
#[path = "flow_retry.rs"]
mod retry;
#[path = "flow_sample.rs"]
mod sample;
#[path = "flow_scuf.rs"]
mod scuf;
#[path = "flow_settle.rs"]
mod settle;
#[path = "flow_signature.rs"]
mod signature;
#[path = "flow_windows.rs"]
pub(crate) mod system;
type AckThen = (Vec<Vec<Condition>>, u16, u8, u16, u8, u16);
#[cfg(test)]
#[path = "flow_fixture_tests.rs"]
mod fixture_tests;
#[path = "flow_packets.rs"]
pub(super) mod packets;
#[cfg(test)]
#[path = "flow_peripherals_tests.rs"]
mod peripherals_tests;
#[path = "flow_control.rs"]
mod pipes;
#[path = "flow_sessions.rs"]
pub(super) mod sessions;
#[path = "flow_slots.rs"]
pub(super) mod slots;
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
    Blitzwave,
    Serial,
    Notify,
    Present,
    Estimate,
    SetOutput,
    Slots,
    Pipe,
    Property,
    Control,
    Call,
    Register,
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
    pipe: Option<pipes::Pipe>,
    #[serde(default)]
    unix_seconds: Option<u16>,
    #[serde(default)]
    sequence: Option<[u16; 3]>,
    #[serde(default)]
    sequence_min: u16,
    #[serde(default)]
    vendor_at: Option<u16>,
    #[serde(default)]
    reads: Option<u8>,
    #[serde(default)]
    packets: Option<packets::Packets>,
    #[serde(default)]
    status: Option<[u8; 3]>,
    #[serde(default)]
    seed: Option<u16>,
    #[serde(default)]
    interrupt: Vec<u8>,
    #[serde(default)]
    sum_bypass: Vec<Condition>,
    #[serde(default)]
    window: Option<(u16, Vec<Condition>)>,
    #[serde(default)]
    drain: Option<[u8; 3]>,
    #[serde(default)]
    ack_then: Option<AckThen>,
    #[serde(default)]
    ascii: Option<(u16, String)>,
    #[serde(default)]
    cycle: Option<u16>,
    #[serde(default)]
    crc16: Option<[u16; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply_crc16: Option<Box<packets::ReplyCrc16>>,
    #[serde(default)]
    tlv: Option<[u16; 5]>,
    #[serde(default)]
    waits: Vec<u16>,
    #[serde(default)]
    pending: Vec<Condition>,
    #[serde(default)]
    skip_any: Vec<Vec<Condition>>,
    #[serde(default)]
    merge: Option<merge::Merge>,
    #[serde(default)]
    output_on: Option<[u16; 2]>,
    #[serde(default)]
    same_instance: bool,
    #[serde(default)]
    require: Vec<Condition>,
    #[serde(default)]
    record: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    record_layout: Option<RecordLayout>,
    #[serde(default)]
    defer: Vec<Condition>,
    #[serde(default)]
    renew_sequence: bool,
    #[serde(default)]
    first_reject: Vec<Condition>,
    #[serde(default)]
    discard: u8,
    #[serde(default)]
    size_byte: Option<[u8; 2]>,
    #[serde(default)]
    fill_feature: Option<u8>,
    #[serde(default)]
    accept_any: Vec<Vec<Condition>>,
    #[serde(default)]
    also_accept: Option<(u16, Vec<Condition>)>,
    #[serde(default)]
    sleep_frames: Vec<Vec<Condition>>,
    #[serde(default)]
    confirm: Option<(Vec<Condition>, Vec<u16>, u16, bool)>,
    #[serde(default)]
    request_sum: Option<[u16; 3]>,
    #[serde(default)]
    length_pair: Option<[u16; 3]>,
    #[serde(default)]
    truncate: Option<[u16; 2]>,
    #[serde(default)]
    nonzero: bool,
    #[serde(default)]
    echo: Vec<[u16; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    masked_echo: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    payload_end: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    xor_report_id_optional: bool,
    #[serde(default)]
    request_xor: Option<[u16; 3]>,
    #[serde(default)]
    nonzero_from: Option<u16>,
    #[serde(default)]
    descriptor_size: bool,
    #[serde(default)]
    reject_any: Vec<Vec<Condition>>,
    #[serde(default)]
    settle: Option<(u16, Vec<Condition>)>,
    #[serde(default)]
    retry_on: Vec<Condition>,
    #[serde(default)]
    sum_if: Option<[u16; 2]>,
    #[serde(default)]
    pad_output: bool,
    #[serde(default)]
    send_on: Option<[u16; 5]>,
    #[serde(default)]
    retry_delay: u16,
    #[serde(default)]
    enter: Vec<u8>,
    #[serde(default)]
    leave: Vec<u8>,
    #[serde(default)]
    enter_delay: u16,
    #[serde(default)]
    renew: bool,
    #[serde(default)]
    stale: Vec<Condition>,
    #[serde(default)]
    send_once: bool,
    #[serde(default)]
    retry_query: Option<(u8, Vec<u8>)>,
    #[serde(default)]
    ranges: Vec<[u16; 3]>,
    #[serde(default)]
    length_check: Option<[u16; 2]>,
    #[serde(default)]
    repeat_delay: Option<u16>,
    #[serde(default)]
    word_id: Option<u16>,
    #[serde(default)]
    frame_length: Option<u16>,
    #[serde(default)]
    strip_id: Option<u8>,
    #[serde(default)]
    high_nibbles: Option<[u8; 16]>,
    #[serde(default)]
    substitute: Vec<u16>,
    #[serde(default)]
    xor_low: u8,
    #[serde(default)]
    inclusive: bool,
    #[serde(default)]
    fragments: Option<super::flow_stream::Stream>,
    #[serde(default)]
    burst: Option<Burst>,
    #[serde(default)]
    only_if: Vec<Condition>,
    #[serde(default)]
    only_if_any: Vec<Vec<Condition>>,
    #[serde(default)]
    conditional_length: Option<[u16; 4]>,
    #[serde(default)]
    request: Vec<u8>,
    #[serde(default)]
    alternate: Vec<u8>,
    #[serde(default)]
    priming: Option<[u16; 2]>,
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RecordLayout {
    key_at: u8,
    select: Vec<[u8; 2]>,
    status: Vec<[u8; 2]>,
}
impl RecordLayout {
    fn valid(&self, stride: u8) -> bool {
        self.key_at < stride
            && self.select.len() <= 32
            && self.status.len() <= 32
            && self
                .select
                .iter()
                .chain(&self.status)
                .all(|[i, _]| *i < stride)
    }
}
impl Step {
    // Windows HIDAPI pads feature writes to the collection maximum. Some
    // numbered status reports are shorter than the configuration report.
    fn control_size(&self, feature: u16) -> Option<u16> {
        let size = if self.size == 0 { feature } else { self.size };
        (size <= feature && self.request.len() <= usize::from(size)).then_some(size)
    }

    fn vendor_matches(&self, r: &[u8], vid: u16) -> bool {
        self.vendor_at
            .is_none_or(|n| r.get(n as usize..n as usize + 2) == Some(vid.to_le_bytes().as_slice()))
    }

    fn valid(&self, index: usize) -> bool {
        self.merge.as_ref().is_none_or(merge::Merge::valid)
            && match (&self.record_layout, self.record) {
                (None, None) => true,
                (Some(layout), Some([_, _, stride, _])) => layout.valid(stride),
                _ => false,
            }
            && self.request.len() <= 1024
            && self.retry_query.as_ref().is_none_or(|(index, q)| {
                // A retry may replace an Output, never add a second write or
                // switch report IDs. Keep read-only Feature retries separate.
                (1..10).contains(index)
                    && q.len() == self.request.len()
                    && q.first() == self.request.first()
                    && (self.op == Op::Feature
                        || self.op == Op::Output
                            && self.alternate.is_empty()
                            && self.sequence.is_none()
                            && self.copy.is_empty()
                            && self.unix_seconds.is_none()
                            && self.request_sum.is_none()
                            && self.request_xor.is_none()
                            && self.crc16.is_none())
            })
            && (self.op != Op::Blitzwave || matches!(self.request.as_slice(), [2 | 3]))
            && self
                .masked_echo
                .is_none_or(|[src, _, mask]| usize::from(src) < self.request.len() && mask != 0)
            && (!self.xor_report_id_optional || self.xor && self.sum.is_some_and(|s| s[0] == 1))
            && (self.op == Op::Pipe) == self.pipe.is_some()
            && self.pipe.as_ref().is_none_or(|p| p.valid())
            && self
                .unix_seconds
                .is_none_or(|i| usize::from(i) + 8 <= self.request.len())
            && self
                .fragments
                .as_ref()
                .is_none_or(|f| self.op == Op::Output && f.valid())
            && self.reads.is_none_or(|v| v > self.discard && v <= 64)
            && self.waits.len() <= 16
            && self.waits.iter().all(|v| *v <= 1000)
            && self.cycle != Some(0)
            && self.size <= 1024
            && self.min <= 1024
            && self
                .reply_crc16
                .as_ref()
                .is_none_or(|c| c.valid(self.min) && self.stop.is_empty())
            && self.confirm.as_ref().is_none_or(|(tests, delays, ms, _)| {
                valid(tests, 1)
                    && delays.len() <= 5
                    && delays.iter().all(|v| *v <= 1000)
                    && *ms <= 5000
            })
            && self.enter_delay <= 1000
            && self.enter.len() <= 1024
            && self.leave.len() <= 1024
            && valid(&self.stale, 1)
            && self.only_if_any.iter().all(|v| valid(v, index))
            && self.delay <= 1000
            && self.retry_delay <= 1000
            && self.repeat_delay.is_none_or(|ms| ms <= 1000)
            && self.ranges.iter().all(|&[_, a, b]| a <= b && b <= 255)
            && self.send_on.is_none_or(|[_, _, _, a, b]| {
                self.op == Op::Feature && a <= b && (b <= 1024 || self.same_instance)
            })
            && (1..=5000).contains(&self.timeout)
            && (1..=10).contains(&self.attempts)
            && self.accept_any.iter().all(|v| valid(v, 1))
            && self.reject_any.iter().all(|v| valid(v, 1))
            && self.copy.len() <= 16
            && self.copy.iter().all(|&[s, i, o, n]| {
                usize::from(s) < index
                    && o > 0
                    && n > 0
                    && usize::from(i) + usize::from(n) <= 1024
                    && usize::from(o) + usize::from(n) <= self.request.len()
            })
            && valid(&self.skip_if, index)
            && self
                .settle
                .as_ref()
                .is_none_or(|(_, tests)| !tests.is_empty() && valid(tests, index + 1))
            && valid(&self.only_if, index)
            && (self.op == Op::Burst) == self.burst.is_some()
            && self.burst.as_ref().is_none_or(Burst::valid)
            && valid(&self.accept, 1)
            && valid(&self.reject, 1)
            && valid(&self.abort, 1)
            && valid(&self.stop, 1)
            && self.sum.is_none_or(|[start, end, target]| {
                (start < end || self.length_at.is_some()) && end <= 1024 && target <= 1279
            })
            && (matches!(self.op, Op::Input | Op::Estimate | Op::Present)
                || !self.request.is_empty())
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
        if let Some([pos, base, mask]) = self.sequence {
            use std::sync::atomic::{AtomicU16, Ordering};
            static COUNTER: AtomicU16 = AtomicU16::new(1);
            let next = if let Some(seed) = self.seed {
                static IDS: std::sync::Mutex<std::collections::BTreeMap<u16, u16>> =
                    std::sync::Mutex::new(std::collections::BTreeMap::new());
                let mut ids = IDS.lock().ok()?;
                let v = ids.entry(seed).or_insert(seed);
                let prev = *v;
                *v = v.wrapping_add(1);
                prev
            } else {
                COUNTER.fetch_add(1, Ordering::Relaxed)
            };
            let value = base | self.cycle.map_or(next & mask, |n| 1 + next % n);
            let value = value.max(self.nonzero as u16).max(self.sequence_min);
            let width = if base | mask > 255 { 2 } else { 1 };
            q.get_mut(pos as usize..pos as usize + width)?
                .copy_from_slice(&value.to_le_bytes()[..width]);
        }
        for &[s, i, o, n] in &self.copy {
            let (i, o, n) = (i as usize, o as usize, n as usize);
            q.get_mut(o..o + n)?
                .copy_from_slice(slots.get(usize::from(s))?.get(i..i + n)?);
        }
        if let Some([a, b, out]) = self.request_xor {
            let value = q.get(a as usize..b as usize)?.iter().fold(0, |a, b| a ^ b);
            *q.get_mut(out as usize)? = value;
        }
        if let Some([start, end, out]) = self.request_sum {
            let v = q
                .get(start as usize..end as usize)?
                .iter()
                .copied()
                .fold(0u8, u8::wrapping_add);
            *q.get_mut(out as usize)? = v
        }
        if let Some([a, b, init]) = self.crc16 {
            let crc = super::special::crc16(q.get(a as usize..b as usize)?, init);
            q.get_mut(b as usize..b as usize + 2)?
                .copy_from_slice(&crc.to_be_bytes())
        }
        Some(q)
    }
    fn tag(&self, r: &[u8]) -> Option<Vec<u8>> {
        let [i, start, max, key, init] = self.tlv?;
        let start = usize::from(start);
        let i = i as usize;
        let end = start + usize::from(u16::from_le_bytes(r.get(i..i + 2)?.try_into().ok()?));
        if end > usize::from(max)
            || super::special::crc16(r.get(..end)?, init).to_be_bytes() != r.get(end..end + 2)?
        {
            return None;
        }
        let mut payload = r.get(start..end)?;
        let mut out = r.to_vec();
        let mut value = None;
        while !payload.is_empty() {
            let ty = payload[0];
            let len = usize::from(*payload.get(1)?);
            let data = payload.get(2..2 + len)?;
            if u16::from(ty) == key {
                if value.is_some() || len != 1 {
                    return None;
                }
                value = Some(data[0]);
            }
            payload = &payload[2 + len..]
        }
        out[start] = value?;
        Some(out)
    }
    fn matches_echo(&self, sent: &[u8], reply: &[u8]) -> bool {
        self.masked_echo.is_none_or(|[src, dest, mask]| {
            sent.get(usize::from(src))
                .zip(reply.get(usize::from(dest)))
                .is_some_and(|(q, a)| q & mask == a & mask)
        }) && self.echo.iter().all(|&[src, dest, len]| {
            sent.get(src as usize..src as usize + len as usize)
                .is_some_and(|bytes| {
                    reply.get(dest as usize..dest as usize + len as usize) == Some(bytes)
                })
        })
    }
    fn accepts(&self, r: &[u8]) -> bool {
        if let Some((pos, name)) = &self.ascii
            && r.get(*pos as usize..).is_none_or(|bytes| {
                !bytes
                    .iter()
                    .copied()
                    .take_while(|v| (32..127).contains(v))
                    .eq(name.bytes())
            })
        {
            return false;
        }
        if self.record.is_none() && r.len() < usize::from(self.min)
            || (self.exact && r.len() != usize::from(self.min))
        {
            return false;
        }
        if self.nonzero_from.is_some_and(|i| {
            r.get(i as usize..)
                .is_none_or(|b| b.iter().all(|v| *v == 0))
        }) || self
            .frame_length
            .is_some_and(|i| r.get(i as usize).is_none_or(|v| usize::from(*v) >= r.len()))
        {
            return false;
        }
        if let Some(i) = self.word_id
            && !matches!(r.get(i as usize..i as usize+2),Some([a,b]) if !matches!(u16::from_le_bytes([*a,*b]),0|65535))
        {
            return false;
        }
        if let Some([pos, val, index, base]) = self.conditional_length
            && r.get(pos as usize).is_some_and(|v| u16::from(*v) == val)
            && r.get(index as usize)
                .is_none_or(|v| usize::from(*v) + usize::from(base) > r.len())
        {
            return false;
        }
        if let Some([a, b, diff]) = self.length_pair
            && !r
                .get(a as usize)
                .zip(r.get(b as usize))
                .is_some_and(|(a, b)| u16::from(*a) == u16::from(*b).saturating_add(diff))
        {
            return false;
        }
        if let Some([pos, base]) = self.length_check
            && r.get(pos as usize)
                .is_none_or(|n| usize::from(*n) + usize::from(base) > r.len())
        {
            return false;
        }
        if let Some([len, base, marker]) = self.payload_end
            && r.get(usize::from(len))
                .and_then(|n| r.get(usize::from(*n) + usize::from(base)))
                != Some(&marker)
        {
            return false;
        }
        if !self.ranges.is_empty()
            && !self.ranges.iter().any(|&[pos, lo, hi]| {
                r.get(pos as usize)
                    .is_some_and(|v| (lo..=hi).contains(&u16::from(*v)))
            })
        {
            return false;
        }
        let test = |conditions: &[Condition]| {
            conditions.iter().all(|&[_, i, lo, hi, m]| {
                r.get(i as usize)
                    .is_some_and(|v| (lo..=hi).contains(&(u16::from(*v) & m)))
            })
        };
        (self.accept_any.is_empty() || self.accept_any.iter().any(|v| test(v)))
            && !self.reject_any.iter().any(|v| test(v))
            && test(&self.accept)
            && (self.reject.is_empty() || !test(&self.reject))
            && self.reply_crc16.as_ref().is_none_or(|c| c.matches(r))
            && self.sum.is_none_or(|[a, b, to]| {
                if !self.sum_bypass.is_empty() && test(&self.sum_bypass) {
                    return true;
                }
                let end = b as usize
                    + match self.length_at {
                        Some(i) => match r.get(i as usize) {
                            Some(v) => usize::from(*v),
                            None => return false,
                        },
                        None => 0,
                    };
                let Some(end) = end.checked_sub(usize::from(self.inclusive)) else {
                    return false;
                };
                if let Some([pos, val]) = self.sum_if
                    && !r.get(pos as usize).is_some_and(|b| u16::from(*b) == val)
                {
                    return r.get(end) == Some(&0);
                }
                let expected = if self.trailer {
                    r.get(end).copied()
                } else if to >= 1024 {
                    Some((to - 1024) as u8)
                } else {
                    r.get(to as usize).copied()
                };
                expected.is_some_and(|v| {
                    r.get(a as usize..end).is_some_and(|s| {
                        let sum =
                            s.iter().fold(
                                0u8,
                                |a, b| if self.xor { a ^ *b } else { a.wrapping_add(*b) },
                            );
                        sum == v
                            || self.xor_report_id_optional
                                && r.first().is_some_and(|id| sum ^ id == v)
                    })
                })
            })
    }
    fn normalize(&self, r: &[u8]) -> Vec<u8> {
        if let Some((width, tests)) = &self.window {
            return r
                .windows(usize::from(*width).max(1))
                .find(|v| matches(&[v.to_vec()], tests))
                .unwrap_or_default()
                .to_vec();
        }
        if self.tlv.is_some() {
            return self.tag(r).unwrap_or_default();
        }
        let mut v = match self.strip_id {
            Some(_) if self.exact && r.len() == usize::from(self.min) => r,
            Some(id) => r.strip_prefix(&[id]).unwrap_or(r),
            None => r,
        }
        .to_vec();
        if let Some([pos, start, stride, key]) = self.record {
            let Some(row) = self.record(&v, pos as usize, start as usize, stride as usize, key)
            else {
                return vec![];
            };
            v.truncate(start as usize);
            v.extend(row);
        }
        if let Some([pos, extra]) = self.truncate
            && let Some(n) = v.get(pos as usize)
        {
            v.truncate(usize::from(*n) + usize::from(extra))
        }
        if let Some(table) = &self.high_nibbles {
            for offset in &self.substitute {
                if let Some(x) = v.get_mut(*offset as usize) {
                    *x = (table[usize::from(*x >> 4)] << 4) | ((*x & 15) ^ self.xor_low)
                }
            }
        }
        v
    }
    fn record(
        &self,
        r: &[u8],
        pos: usize,
        start: usize,
        stride: usize,
        key: u8,
    ) -> Option<Vec<u8>> {
        let end = usize::from(*r.get(pos)?).checked_sub(2)?;
        let fmt = self.record_layout.as_ref()?;
        if end < start + stride || stride == 0 {
            return None;
        }
        let body = r.get(..end)?;
        let check = body
            .iter()
            .fold(0u16, |a, b| a.wrapping_sub(u16::from(*b)))
            .to_le_bytes();
        if r.get(end..end + 2)? != check || !(end - start).is_multiple_of(stride) {
            return None;
        }
        let matches = |row: &[u8], checks: &[[u8; 2]]| {
            checks.iter().all(|&[i, v]| row.get(i as usize) == Some(&v))
        };
        let row = body[start..]
            .chunks_exact(stride)
            .find(|r| r.get(fmt.key_at as usize) == Some(&key) && matches(r, &fmt.select))?;
        matches(row, &fmt.status).then(|| row.to_vec())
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
            Op::Input => super::meter::listening(),
            Op::Output | Op::Send | Op::Feature | Op::Get | Op::Prime => super::meter::active(),
            _ => {}
        }
        match self.op {
            Op::Output | Op::Send => {
                d.monitor_write(q).ok()?;
            }
            Op::Feature if self.send_on.is_none() => {
                if attempt == 0 || !self.send_once {
                    d.monitor_set(q).ok()?;
                }
                if let Some((n, req)) = &self.retry_query
                    && *n == attempt
                {
                    d.monitor_set(req).ok()?;
                }
            }
            _ => {}
        }
        let delay = if attempt == 0 {
            self.delay
        } else {
            self.repeat_delay.unwrap_or(self.delay)
        };
        if delay != 0 {
            thread::sleep(Duration::from_millis(delay.into()))
        }
        if self.op == Op::Send {
            return Some(vec![]);
        }
        if matches!(self.op, Op::Get | Op::Prime)
            || self.op == Op::Feature && (self.size > 0 || self.descriptor_size)
        {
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
            let n = d.monitor_get(&mut reply).ok()?;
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
    low: Vec<Condition>,
    #[serde(default)]
    charge_always: bool,
    #[serde(default)]
    unknown: bool,
    #[serde(default)]
    checked_sum: Option<u8>,
    #[serde(default)]
    asleep: bool,
    #[serde(default)]
    missing: bool,
    #[serde(default)]
    unless: Vec<Condition>,
    #[serde(default)]
    connected_via: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    levels: Vec<u8>,
    #[serde(default)]
    word: bool,
    #[serde(default)]
    invert: bool,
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
    divisor: Option<[u16; 2]>,
    #[serde(default)]
    subtract_one: bool,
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
    #[serde(default)]
    mv_unit: Option<u16>,
    #[serde(default)]
    mv_scale: Option<[u16; 2]>,
    #[serde(default)]
    voltage_range: Option<[u16; 2]>,
    #[serde(default)]
    mv_steps: Vec<[u16; 2]>,
    #[serde(default)]
    mv_charge: Option<u16>,
    #[serde(default)]
    require_mv: bool,
    #[serde(default)]
    curve: Vec<(u16, u8)>,
    #[serde(default)]
    layout: Option<u8>,
    #[serde(default)]
    repeat: bool,
    #[serde(default)]
    confirm_for: Option<u16>,
    #[serde(default)]
    floor_tenths: u8,
}
impl Field {
    fn valid(&self, n: usize) -> bool {
        self.curve.windows(2).all(|v| v[0].0 < v[1].0)
            && self.curve.iter().all(|v| v.1 <= 100)
            && self.shift < 8
            && self.divide > 0
            && self.from[1] < 1024
            && usize::from(self.from[0]) < n
            && self.mask != 0
            && self
                .connected_via
                .as_ref()
                .is_none_or(|s| matches!(s.as_str(), super::WIRELESS | super::CABLE))
            && valid(&self.unless, n)
            && self
                .voltage
                .is_none_or(|[s, h, l]| usize::from(s) < n && h < 1024 && l < 1024)
            && self.mv_steps.len() <= 256
            && self.mv_steps.windows(2).all(|x| x[0][0] < x[1][0])
            && self.mv_steps.iter().all(|v| v[1] <= 100)
            && self.levels.len() <= 256
            && self.levels.iter().all(|v| *v <= 100)
            && self.labels.len() <= 256
            && self.labels.iter().all(|s| s.len() <= 80)
            && self.label.as_ref().is_none_or(|s| {
                !s.trim().is_empty() && s.chars().count() <= 40 && !s.chars().any(char::is_control)
            })
            && self.low.iter().all(|&[s, i, _, _, m]| {
                s != self.from[0]
                    || (i != self.from[1] || m & u16::from(self.mask) == 0)
                        && !(self.word && i == self.from[1].saturating_add(1))
            })
            && [&self.when, &self.charging, &self.full, &self.low]
                .iter()
                .all(|v| valid(v, n))
    }
    fn value(&self, slots: &[Vec<u8>]) -> Option<(Reading, String)> {
        if !matches(slots, &self.when) || (!self.unless.is_empty() && matches(slots, &self.unless))
        {
            return None;
        }
        let [s, i] = self.from;
        let frame = slots.get(s as usize)?;
        if self
            .checked_sum
            .is_some_and(|x| frame.iter().copied().fold(0u8, u8::wrapping_add) != x)
        {
            return None;
        }
        if self.missing {
            return frame
                .is_empty()
                .then(|| (Reading::new(0, false).unwrap(), String::new()));
        }
        let v = ((frame.get(i as usize)? ^ if self.invert { 255 } else { 0 }) & self.mask)
            >> self.shift;
        let raw = if self.levels.is_empty() {
            v
        } else {
            *self.levels.get(v as usize)?
        };
        let raw = if self.word {
            u16::from_le_bytes([raw, *frame.get(i as usize + 1)?])
        } else {
            u16::from(raw)
        };
        let mut pct = i32::from(raw) * i32::from(self.scale) + i32::from(self.add);
        let div = if let Some([slot, pos]) = self.divisor {
            *slots.get(slot as usize)?.get(pos as usize)?
        } else {
            0
        };
        let divisor = if self.subtract_one {
            div.checked_sub(1).filter(|v| *v != 0)?
        } else if div > 0 {
            div
        } else {
            self.divide
        };
        pct /= i32::from(divisor);
        if self.clamp {
            pct = pct.clamp(0, 100)
        }
        let ch = self.charge_always || !self.charging.is_empty() && matches(slots, &self.charging);
        let mut r = Reading::new(pct.try_into().ok()?, ch)?;
        r.low = !self.low.is_empty() && matches(slots, &self.low);
        if let Some([s, h, l]) = self.voltage {
            let frame = slots.get(s as usize)?;
            let mv = if let Some(unit) = self.mv_unit {
                u16::from(*frame.get(l as usize)?).checked_mul(unit)?
            } else {
                u16::from_be_bytes([*frame.get(h as usize)?, *frame.get(l as usize)?])
            };
            let mv = match self.mv_scale {
                Some([mul, div]) => (u32::from(mv) * u32::from(mul))
                    .checked_div(u32::from(div))?
                    .try_into()
                    .ok()?,
                None => mv,
            };
            if self
                .voltage_range
                .is_none_or(|[a, b]| (a..=b).contains(&mv))
            {
                r = r.voltage(mv);
                if !self.curve.is_empty() {
                    r.percent = super::special::interpolate(mv, &self.curve);
                    if let [a, b, ..] = self.curve[..]
                        && self.floor_tenths > 0
                        && mv > a.0
                        && mv < b.0
                    {
                        let floor = f64::from(self.floor_tenths) / 10.;
                        r.percent = (floor
                            + (f64::from(b.1) - floor) * f64::from(mv - a.0) / f64::from(b.0 - a.0))
                        .round() as u8
                    }
                }
                if !self.mv_steps.is_empty() {
                    r.percent = self.mv_steps.iter().rev().find(|v| mv >= v[0])?[1] as u8;
                }
                if let Some(threshold) = self.mv_charge {
                    r.charging = mv >= threshold;
                }
            } else if self.require_mv {
                return None;
            }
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
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Flow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system: Option<Box<system::Source>>,
    pub key: String,
    name: String,
    kind: String,
    #[serde(default)]
    product_name: bool,
    #[serde(default)]
    buds: bool,
    #[serde(default)]
    listen: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wait_for_signal: Option<bool>,
    #[serde(default)]
    symbols: Option<[u16; 10]>,
    #[serde(default)]
    pooled: Option<[u16; 2]>,
    #[serde(default)]
    drain: Option<[u16; 2]>,
    #[serde(default)]
    exclude_name: Option<String>,
    #[serde(default)]
    listen_ms: Option<u16>,
    #[serde(default)]
    name_if: Option<[String; 2]>,
    #[serde(default)]
    adaptive: bool,
    #[serde(default)]
    equal_io: Vec<u16>,
    #[serde(default)]
    models16: Vec<(u16, String)>,
    #[serde(default)]
    pub(super) prefer: Option<String>,
    #[serde(default)]
    identify: Option<[u16; 4]>,
    #[serde(default)]
    cleanup: bool,
    #[serde(default)]
    pub(super) power_peer: Option<[u16; 2]>,
    #[serde(default)]
    full_text: Option<[String; 2]>,
    #[serde(default)]
    fallback: bool,
    #[serde(default)]
    require_name: Option<String>,
    #[serde(default)]
    aliases: Vec<[String; 2]>,
    #[serde(default)]
    strip_suffix: Option<String>,
    #[serde(default)]
    cache: Option<[u16; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_attempts: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) detect_keyboard: bool,
    #[serde(default)]
    sleep_on_timeout: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recheck_full_ms: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fixed_steps: bool,
    #[serde(default)]
    backoff: Option<u16>,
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
    cable_charge: Option<bool>,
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
    model_word: Option<[u16; 2]>,
    #[serde(default)]
    usages: Vec<u16>,
    #[serde(default)]
    sizes: Vec<[u16; 3]>,
    #[serde(default)]
    keyboard: Option<bool>,
    #[serde(default)]
    hide_charging: bool,
    #[serde(default)]
    detail_scale: Option<[u16; 3]>,
    #[serde(default)]
    descriptor: Option<[u16; 3]>,
    #[serde(default)]
    release: Option<u16>,
    #[serde(default)]
    path_contains: Option<String>,
    #[serde(default)]
    deadline_ms: Option<u16>,
    #[serde(default)]
    interval: Option<u16>,
    #[serde(default)]
    min_interval: u16,
    #[serde(default)]
    stable_input: bool,
    #[serde(default)]
    ranked: Option<[u16; 5]>,
    #[serde(default)]
    watch: Option<[Vec<Condition>; 2]>,
    #[serde(default)]
    budgets: Vec<u16>,
    #[serde(default)]
    stream: Option<ack::Stream>,
    #[serde(default)]
    signature: Option<signature::Signature>,
    #[serde(default)]
    cycles: u8,
    #[serde(default)]
    directory: Option<peer::Directory>,
    #[serde(default)]
    address: Option<peer::Address>,
    #[serde(default)]
    branch: Vec<Condition>,
    #[serde(default)]
    layouts: Vec<Vec<Condition>>,
    #[serde(default)]
    probe: Option<probe::Probe>,
    #[serde(default)]
    queue: Option<probe::Queue>,
    #[serde(default)]
    audio_gate: Option<(String, [u16; 7])>,
    #[serde(default)]
    audio_estimate: Option<(String, String, u16)>,
    #[serde(default)]
    pair: bool,
    #[serde(default)]
    initial_input: Option<u8>,
    #[serde(default)]
    retain_level: bool,
    #[serde(default)]
    connected_if: Vec<Condition>,
    #[serde(default)]
    trend: Option<[u16; 3]>,
    #[serde(default)]
    presence: Option<[u16; 8]>,
    #[serde(default)]
    identity_names: Vec<(Vec<Condition>, String)>,
    #[serde(default)]
    extra_page: Option<u16>,
    #[serde(default)]
    identity_from: Option<u16>,
    #[serde(default)]
    serial: Option<(u16, u16, u16, String)>,
    #[serde(default)]
    pub slots: Vec<u8>,
    #[serde(default)]
    pub retry_ping: bool,
    #[serde(default)]
    pages: Vec<u16>,
    #[serde(default)]
    busy_detail: Option<String>,
    #[serde(default)]
    bus: Option<bus::Bus>,
    #[serde(default)]
    slot_table: Option<slots::Table>,
    steps: Vec<Step>,
    fields: Vec<Field>,
}
impl Flow {
    // These fields are queried during discovery, before a device has been
    // selected. Keep their plans directly addressable in the routing index.
    pub(super) fn used_for_discovery(&self) -> bool {
        self.system.is_some()
            || self.bus.is_some()
            || self.slot_table.is_some()
            || self.signature.is_some()
            || self.prefer.is_some()
            || self.address.is_some()
    }
    // Numeric USB descriptors identify the receiver. The paired product
    // can instead be selected by its name, a slot, or a reply field.
    pub(super) fn needs_product_identity(&self) -> bool {
        self.keyboard.is_some()
            || self.require_name.is_some()
            || self.exclude_name.is_some()
            || self.name_if.is_some()
            || !self.aliases.is_empty()
            || self.model_at.is_some()
            || self.model_word.is_some()
            || self.identify.is_some()
            || self.identity_from.is_some()
            || !self.identity_names.is_empty()
            || self.bus.is_some()
            || self.slot_table.is_some()
    }

    pub(super) fn request_kind(&self) -> Option<&'static str> {
        // Only expose known categories, never user-controlled text in a reply.
        [
            "keyboard",
            "mouse",
            "headset",
            "microphone",
            "gamepad",
            "speaker",
            "phone",
            "tablet",
            "laptop",
        ]
        .into_iter()
        .find(|&kind| self.kind == kind)
    }

    fn valid_model_map(&self) -> bool {
        let Some([slot, offset]) = self.model_at else {
            return self.models.is_empty();
        };
        let mut seen = [false; 256];
        usize::from(slot) < self.steps.len()
            && offset < 1024
            && !self.models.is_empty()
            && self.models.iter().all(|(code, key, name)| {
                !std::mem::replace(&mut seen[usize::from(*code)], true)
                    && !key.trim().is_empty()
                    && !name.trim().is_empty()
            })
    }

    pub fn valid(&self) -> bool {
        let n = self.steps.len();
        (1..=16).contains(&n)
            && (self.wait_for_signal != Some(true) || self.receiver_layout())
            && self.valid_model_map()
            && (self.descriptor.is_none() || self.report_binding().is_some())
            && self.source().is_none_or(|s| s.valid(&self.steps))
            && self.directory.as_ref().is_none_or(|d| d.valid(&self.steps))
            && self.address.as_ref().is_none_or(|a| a.valid(&self.steps))
            && self.slot_table.as_ref().map_or_else(
                || self.steps.iter().all(|s| s.op != Op::Slots),
                |t| t.valid(&self.steps),
            )
            && self.bus.as_ref().map_or_else(
                || self.steps.iter().all(|s| s.op != Op::Property),
                |b| b.valid(&self.steps),
            )
            && self.interval.unwrap_or_default() >= self.min_interval
            && self.first_attempts.is_none_or(|n| {
                (1..=10).contains(&n)
                    && self
                        .cache
                        .is_some_and(|[hit, miss]| hit <= 3600 && (1..=3600).contains(&miss))
            })
            && self.interval.is_none_or(|v| (1..=3600).contains(&v))
            && self.deadline_ms.is_none_or(|ms| (1..=5000).contains(&ms))
            && self
                .recheck_full_ms
                .is_none_or(|ms| (1..=2000).contains(&ms))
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
    /// Explicit VID:PID extensions can use the same finite HID operations as
    /// installed profiles. They cannot register system providers, discover
    /// unrelated products, or point a write at a keyboard / mouse input TLC.
    pub(super) fn exact_hid(&self) -> bool {
        if !self.valid()
            || self.source().is_some()
            || !super::custom::valid_label(&self.key, 128)
            || self.key.contains('*')
            || !super::custom::valid_label(&self.name, 128)
            || self.interface.is_some_and(|n| !(-1..=255).contains(&n))
        {
            return false;
        }
        let private = |p: u16| p >= 0xff00;
        let sized = self.sizes.iter().any(|&[_, lo, hi]| lo > 0 && hi <= 4096);
        let explicit = self.page.is_some() || !self.pages.is_empty();
        // A wildcard usage is meaningful on a bounded vendor report. Never
        // accept an unconstrained usage-page AND an unbounded report.
        let vendor = self.page.iter().chain(&self.pages).copied().all(private)
            && (explicit || private(self.min_page))
            && self.extra_page.is_none_or(private);
        if vendor {
            if (!explicit || self.usages.is_empty()) && !sized {
                return false;
            }
        } else {
            // Public reports need a positive descriptor constraint plus
            // either a bounded size or a response signature. Input-only
            // devices can use the descriptor without sending any bytes.
            let input_only = self.steps.iter().all(|s| {
                s.op == Op::Input
                    && s.enter.is_empty()
                    && s.leave.is_empty()
                    && s.output_on.is_none()
            });
            if !explicit
                || self.extra_page.is_some()
                || self.page.iter().chain(&self.pages).any(|&page| {
                    matches!(page, 0 | 7 | 8)
                        || (page == 1
                            && (self.usages.is_empty()
                                || self
                                    .usages
                                    .iter()
                                    .any(|usage| matches!(usage, 1 | 2 | 6 | 7))))
                })
                || (self.usages.is_empty() && !input_only)
                || !self.sizes.iter().any(|&[_, lo, _]| lo > 0)
                || (!sized && !self.steps.iter().all(|s| !s.accept.is_empty()))
            {
                return false;
            }
        }
        self.steps.iter().all(|s| {
            matches!(
                s.op,
                Op::Input
                    | Op::Output
                    | Op::Get
                    | Op::Send
                    | Op::Feature
                    | Op::SetOutput
                    | Op::Property
                    | Op::Control
                    | Op::Slots
                    | Op::Pipe
            ) && s
                .send_on
                .is_none_or(|[page, _, _, lo, hi]| private(page) && lo > 0 && hi <= 1024)
                && s.output_on
                    .is_none_or(|[page, size]| private(page) && (1..=1024).contains(&size))
        })
    }
    pub(super) fn inherit_records(&mut self, base: &Self) {
        for (s, b) in self.steps.iter_mut().zip(&base.steps) {
            if s.record.is_some() && s.record_layout.is_none() {
                s.record_layout.clone_from(&b.record_layout);
            }
        }
    }
    pub fn compatible(&self, base: &Self) -> bool {
        // The Graphite battery mailbox relies on an exact ordered set of
        // identity checks and fixed, read-only battery fields.
        if base.fixed_steps && self.steps != base.steps {
            return false;
        }
        let mut copy = self.clone();
        copy.fields.clone_from(&base.fields);
        if let (Some(v), Some(b)) = (&mut copy.bus, &base.bus) {
            v.restore_compatible(b);
        }
        if let (Some(v), Some(b)) = (&mut copy.directory, &base.directory) {
            v.restore_compatible(b);
        }
        if let (Some(v), Some(b)) = (&mut copy.address, &base.address) {
            v.restore_compatible(b);
        }
        if let (Some(v), Some(b)) = (&mut copy.slot_table, &base.slot_table) {
            v.restore_compatible(b);
        }
        if self.deadline_ms.is_some() && base.deadline_ms.is_some() {
            copy.deadline_ms = base.deadline_ms;
        }
        copy.slots.clone_from(&base.slots);
        copy.retry_ping = base.retry_ping;
        if let (Some(src), Some(original)) = (copy.system.as_deref_mut(), base.source()) {
            src.restore_compatible(original);
        }
        if self.interval.is_some() && base.interval.is_some() {
            copy.interval = base.interval;
        }
        // Simple HID operations can be repeated or combined. Preserve the
        // collection, operation and report envelope of each approved step.
        let simple = base.source().is_none()
            && base.steps.iter().all(|s| {
                matches!(
                    s.op,
                    Op::Input | Op::Output | Op::Feature | Op::Get | Op::Send
                ) && s.fragments.is_none()
            });
        let allowed = |mut s: Step, b: &Step| {
            let restore = |dst: &mut Vec<u8>, src: &Vec<u8>| {
                if dst.len() == src.len() && dst.first() == src.first() {
                    dst.clone_from(src)
                }
            };
            restore(&mut s.enter, &b.enter);
            restore(&mut s.leave, &b.leave);
            if s.waits.len() == b.waits.len() {
                s.waits.clone_from(&b.waits)
            }
            if let Some([pos, base, mask]) = s.sequence
                && b.sequence.is_some()
                && (pos > 0 || b.sequence.is_some_and(|v| v[0] == 0))
                && usize::from(pos) + if base | mask > 255 { 2 } else { 1 } <= s.request.len()
            {
                s.sequence = b.sequence
            }
            restore(&mut s.alternate, &b.alternate);
            // Output retryQuery used to be inert. Never activate arbitrary
            // bytes saved in an older override, even with the same report ID.
            if s.op == Op::Output && b.retry_query.is_some() {
                if s.request != b.request || s.retry_query != b.retry_query {
                    return false;
                }
            } else if let (Some((a, req)), Some((index, base_req))) =
                (&mut s.retry_query, &b.retry_query)
                && a == index
            {
                restore(req, base_req)
            }
            if s.reads.is_some() && b.reads.is_some() {
                s.reads = b.reads;
            }
            s.retry_delay = b.retry_delay;
            s.enter_delay = b.enter_delay;
            s.repeat_delay = b.repeat_delay;
            s.only_if_any.clone_from(&b.only_if_any);
            s.accept_any.clone_from(&b.accept_any);
            s.reject_any.clone_from(&b.reject_any);
            s.abort.clone_from(&b.abort);
            s.stop.clone_from(&b.stop);
            s.stale.clone_from(&b.stale);
            s.confirm.clone_from(&b.confirm);
            s.sum = b.sum;
            if s.min >= b.min {
                s.min = b.min;
            }
            if s.record.is_some() && b.record.is_some() {
                s.record = b.record;
                s.record_layout.clone_from(&b.record_layout);
            }
            if s.fragments
                .as_ref()
                .zip(b.fragments.as_ref())
                .is_some_and(|(f, t)| {
                    f.next.len() == t.next.len() && f.next.first() == t.next.first()
                })
            {
                s.fragments.clone_from(&b.fragments);
            }
            s.timeout = b.timeout;
            s.delay = b.delay;
            s.attempts = b.attempts;
            s.accept.clone_from(&b.accept);
            s.reject.clone_from(&b.reject);
            s.only_if.clone_from(&b.only_if);
            s.skip_if.clone_from(&b.skip_if);
            s.copy.clone_from(&b.copy);
            let framed = base
                .source()
                .is_none_or(|src| src.serial.is_some() || src.transport == "gatt");
            if s.request.len() == b.request.len()
                && (!framed || s.request.first() == b.request.first())
            {
                s.request.clone_from(&b.request);
            }
            s == *b
        };
        if simple {
            if !self
                .steps
                .iter()
                .all(|s| base.steps.iter().any(|b| allowed(s.clone(), b)))
            {
                return false;
            }
        } else if self.steps.len() != base.steps.len()
            || !self
                .steps
                .iter()
                .zip(&base.steps)
                .all(|(s, b)| allowed(s.clone(), b))
        {
            return false;
        }
        copy.steps.clone_from(&base.steps);
        copy == *base && self.valid()
    }
    fn alias(&self, raw: &str) -> Option<&str> {
        let name = raw.to_ascii_lowercase();
        let name = self
            .strip_suffix
            .as_deref()
            .and_then(|suffix| name.strip_suffix(suffix))
            .unwrap_or(&name);
        self.aliases
            .iter()
            .find(|[key, _]| key.eq_ignore_ascii_case(name))
            .map(|[_, value]| value.as_str())
    }
    /// A signature flow without an exact interface can be reviewed for another
    /// PID using the same declared pages, usages and report lengths.
    pub(super) fn signature_layout(&self, page: u16, usage: u16, sizes: [u16; 3]) -> bool {
        self.signature.is_some()
            && self.interface.is_none()
            && self.pages.contains(&page)
            && self.usages.contains(&usage)
            && !self.sizes.is_empty()
            && self
                .sizes
                .iter()
                .all(|&[i, a, b]| sizes.get(i as usize).is_some_and(|v| (a..=b).contains(v)))
    }
    pub(super) fn address_matches(&self, pid: u16) -> bool {
        self.address.as_ref().is_some_and(|a| a.allows(pid))
    }
    /// A vendor-wide flow can suggest a protocol, never a specific product.
    /// Keep the report bounds and preferred-collection policy of the reader.
    pub(super) fn family_candidate(
        &self,
        pid: u16,
        c: &super::RequestInterface,
        all: &[super::RequestInterface],
    ) -> bool {
        let matches = |row: &super::RequestInterface| {
            let (i, o, f) = row.sizes;
            self.matches_layout(row.iface, row.page, row.usage, [i, o, f])
        };
        self.page.is_some_and(|page| page >= 0xff00)
            && !self.usages.is_empty()
            && self.sizes.iter().any(|&[_, min, _]| min > 0)
            && !self.external()
            && matches(c)
            && self.address.as_ref().is_none_or(|address| {
                address.selects(pid, c.usage, |preferred| {
                    all.iter().any(|row| row.usage == preferred && matches(row))
                })
            })
    }
    // For recovering a personal rule, never infer its collection from a
    // wildcard, a system provider, or a different usage of the same receiver.
    pub(super) fn declares_collection(&self, page: u16, usage: u16) -> bool {
        self.source().is_none()
            && !self.used_for_discovery()
            && (self.page.is_some() || !self.pages.is_empty())
            && self.page.is_none_or(|p| p == page)
            && (self.pages.is_empty() || self.pages.contains(&page))
            && (page >= self.min_page || self.extra_page == Some(page))
            && self.usages.contains(&usage)
    }
    fn matches_layout(&self, iface: i32, page: u16, usage: u16, sizes: [u16; 3]) -> bool {
        (self.equal_io.is_empty() || sizes[0] == sizes[1] && self.equal_io.contains(&sizes[0]))
            && (self.pages.is_empty() || self.pages.contains(&page))
            && (page >= self.min_page || self.extra_page == Some(page))
            && self.page.is_none_or(|x| x == page)
            && (self.usages.is_empty() || self.usages.contains(&usage))
            && self.interface.is_none_or(|x| x == iface)
            && self
                .sizes
                .iter()
                .all(|&[i, a, b]| sizes.get(i as usize).is_some_and(|v| (a..=b).contains(v)))
    }

    /// The request form contains only numeric collection data. A match cannot
    /// establish a product string, sibling report, or bidirectional report ID.
    pub(super) fn request_layout(
        &self,
        c: &super::RequestInterface,
        release: Option<u16>,
    ) -> Option<bool> {
        let page = self.page?;
        if (page < 0xff00 && page != 0x008c)
            || self.usages.is_empty()
            || !self.sizes.iter().any(|&[_, lo, _]| lo > 0)
            || self.used_for_discovery()
            || self.external()
        {
            return None;
        }
        let (input, output, feature) = c.sizes;
        if !self.matches_layout(c.iface, c.page, c.usage, [input, output, feature]) {
            return Some(false);
        }
        if let Some(required) = self.release
            && required != release?
        {
            return Some(false);
        }
        // A variable-size flow cannot prove a match. It can still rule out
        // unrelated collections on a composite receiver before an exact
        // alternative is evaluated, regardless of interface order.
        (self.sizes.iter().all(|[_, lo, hi]| lo == hi)
            && !self.needs_product_identity()
            && self.path_contains.is_none()
            && self.bluetooth.is_none()
            && self.descriptor.is_none()
            && self.directory.is_none()
            && self.probe.is_none()
            && self.presence.is_none()
            && self.power_peer.is_none()
            && self.audio_gate.is_none()
            && self
                .steps
                .iter()
                .all(|s| s.send_on.is_none() && s.output_on.is_none() && s.burst.is_none()))
        .then_some(true)
    }

    fn accepts(&self, api: &HidApi, info: &DeviceInfo, sizes: [u16; 3]) -> bool {
        if !self.matches_layout(
            info.interface_number(),
            info.usage_page(),
            info.usage(),
            sizes,
        ) {
            return false;
        }
        if self
            .exclude_name
            .as_ref()
            .is_some_and(|v| super::product(info, "").to_ascii_lowercase().contains(v))
            || !self.aliases.is_empty() && self.alias(&super::product(info, "")).is_none()
            || self
                .require_name
                .as_ref()
                .is_some_and(|v| info.product_string() != Some(v.as_str()))
            || self.directory.as_ref().is_some_and(|v| {
                !info
                    .path()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&format!("&col{:02}#", v.collection))
            })
            || self.bluetooth.is_some_and(|x| {
                x != (matches!(info.bus_type(), hidapi::BusType::Bluetooth) || sizes[0] > 64)
            })
        {
            return false;
        }
        if self.release.is_some_and(|v| v != info.release_number())
            || self.path_contains.as_ref().is_some_and(|s| {
                !info
                    .path()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(s)
            })
        {
            return false;
        }
        if let Some(keyboard) = self.keyboard {
            let receiver = super::discovery::Receiver::new(api, info);
            let Some(inputs) =
                receiver.inputs(|pair| pair == (1, 6) || keyboard && matches!(pair, (1, 4 | 5)))
            else {
                return false;
            };
            let has = |u| inputs.contains(&(1, u));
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
    pub fn voltage_field(&self) -> bool {
        self.fields.iter().any(|f| f.voltage.is_some())
    }
    pub fn external(&self) -> bool {
        matches!(self.steps[0].op, Op::Call | Op::Register)
    }
    pub fn call(
        &self,
        legacy: bool,
        mut send: impl FnMut(&[u8], u64) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        if !self.external() || legacy != (self.steps[0].op == Op::Register) {
            return None;
        }
        self.execute(|s, q, _, accept| {
            if s.delay > 0 {
                thread::sleep(Duration::from_millis(s.delay.into()));
            }
            let data = send(q, s.timeout.into())?;
            accept(&data).then_some(data)
        })
    }
    #[cfg(test)]
    pub(super) fn simulate(&self, r: &[u8]) -> Option<(Vec<u8>, Device)> {
        let mut sent = Vec::new();
        let device = self.execute(|_, q, _, accept| {
            sent = q.to_vec();
            accept(r).then(|| r.to_vec())
        })?;
        Some((sent, device))
    }
    #[cfg(test)]
    pub(super) fn decode_echo(&self, make: impl Fn(&[u8]) -> Vec<u8>) -> Option<Device> {
        self.execute(|_, q, _, accept| {
            let r = make(q);
            accept(&r).then_some(r)
        })
    }
    #[cfg(test)]
    pub(super) fn decode_samples(&self, samples: &[Vec<u8>]) -> Option<Device> {
        let mut it = samples.iter();
        self.execute(|s, _, _, accept| {
            let v = it.next()?;
            (s.op == Op::Send || accept(v)).then(|| v.clone())
        })
    }
    fn execute<'a>(
        &'a self,
        exchange: impl FnMut(&'a Step, &[u8], u8, &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        self.execute_at(0, exchange)
    }
    // Match the step that actually supplies a level or voltage. A final ACK,
    // link confirmation or identity lookup is not a battery measurement.
    fn query_stage(&self, index: usize) -> Stage {
        if self
            .directory
            .as_ref()
            .is_some_and(|d| d.scan_step == index)
        {
            Stage::Directory
        } else if self.fields.iter().any(|f| {
            !f.missing
                && !f.offline
                && !f.asleep
                && !f.unknown
                && (usize::from(f.from[0]) == index
                    || f.voltage.is_some_and(|[s, _, _]| usize::from(s) == index))
        }) {
            Stage::Measurement
        } else {
            Stage::Other
        }
    }
    fn execute_at<'a>(
        &'a self,
        receiver_slot: u8,
        exchange: impl FnMut(&'a Step, &[u8], u8, &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        let endpoint = self
            .steps
            .iter()
            .any(|s| s.settle.is_some())
            .then(super::traffic::current_endpoint)
            .flatten();
        self.execute_in(
            endpoint.as_ref().map(|(path, slot)| (path.as_str(), *slot)),
            receiver_slot,
            std::time::Instant::now,
            exchange,
        )
    }
    fn execute_in<'a>(
        &'a self,
        endpoint: Option<(&str, u8)>,
        receiver_slot: u8,
        clock: impl Fn() -> std::time::Instant,
        mut exchange: impl FnMut(&'a Step, &[u8], u8, &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        let end = self
            .deadline_ms
            .map(|ms| clock() + Duration::from_millis(ms.into()));
        let mut link = settle::Session::new(self, endpoint, &clock);
        let mut slots: Replies = Vec::new();
        let mut framing = None;
        for (i, step) in self.steps.iter().enumerate() {
            // A previous status report may both arm recovery and skip the
            // battery request. Remember it even when no request is needed.
            if let Some(waiting) = link.observe(i, step, &slots) {
                return Some(waiting);
            }
            if !matches(&slots, &step.only_if)
                || !step.only_if_any.is_empty()
                    && !step.only_if_any.iter().any(|t| matches(&slots, t))
                || step.skip_any.iter().any(|v| matches(&slots, v))
                || step.skip_cable && self.cable(&slots)
                || !step.skip_if.is_empty() && matches(&slots, &step.skip_if)
            {
                slots.push(Vec::new());
                continue;
            }
            let q = step.build(&slots)?;
            let _stage = traffic::stage(self.query_stage(i));
            let last = i + 1 == self.steps.len();
            let accept = |sent: &[u8], raw: &[u8]| {
                // Nibble substitution maps a zero-filled command echo to
                // nonzero data. Filter the wire payload before decoding.
                if step.high_nibbles.is_some()
                    && step.nonzero_from.is_some_and(|i| {
                        raw.get(i as usize..)
                            .is_none_or(|b| b.iter().all(|x| *x == 0))
                    })
                {
                    return false;
                }
                let transformed;
                let r = if step.window.is_some()
                    || step.tlv.is_some()
                    || step.truncate.is_some()
                    || step.record.is_some()
                    || step.strip_id.is_some()
                    || step.high_nibbles.is_some()
                {
                    transformed = step.normalize(raw);
                    &transformed[..]
                } else {
                    raw
                };
                if !step.matches_echo(sent, r) {
                    return false;
                }
                (!step.stop.is_empty() && matches(&[r.to_vec()], &step.stop))
                    || step.accepts(r)
                        && (!last || {
                            let mut copy = slots.clone();
                            copy.push(r.to_vec());
                            self.fields.iter().any(|f| f.value(&copy).is_some())
                        })
            };
            let mut send = |packet: &[u8]| {
                let retry =
                    |r: &[u8]| !step.retry_on.is_empty() && matches(&[r.to_vec()], &step.retry_on);
                for a in 0..step.attempts {
                    if !super::traffic::inventory_live()
                        || crate::hid::traffic::denied()
                        || end.is_some_and(|end| clock() >= end)
                    {
                        return None;
                    }
                    // A renewed request ID must also be the one checked by the echo gate.
                    let revised;
                    let sent = if step.op == Op::Output
                        && let Some((index, retry)) = &step.retry_query
                        && a > 0
                        && a == *index
                    {
                        retry.as_slice()
                    } else if step.renew_sequence && a > 0 {
                        revised = step.build(&slots)?;
                        revised.as_slice()
                    } else {
                        packet
                    };
                    // Check echoes against exactly what is sent, including the
                    // child address. A cached directory always belongs to slot 0.
                    let addressed;
                    let sent = if let Some(table) = &self.slot_table {
                        addressed = table.addressed(i, receiver_slot, sent)?;
                        &addressed[..]
                    } else {
                        sent
                    };
                    match super::traffic::attempt(a > 0, || {
                        exchange(step, sent, a, &|r| retry(r) || accept(sent, r))
                    }) {
                        Some(r) if !retry(&r) => return Some(r),
                        // An explicit retry predicate permits only matching replies.
                        None if !step.retry_on.is_empty() => return None,
                        _ => {}
                    }
                }
                None
            };
            let r = if step.alternate.is_empty() || self.signature.is_some() {
                send(&q)
            } else {
                let mut value = None;
                for alt in [false, true] {
                    if framing.is_some_and(|v| v != alt) {
                        continue;
                    }
                    value = send(if alt { &step.alternate } else { &q });
                    if value.is_some() {
                        framing = Some(alt);
                        break;
                    }
                }
                value
            };
            let r = if step.optional {
                r.unwrap_or_default()
            } else {
                r?
            };
            let r = if step.window.is_some()
                || step.tlv.is_some()
                || step.truncate.is_some()
                || step.record.is_some()
                || step.strip_id.is_some()
                || step.high_nibbles.is_some()
            {
                step.normalize(&r)
            } else {
                r
            };
            if !step.stop.is_empty() && matches(std::slice::from_ref(&r), &step.stop) {
                return None;
            }
            if !step.abort.is_empty() && matches(std::slice::from_ref(&r), &step.abort) {
                return None;
            }
            if !matches(std::slice::from_ref(&r), &step.require) {
                return None;
            }
            if !r.is_empty()
                && !matches!(step.op, Op::Send | Op::Prime)
                && (step.stale.is_empty() || !matches(std::slice::from_ref(&r), &step.stale))
                && (step.defer.is_empty() || !matches(std::slice::from_ref(&r), &step.defer))
            {
                traffic::stage_reply();
            }
            slots.push(r);
            if let Some(waiting) = link.observe(i, step, &slots) {
                return Some(waiting);
            }
        }
        let wired = self.cable(&slots);
        let (field, (mut value, label)) = self
            .fields
            .iter()
            .find_map(|f| f.value(&slots).map(|r| (f, r)))?;
        if !self.cable_if.is_empty() && wired && self.cable_charge.unwrap_or(true) {
            value.charging = true
        }
        let mut d = value.device(self.key.clone(), &self.name, &self.kind, wired);
        if let Some((s, i, n, prefix)) = &self.serial
            && let Some(bytes) = slots
                .get(*s as usize)
                .and_then(|r| r.get(*i as usize..*i as usize + *n as usize))
            && bytes.iter().any(|v| *v != 0)
            && bytes.iter().any(|v| *v != 255)
        {
            d.key = format!("{prefix}{}", super::opaque(bytes));
        }
        if let Some(v) = &field.connected_via {
            d.via.clone_from(v);
        }
        if !self.connected_if.is_empty() {
            d.connected = matches(&slots, &self.connected_if)
        }
        if field.asleep {
            d.asleep = true;
        }
        if field.unknown || field.asleep {
            d.percent = -1;
        }
        if field.offline {
            d.connected = false;
            d.percent = -1;
            d.charging = false;
        }
        if let Some([s, i]) = self.model_word {
            let id = slots.get(s as usize)?.get(i as usize..i as usize + 2)?;
            let (prefix, _) = d.key.rsplit_once(':')?;
            d.key = format!("{prefix}:{:04X}", u16::from_le_bytes([id[0], id[1]]));
        }
        if let Some([s, i]) = self.model_at {
            let id = *slots.get(s as usize)?.get(i as usize)?;
            if let Some((_, key, name)) = self.models.iter().find(|v| v.0 == id) {
                d.key.clone_from(key);
                d.name.clone_from(name)
            } else if self.models.iter().any(|(_, _, name)| *name == self.name) {
                // A per-model default is not a generic fallback. In particular,
                // an edited predicate must not attribute an unknown response
                // to the first named child.
                return None;
            }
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
        if let Some((_, name)) = self
            .identity_names
            .iter()
            .find(|(test, _)| matches(&slots, test))
        {
            d.name.clone_from(name)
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
        d.detail
            .clone_from(field.note.as_ref().unwrap_or(&self.detail));
        for f in &self.fields {
            if !field.offline
                && let Some(name) = &f.label
                && let Some((battery, level)) = f.value(&slots)
            {
                d.batteries.push(crate::Component {
                    name: name.clone(),
                    low_signal: battery.low,
                    millivolts: battery.mv.into(),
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
        if let Some([slot, offset, max]) = self.detail_scale {
            let value = u16::from(*slots.get(slot as usize)?.get(offset as usize)?).min(max);
            d.detail = format!("{} mV · {value}/{max}", d.millivolts);
            if d.charging {
                d.level = "Charging".into()
            }
        }
        if d.full
            && let Some([level, detail]) = &self.full_text
        {
            d.level.clone_from(level);
            d.detail.clone_from(detail);
        }
        if !d.batteries.is_empty() {
            d.battery_summary = if self.pair {
                crate::BatterySummary::Pair
            } else if self.buds {
                crate::BatterySummary::Buds
            } else {
                crate::BatterySummary::FirstLowest
            };
            d.summarize_batteries()
        }
        Some(link.finish(d))
    }
}
fn start_control(
    info: &DeviceInfo,
    previous: Option<std::os::windows::io::OwnedHandle>,
    q: &[u8],
    size: u16,
) -> Option<std::os::windows::io::OwnedHandle> {
    use crate::windows_devices::pnp::open_raw as open;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::HidD_SetFeature,
        Foundation::{GENERIC_READ, GENERIC_WRITE},
    };
    let path = info.path().to_str().ok()?;
    let attempt = |access| {
        crate::hid::access::opening(
            (info.vendor_id(), info.product_id()),
            || open(path, access),
            Option::is_none,
        )?
    };
    let handle = previous
        .or_else(|| attempt(GENERIC_READ | GENERIC_WRITE))
        .or_else(|| attempt(0))?;
    let mut buf = vec![0; usize::from(size)];
    buf.get_mut(..q.len())?.copy_from_slice(q);
    // SAFETY: the feature buffer covers the selected report size and stays
    // alive with the handle across each synchronous call. On a shared
    // keyboard/mouse receiver only a feature-only handle may be available.
    super::meter::active();
    crate::hid::traffic::io(true).then_some(())?;
    if !unsafe {
        HidD_SetFeature(
            handle.as_raw_handle(),
            buf.as_mut_ptr().cast(),
            u32::from(size),
        )
    } {
        return None;
    }
    Some(handle)
}
fn control(api: &HidApi, info: &DeviceInfo, flow: &Flow, feature: u16) -> Option<Device> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetFeature;
    if !super::traffic::reserve() {
        return None;
    }
    super::session::control(info, api, |handle| {
        let mut failed = false;
        let result = flow.execute(|s, q, attempt, accept| {
            let size = s.control_size(feature)?;
            if attempt == 0 {
                *handle = start_control(info, handle.take(), q, size);
            }
            let h = handle.as_ref()?;
            thread::sleep(Duration::from_millis(s.delay.into()));
            let mut buf = vec![0; size.into()];
            buf[0] = *q.first()?;
            // SAFETY: selected report size and allocation agree, h lives across all retries.
            crate::hid::traffic::io(false).then_some(())?;
            if !unsafe { HidD_GetFeature(h.as_raw_handle(), buf.as_mut_ptr().cast(), size.into()) }
            {
                failed = true;
                return None;
            }
            (s.vendor_matches(&buf, info.vendor_id()) && accept(&buf)).then_some(buf)
        });
        if failed {
            handle.take();
        }
        result
    })
}
// A fallback may itself be the first matching collection. Its step attempts
// already cover retries, so only distinct routes can follow it.
fn alternatives<'a>(flows: &'a [Flow], selected: &'a Flow) -> impl Iterator<Item = &'a Flow> {
    flows
        .iter()
        .filter(move |other| other.fallback && !std::ptr::eq(*other, selected))
}
pub(super) fn poll(api: &HidApi, info: &DeviceInfo, flows: &[Flow]) -> Option<Device> {
    let (i, o, f) = lengths(info)?;
    let mut adjusted;
    let flows = if flows.iter().any(|flow| flow.key.ends_with(":*")) {
        adjusted = flows.to_vec();
        for flow in &mut adjusted {
            if flow.key.ends_with(":*") {
                flow.key.pop();
                flow.key.push_str(&format!("{:04X}", info.product_id()));
            }
            for step in &mut flow.steps {
                if let Some((pid, cond)) = &step.also_accept
                    && *pid == info.product_id()
                {
                    step.accept_any.push(cond.clone())
                }
            }
        }
        &adjusted[..]
    } else {
        flows
    };
    let flow = flows
        .iter()
        .take(if flows.first()?.probe.is_some() {
            1
        } else {
            flows.len()
        })
        .find(|v| {
            v.slot_table.is_none()
                && v.bus.is_none()
                && !v.external()
                && v.accepts(api, info, [i, o, f])
        })?;
    if super::playstation::bluetooth_pad(info)
        && flow.steps.len() == 1
        && flow.steps[0].op == Op::Input
    {
        let mut d = super::playstation::poll(api, info, f, |r| flow.receive(r)).unwrap_or_else(
            |connected| Device {
                key: flow.key.clone(),
                name: flow.name.clone(),
                kind: flow.kind.clone(),
                via: "Bluetooth".into(),
                connected,
                grace_sec: flow.grace.unwrap_or_default(),
                ..Device::default()
            },
        );
        if flow.path {
            d.key.push_str(&super::opaque(info.path().to_bytes()))
        }
        return Some(d);
    }
    if let Some(v) = &flow.signature {
        return v.run(api, info, flow);
    }
    if flow.cycles > 1 {
        return (0..flow.cycles).find_map(|_| run(api, info, flow, o, f));
    }
    if let Some(v) = &flow.directory {
        return v.run(api, info, flow);
    }
    if let Some(v) = &flow.address {
        return v.run(api, info, flow);
    }
    if let Some(probe) = &flow.probe {
        return probe.run(api, info, flows, f);
    }
    if flow.adaptive {
        return sessions::select(api, info, flows, [i, o, f]);
    }
    interval::poll(api, info, flow, flows, || {
        if let Some(sec) = flow.backoff {
            return super::vendor::scheduled(info, sec.into(), || run(api, info, flow, o, f));
        }
        let read = || {
            run(api, info, flow, o, f).or_else(|| {
                alternatives(flows, flow)
                    .filter(|other| other.accepts(api, info, [i, o, f]))
                    .find_map(|other| run(api, info, other, o, f))
            })
        };
        if flow.cache.is_some() {
            cache::poll(super::identity::cache_key(info), flow, read)
        } else {
            read()
        }
    })
}
#[derive(Default)]
struct Observations {
    name: Option<String>,
    trend: super::special::Trend,
    retries: super::session::RetryPacing,
}

static OBSERVED: super::attached::Attached<Observations> = super::attached::Attached::new();

pub(super) fn sync_receivers(api: &HidApi, present: impl Fn(&String) -> bool) {
    audio::sync_receivers(api);
    OBSERVED.sync(&present);
    signature::sync(&present);
    pipes::sync(&present);
    interval::sync(&present);
    peer::sync(&present);
    settle::sync(&present);
    presence::sync(&present);
    cache::sync(&present);
    sample::sync(present);
}

fn keyboard_only(collections: impl Iterator<Item = (u16, u16)>) -> bool {
    let mut keyboard = false;
    for pair in collections {
        match pair {
            (1, 6) => keyboard = true,
            (1, 2 | 4 | 5) | (0x0d, 5) => return false,
            _ => {}
        }
    }
    keyboard
}
// Certain receivers temporarily forward commands. Never leave the route open on a timeout.
struct RouteGuard<'a> {
    device: &'a HidDevice,
    release: &'a [u8],
    delay: u16,
}
impl RouteGuard<'_> {
    fn release(&mut self) {
        if !self.release.is_empty() {
            let _ = self.device.monitor_write(self.release);
            thread::sleep(Duration::from_millis(self.delay.into()));
            self.release = &[];
        }
    }
}
impl Drop for RouteGuard<'_> {
    fn drop(&mut self) {
        self.release()
    }
}
// A composite device can expose several HID collections with identical
// page/usage and lengths but distinct report IDs. A complete descriptor can
// rule out a collection for this inventory. It must never authorize a send.
#[derive(Default)]
pub(super) struct ReportIds {
    duplex: IdSet,
    single_feature: Option<u8>,
}

#[derive(Default)]
struct IdSet([u64; 4]);

impl IdSet {
    fn insert(&mut self, id: u8) {
        self.0[usize::from(id / 64)] |= 1u64 << (id % 64);
    }

    fn contains(&self, id: u8) -> bool {
        self.0[usize::from(id / 64)] & (1u64 << (id % 64)) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReportBinding {
    Duplex(u8),
    SingleFeature(u8),
}

impl Flow {
    // An explicit descriptor guard on a Feature read is stricter than
    // matching a report length. Do not guess between neighbouring APIs.
    fn report_binding(&self) -> Option<ReportBinding> {
        let [id, _, _] = self.descriptor?;
        let id = u8::try_from(id).ok()?;
        if self.steps.iter().all(|step| step.op == Op::Feature) {
            self.steps
                .iter()
                .all(|step| {
                    step.request.first() == Some(&id)
                        && step.send_on.is_none()
                        && step.alternate.first().is_none_or(|&other| other == id)
                        && step
                            .retry_query
                            .as_ref()
                            .is_none_or(|(_, q)| q.first() == Some(&id))
                })
                .then_some(ReportBinding::SingleFeature(id))
        } else {
            Some(ReportBinding::Duplex(id))
        }
    }
}

impl ReportIds {
    fn contains(&self, binding: ReportBinding) -> bool {
        match binding {
            ReportBinding::Duplex(id) => self.duplex.contains(id),
            ReportBinding::SingleFeature(id) => self.single_feature == Some(id),
        }
    }
    fn excluded(meta: Option<&super::discovery::Descriptor>, report: ReportBinding) -> bool {
        meta.and_then(|d| d.report_ids.get())
            .is_some_and(|ids| !ids.contains(report))
    }

    fn check_live(
        meta: Option<&super::discovery::Descriptor>,
        report: ReportBinding,
        raw: &[u8],
    ) -> bool {
        let Some(ids) = Self::parse(raw) else {
            return false;
        };
        let matched = ids.contains(report);
        if let Some(d) = meta {
            let _ = d.report_ids.set(ids);
        }
        matched
    }

    // Inspect HID short items, ignoring identifiers inside payloads. Global
    // Push/Pop saves the report ID. Constant padding is not a data channel.
    fn parse(mut data: &[u8]) -> Option<Self> {
        let (mut input, mut output) = (IdSet::default(), IdSet::default());
        let mut feature = None;
        let mut ambiguous = false;
        let mut id = 0;
        let mut stack = Vec::new();
        if data.is_empty() {
            return None;
        }
        while let Some((&item, rest)) = data.split_first() {
            let n = [0, 1, 2, 4][usize::from(item & 3)];
            let payload = rest.get(..n)?;
            match item {
                0xfe => return None,
                0x85 if payload[0] != 0 => id = payload[0],
                0x84..=0x87 => return None,
                0xa4 => stack.push(id),
                0xb4 => id = stack.pop()?,
                0x81..=0x83 if payload[0] & 1 == 0 => input.insert(id),
                0x91..=0x93 if payload[0] & 1 == 0 => output.insert(id),
                0xb1..=0xb3 if payload[0] & 1 == 0 => {
                    ambiguous |= feature.is_some_and(|other| other != id);
                    feature = Some(id);
                }
                _ => {}
            }
            data = &rest[n..];
        }
        if !stack.is_empty() {
            return None;
        }
        Some(Self {
            duplex: IdSet(std::array::from_fn(|i| input.0[i] & output.0[i])),
            single_feature: if ambiguous { None } else { feature },
        })
    }
}

#[cfg(test)]
fn input_output_descriptor(report: u8, data: &[u8]) -> bool {
    ReportIds::parse(data).is_some_and(|ids| ids.contains(ReportBinding::Duplex(report)))
}

// A change in power source does not provide a new battery level.
struct RetainedLevel {
    received: std::time::Instant,
    timestamp: i64,
    percent: i32,
}
impl RetainedLevel {
    fn new(percent: i32) -> Self {
        Self {
            received: std::time::Instant::now(),
            timestamp: chrono::Utc::now().timestamp(),
            percent,
        }
    }
    fn restore(&self, row: &mut Device, ttl: u32) {
        if row.connected && !row.asleep && self.received.elapsed().as_secs() < ttl.into() {
            row.percent = self.percent;
            row.cached_at = Some(self.timestamp);
        }
    }
}
fn run(api: &HidApi, info: &DeviceInfo, flow: &Flow, o: u16, f: u16) -> Option<Device> {
    if let Some(opts) = &flow.audio_estimate {
        return audio::estimate(flow, opts);
    }
    if let Some(opts) = &flow.audio_gate {
        return audio::gate(info, flow, opts, || transaction(api, info, flow, o, f));
    }
    if let Some(ms) = flow.recheck_full_ms {
        return sample::recheck_full(super::identity::cache_key(info), flow, ms, || {
            transaction(api, info, flow, o, f)
        });
    }
    transaction(api, info, flow, o, f)
}
fn transaction(api: &HidApi, info: &DeviceInfo, flow: &Flow, o: u16, f: u16) -> Option<Device> {
    super::traffic::check_deadline()?;
    if let Some(p) = flow.presence {
        return presence::run(api, info, flow, p);
    }
    if let Some(m) = &flow.steps[0].merge
        && m.channels.is_some()
    {
        return m.multi(api, info, flow);
    }
    if let Some(options) = flow.pooled {
        let mut d = sessions::pooled(api, info, flow, options)?;
        if flow.product_name {
            d.name = super::product(info, &d.name)
        }
        return Some(d);
    }
    if flow.steps[0].op == Op::Present {
        return flow.execute(|_, _, _, _| Some(vec![1]));
    }
    if flow.steps[0].op == Op::Blitzwave {
        let dev = crate::hid::access::open(info, api).ok()?;
        return flow.execute(|step, q, _, accept| {
            scuf::read(&dev, o, q[0], step.timeout).filter(|r| accept(r))
        });
    }
    if flow.listen {
        let mut confirm = sample::Confirm::default();
        let mut symbols = sessions::Symbols::default();
        let key = engine::key((info.vendor_id(), info.product_id()));
        let (index, show_receiver) = engine::with_config(&key, |cfg| {
            let index = cfg.flows.iter().position(|v| v == flow)?;
            let show = flow.show_receiver(cfg)
                && !matches!(info.bus_type(), hidapi::BusType::Bluetooth)
                && !engine::snapshot().shared.contains_key(&key);
            Some((index, show))
        })?;
        let mut last: Option<RetainedLevel> = None;
        let ttl = flow.listen_ttl();
        let peer = flow.power_peer.map(|[v, p]| {
            api.device_list()
                .any(|dev| dev.vendor_id() == v && dev.product_id() == p)
        });
        let mut d = super::events::configured(
            api,
            info,
            super::events::ListenerOptions {
                first_ms: flow.listen_wait_ms(show_receiver, super::power::async_delivery()),
                initial: flow.initial_input,
                ttl,
                peer,
            },
            || show_receiver.then(|| flow.silent_receiver()),
            move |r| {
                engine::with_config(&key, |cfg| {
                    let selected = cfg.flows.get(index).filter(|f| f.listen)?;
                    if selected.stable_input {
                        return confirm.feed(selected, r);
                    }
                    let data;
                    let frame = if let Some(format) = selected.symbols {
                        data = symbols.consume(format, r)?;
                        &data[..]
                    } else {
                        r
                    };
                    let mut d = selected
                        .execute(|_, _, _, accept| accept(frame).then(|| frame.to_vec()))?;
                    if selected.retain_level {
                        if !d.connected {
                            last = None;
                        } else if d.live() {
                            last = Some(RetainedLevel::new(d.percent));
                        } else if let Some(level) = &last {
                            let grace = d.grace_sec;
                            level.restore(&mut d, grace);
                        }
                    }
                    Some(d)
                })
            },
        )?;
        if flow.product_name {
            d.name = super::product(info, &d.name)
        }
        return Some(d);
    }
    if flow.steps[0].op == Op::Pipe {
        return pipes::read(api, info, flow);
    }
    if flow.steps[0].op == Op::Control {
        return control(api, info, flow, f);
    }
    if let Some([_, min_in, min_out]) = flow.descriptor
        && (lengths(info)?.0 < min_in || o < min_out)
    {
        return (!info
            .path()
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("&col"))
        .then(|| Device {
            key: flow.key.clone(),
            name: flow.name.clone(),
            kind: flow.kind.clone(),
            via: super::CABLE.into(),
            charging: true,
            grace_sec: 1800,
            ..Device::default()
        });
    }
    // Collect negative evidence only while handling a normal read. No probing,
    // no persistent cache and no extra handle for a neighbouring report ID.
    let binding = if flow.descriptor.is_some() {
        let report = flow.report_binding()?;
        let meta = super::discovery::live_descriptor(info, api);
        if ReportIds::excluded(meta.as_deref(), report) {
            return None;
        }
        Some((report, meta))
    } else {
        None
    };
    let observations =
        (!flow.identity_names.is_empty() || flow.trend.is_some() || flow.repeatable_output())
            .then(|| OBSERVED.get(super::identity::cache_key(info)));
    let dev = match crate::hid::access::open(info, api) {
        Ok(d) => d,
        Err(_) => {
            return Some(Device {
                key: flow.key.clone(),
                name: flow.name.clone(),
                kind: flow.kind.clone(),
                via: super::WIRELESS.into(),
                asleep: true,
                no_response: true,
                grace_sec: flow.grace.unwrap_or(1800),
                detail: flow.busy_detail.clone()?,
                ..Device::default()
            });
        }
    };
    // Validate before any specialized path (including segmented transfers) writes.
    if let Some((report, meta)) = binding {
        let mut desc = [0; 4096];
        let n = dev.get_report_descriptor(&mut desc).ok()?;
        // hidapi truncates oversized descriptors to the buffer length.
        if n >= desc.len() {
            return None;
        }
        if !ReportIds::check_live(meta.as_deref(), report, &desc[..n]) {
            return None;
        }
    }
    if !flow.budgets.is_empty() {
        super::meter::active();
        return sample::timed(&dev, flow);
    }
    if let Some(w) = &flow.watch {
        super::meter::active();
        return sample::watch(&dev, flow, w);
    }
    if let Some(params) = flow.ranked {
        super::meter::active();
        return sample::ranked(api, info, flow, &dev, f, params);
    }
    if let Some(stream) = &flow.stream {
        super::meter::active();
        return stream.run(flow, &dev);
    }
    if let Some(queue) = &flow.queue {
        super::meter::active();
        return queue.run(flow, &dev).or_else(|| {
            (!super::traffic::denied() && super::traffic::inventory_live())
                .then(|| flow.probe_state(true))
        });
    }
    if flow.steps.iter().any(|s| s.packets.is_some()) {
        return packets::run(api, info, flow, &dev);
    }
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
            crate::hid::access::open(peer, api).ok()
        });
    if matches!(sibling, Some(None)) {
        return None;
    }
    let sender =
        if let Some([page, usage, iface, min, max]) = flow.steps.iter().find_map(|s| s.send_on) {
            let peer = if flow.steps.iter().any(|s| s.same_instance) {
                let key = super::special::receiver_key(info.path().to_str().ok()?)?;
                let receiver = super::discovery::Receiver::new(api, info);
                api.device_list().find(|v| {
                    v.usage_page() == page
                        && v.usage() == usage
                        && receiver.contains(v)
                        && !super::blocked(v)
                        && v.path()
                            .to_str()
                            .ok()
                            .and_then(super::special::receiver_key)
                            .as_ref()
                            == Some(&key)
                })?
            } else {
                super::special::sibling(api, info, info.usage_page(), Some(info.usage()))?;
                super::special::sibling(api, info, page, Some(usage))?
            };
            if (iface != u16::MAX && peer.interface_number() != i32::from(iface))
                || !(min..=max).contains(&lengths(peer)?.2)
            {
                return None;
            }
            Some(crate::hid::access::open(peer, api).ok()?)
        } else {
            None
        };
    let mut guard = RouteGuard {
        device: &dev,
        release: &[],
        delay: 0,
    };
    let output = retry::Output::new(flow, &dev, observations.as_deref());
    let mut deferred = None;
    let mut asleep = false;
    let mut d = flow
        .execute(|step, q, a, accept| {
            output.ready()?;
            if step.op != Op::Input || !step.enter.is_empty() || step.send_on.is_some() {
                super::meter::active();
            }
            if !step.leave.is_empty() && step.enter.is_empty() {
                guard.release = &step.leave
            }
            if let Some([id, n, empty]) = step.drain {
                let r = step.transfer(&dev, q, f, a, accept)?;
                for _ in 0..n {
                    let mut b = vec![0; usize::from(f)];
                    b[0] = id;
                    if dev.monitor_get(&mut b).unwrap_or(0) < 2 || b[0] != id || b[1] == empty {
                        break;
                    }
                }
                return Some(r);
            }
            if let Some((acks, ms, id, size, empty, delay)) = &step.ack_then {
                dev.monitor_write(q).ok()?;
                read_until(&dev, (*ms).into(), |r| {
                    acks.iter().any(|v| matches(&[r.to_vec()], v)).then_some(())
                })?;
                let end = std::time::Instant::now() + Duration::from_millis(step.timeout.into());
                while std::time::Instant::now() < end {
                    let mut b = vec![0; usize::from(*size)];
                    b[0] = *id;
                    if let Ok(n) = dev.monitor_get(&mut b)
                        && n >= 2
                        && b[0] == *id
                        && b[1] != *empty
                        && accept(&b[..n])
                    {
                        b.truncate(n);
                        return Some(b);
                    }
                    thread::sleep(Duration::from_millis((*delay).into()))
                }
                return None;
            }
            if !step.waits.is_empty() {
                if !(1..=1024).contains(&f) {
                    return None;
                }
                dev.monitor_set(q).ok()?;
                for ms in &step.waits {
                    thread::sleep(Duration::from_millis((*ms).into()));
                    let mut r = vec![0; f as usize];
                    r[0] = q[0];
                    let n = dev.monitor_get(&mut r).ok()?;
                    r.truncate(n);
                    if !accept(&r) {
                        return None;
                    }
                    if step.pending.is_empty() || !matches(std::slice::from_ref(&r), &step.pending)
                    {
                        return Some(r);
                    }
                }
                return None;
            }
            if let Some(m) = &step.merge {
                dev.monitor_write(q).ok()?;
                return m.receive(&mut vec![&dev], step.timeout, accept);
            }
            if let Some([page, size]) = step.output_on {
                let tx = super::special::sibling(api, info, page, None)?;
                if lengths(tx)?.1 != size {
                    return None;
                }
                let tx = crate::hid::access::open(tx, api).ok()?;
                tx.monitor_write(q).ok()?;
                return read_until(&dev, step.timeout.into(), |r| accept(r).then(|| r.to_vec()));
            }
            if step.confirm.is_some() {
                return output.confirm(step, q, accept);
            }
            if let Some([id, len]) = step.priming {
                let h = super::sound_pad::Control::open(api, info)?;
                let _ = h.input(id.try_into().ok()?, len.into());
                h.write(q)?;
                return read_until(&dev, step.timeout.into(), |r| accept(r).then(|| r.to_vec()));
            }
            if !step.enter.is_empty() {
                if a == 0 {
                    guard.release();
                    guard.release = &step.leave;
                    guard.delay = step.enter_delay;
                }
                for _ in 0..usize::from(a == 0) + usize::from(step.renew) {
                    dev.monitor_write(&step.enter).ok()?;
                    thread::sleep(Duration::from_millis(step.enter_delay.into()));
                }
            }
            if let Some([at, busy, success]) = step.status {
                let mut send = true;
                for attempt in 0..step.reads? {
                    if attempt > 0 && !super::traffic::inventory_live() {
                        return None;
                    }
                    if send {
                        super::traffic::attempt(attempt > 0, || dev.monitor_set(q)).ok()?
                    }
                    thread::sleep(Duration::from_millis(step.delay.into()));
                    let mut r = vec![0; usize::from(step.size)];
                    *r.first_mut()? = q[0];
                    let len = dev.monitor_get(&mut r).ok()?;
                    r.truncate(len);
                    send = true;
                    if accept(&r) {
                        let value = *r.get(at as usize)?;
                        if value == success {
                            return Some(r);
                        }
                        if value != busy {
                            return None;
                        }
                        send = false
                    }
                }
                return None;
            }
            if let Some(reads) = step.reads {
                if f > 1024 || f == 0 {
                    return None;
                }
                dev.monitor_set(q).ok()?;
                for _ in 0..reads {
                    thread::sleep(Duration::from_millis(step.delay.into()));
                    let mut r = vec![0; f.into()];
                    r[0] = q[0];
                    let len = dev.monitor_get(&mut r).ok()?;
                    r.truncate(len);
                    if accept(&r) {
                        return Some(r);
                    }
                    if r.len() >= usize::from(step.min)
                        && !step.defer.is_empty()
                        && matches(std::slice::from_ref(&r), &step.defer)
                    {
                        deferred = Some(r)
                    }
                }
                if a + 1 == step.attempts {
                    return deferred.take();
                }
                return None;
            }
            let mut padded;
            let q = if let Some(fill) = step.fill_feature {
                if usize::from(f) < q.len() || f > 1024 {
                    return None;
                }
                padded = q.to_vec();
                padded.resize(f.into(), fill);
                padded.as_slice()
            } else if step.pad_output {
                if usize::from(o) < q.len() || o > 1024 {
                    return None;
                }
                padded = q.to_vec();
                padded.resize(o.into(), 0);
                padded.as_slice()
            } else {
                q
            };
            let accepted = |r: &[u8]| {
                accept(r)
                    && (a > 0
                        || step.first_reject.is_empty()
                        || !matches(&[r.to_vec()], &step.first_reject))
                    && step.vendor_matches(r, info.vendor_id())
                    || a + 1 == step.attempts
                        && !step.stale.is_empty()
                        && matches(&[r.to_vec()], &step.stale)
            };
            if step.op == Op::Output && step.fragments.is_none() && step.sleep_frames.is_empty() {
                return output.exchange(step, q, a, &accepted);
            }
            if a > 0 && step.retry_delay > 0 {
                super::traffic::wait_for_retry(step.retry_delay.into())?;
                output.ready()?;
            }
            if step.op == Op::SetOutput {
                super::sound_pad::Control::open(api, info)?.output(q)?;
                return read_until(&dev, step.timeout.into(), |r| accept(r).then(|| r.to_vec()));
            }
            if step.send_on.is_some() {
                sender.as_ref()?.monitor_set(q).ok()?;
            }
            if let Some(s) = &step.fragments {
                dev.monitor_write(q).ok()?;
                let data = output.fragments(s, step.timeout)?;
                return accept(&data).then_some(data);
            }
            if let Some(b) = &step.burst {
                let rx = sibling.as_ref()?.as_ref()?;
                dev.monitor_set(q).ok()?;
                let mut data = Vec::new();
                read_until(rx, step.timeout.into(), |r| b.feed(&mut data, r));
                // Some receivers omit the trailing sentinel. Keep a complete
                // measured sample, never just a seed or a partial burst.
                return (b.complete(&data) && accept(&data)).then_some(data);
            }
            if !step.sleep_frames.is_empty() {
                let resp = step.transfer(&dev, q, f, a, |_| true)?;
                if accept(&resp) {
                    return Some(resp);
                }
                asleep |= step
                    .sleep_frames
                    .iter()
                    .any(|tests| matches(std::slice::from_ref(&resp), tests));
                return None;
            }
            step.transfer(&dev, q, f, a, accepted)
        })
        .or_else(|| {
            (asleep || (flow.sleep_on_timeout && !output.failed() && !super::traffic::denied()))
                .then(|| Device {
                    no_response: !asleep,
                    key: flow.key.clone(),
                    name: flow.name.clone(),
                    kind: flow.kind.clone(),
                    via: super::WIRELESS.into(),
                    asleep: true,
                    grace_sec: flow.grace.unwrap_or(1800),
                    ..Device::default()
                })
        })?;
    if let Some(observations) = observations {
        let mut state = observations.lock().ok()?;
        if !flow.identity_names.is_empty() {
            if d.name != flow.name {
                state.name = Some(d.name.clone());
            } else if let Some(name) = &state.name {
                d.name.clone_from(name);
            }
        }
        if let Some(params) = flow.trend
            && d.live()
            && d.millivolts > 0
        {
            d.charging = state.trend.update(d.millivolts.try_into().ok()?, params);
        }
    }
    if d.asleep && flow.wired {
        d.via = super::CABLE.into();
    }
    if flow.detect_keyboard
        && super::discovery::Receiver::new(api, info)
            .inputs(|pair| matches!(pair, (1, 2 | 4 | 5 | 6) | (0x0d, 5)))
            .is_some_and(|inputs| keyboard_only(inputs.into_iter()))
    {
        d.kind = "keyboard".into();
    }
    if !flow.aliases.is_empty() {
        d.name = flow.alias(&super::product(info, ""))?.into();
    }
    if flow.product_name {
        d.name = super::product(info, &d.name)
    }
    if let Some([part, value]) = &flow.name_if
        && super::product(info, "").to_ascii_lowercase().contains(part)
    {
        d.name.clone_from(value)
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
    fn complete(&self, data: &Vec<u8>) -> bool {
        !data.is_empty() && matches(std::slice::from_ref(data), &self.ready)
    }
    fn feed(&self, data: &mut Vec<u8>, r: &[u8]) -> Option<()> {
        if !self.end.is_empty() && r.starts_with(&self.end) {
            if self.complete(data) {
                return Some(());
            }
            // A dock or status message from an unfinished burst belongs
            // to that burst only. Discard it before collecting the next one.
            data.clear();
            return None;
        }
        let (_, fields) = self
            .fragments
            .iter()
            .find(|(prefix, _)| r.starts_with(prefix))?;
        merge::apply(data, &self.seed, fields, r);
        (self.end.is_empty() && self.complete(data)).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn power_only_reports_do_not_renew_a_retained_level() {
        let mut level = RetainedLevel::new(55);
        let mut d = Device {
            charging: true,
            ..Default::default()
        };
        level.restore(&mut d, 900);
        assert_eq!((d.percent, d.cached_at), (55, Some(level.timestamp)));
        assert!(d.charging && !d.live());
        level.received -= Duration::from_secs(900);
        let mut expired = Device::default();
        level.restore(&mut expired, 900);
        assert_eq!((expired.percent, expired.cached_at), (-1, None));
    }
    fn route(id: &str, i: usize) -> Flow {
        engine::BASE.configs.load(id).unwrap().flows[i].clone()
    }
    fn replay(flow: &Flow, packets: &[&[u8]]) -> Option<Device> {
        let mut it = packets.iter();
        flow.execute(|_, _, _, accept| it.by_ref().find(|r| accept(r)).map(|r| r.to_vec()))
    }
    #[test]
    fn audio_bridge_retries_only_a_confirmed_invalid_voltage() {
        // #35. Both collections are on the same interface. Windows counts
        // the report ID in its sizes. No physical device is opened here.
        let f = route("046D:0ACB", 0);
        assert!(f.valid() && f.audio_gate.is_some());
        assert!(f.matches_layout(3, 0xffc0, 1, [8, 515, 64]));
        for (page, sizes) in [(0xb, [5, 0, 0]), (0xc, [5, 0, 0]), (0xffc3, [21, 3, 0])] {
            assert!(!f.matches_layout(3, page, 1, sizes));
        }
        let mut legacy = f.clone();
        for s in &mut legacy.steps[3..] {
            s.only_if_any.clear();
            s.skip_if = vec![[2, 0, 7, 7, 255]];
        }
        assert!(f.compatible(&legacy) && legacy.compatible(&f));
        // All two-byte encodings, including 2500 and 4600 mV exactly.
        let mut slots = vec![vec![], vec![2, 0, 0xe3, 1], vec![7, 0, 6, 0x82, 0, 0, 0]];
        for mv in 0..=u16::MAX {
            slots[2][5..].copy_from_slice(&mv.to_le_bytes());
            for s in &f.steps[3..] {
                assert_eq!(
                    s.only_if_any.iter().any(|tests| matches(&slots, tests)),
                    !(2500..=4600).contains(&mv)
                );
            }
        }
        let run = |flow: &Flow, online: u8, initial: Option<u16>, retry: u16| {
            let mut sent = Vec::new();
            let result = flow.execute(|_, q, _, accept| {
                let step = sent.len();
                sent.push(q.to_vec());
                let packet = match step {
                    0 => vec![6, 0x5a],
                    1 => vec![6, 2, 0, 0xe3, online],
                    2 | 4 => {
                        let [lo, hi] = if step == 2 { initial? } else { retry }.to_le_bytes();
                        vec![6, 7, 0, 6, 0x80 | step as u8, 0, lo, hi]
                    }
                    3 => vec![6, 3, 0, 14, 0x83, 0],
                    _ => panic!("unbounded retry"),
                };
                accept(&packet).then_some(packet)
            });
            assert!(sent.iter().zip(&flow.steps).all(|(q, s)| *q == s.request));
            assert_eq!(flow.steps[0].leave, [6, 8, 3]);
            (sent.len(), result)
        };
        assert!(run(&legacy, 1, Some(105), 4000).1.is_none());
        for mv in [0, 105, 210, 2499, 4601, 65535] {
            let (n, d) = run(&f, 1, Some(mv), 4000);
            let d = d.unwrap();
            assert_eq!((n, d.millivolts, d.percent), (5, 4000, 80));
        }
        for mv in [2500, 3800, 4600] {
            let (n, d) = run(&f, 1, Some(mv), 4000);
            assert_eq!((n, d.unwrap().millivolts), (3, i32::from(mv)));
        }
        let (n, missing) = run(&f, 1, None, 4000);
        assert!(n == 3 && missing.is_none());
        let (n, offline) = run(&f, 0, Some(105), 4000);
        assert!(n == 2 && !offline.unwrap().connected);
        let (n, bad) = run(&f, 1, Some(105), 210);
        assert!(n == 5 && bad.is_none());
    }
    #[test]
    fn passive_status_and_paired_nibbles() {
        let f = route("054C:0D5E", 0);
        let v = f.simulate(&[176, 0, 0, 128, 8, 0, 0, 0]).unwrap().1;
        assert!(v.charging && v.connected && v.percent < 0);
        assert!(
            !f.simulate(&[176, 0, 0, 40, 0, 0, 0, 0])
                .unwrap()
                .1
                .connected
        );
        let mut data = [0; 64];
        data[0] = 176;
        data[55] = 0x3c;
        let f = route("054C:0ECC", 0);
        let d = replay(&f, &[&[130, 1], b"\xa0PULSE Explore", &data]).unwrap();
        assert_eq!((d.batteries[0].percent, d.batteries[1].percent), (80, 20));
        assert!(!replay(&f, &[&[130, 0]]).unwrap().connected);
        assert!(replay(&f, &[&[130, 1], b"\xa0Unknown", &data]).is_none());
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
    fn distinct_gamepad_frames_and_slot_identities() {
        let mut r = [0; 64];
        r[0] = 1;
        r[18] = 168;
        let get = |id: &str, r: &[u8]| replay(&route(id, 0), &[r]);
        assert!(get("3537:1098", &r).is_none());
        let d = get("3537:1141", &r).unwrap();
        assert!(d.charging);
        assert_eq!(d.percent, 40);
        r[18] = 255;
        assert_eq!(get("3537:1098", &r).unwrap().percent, -1);
        r[..4].copy_from_slice(&[6, 14, 10, 1]);
        r[13] = 67;
        r[7] = 1;
        assert_eq!(
            get("3537:100E", &r).unwrap().key,
            get("3537:103E", &r).unwrap().key
        );
        r[1] = 64;
        assert!(get("3537:100E", &r).is_none());
        r = [0; 64];
        r[0] = 18;
        assert!(get("3537:10C5", &r).is_none());
        r[36] = 71;
        r[35] = 3;
        assert!(get("3537:10C5", &r).unwrap().charging);
        assert!(!get("3537:100B", &r).unwrap().charging);
        assert!(get("20BC:5130", &[2, 21, 0, 0, 0]).is_none());
        assert_eq!(get("20BC:5128", &[2, 173, 0x1a, 0, 9]).unwrap().percent, 66);
        let mut r = [165, 6, 4, 50, 1, 226];
        assert!(get("E2B7:122C", &r).unwrap().charging);
        r[3] = 48;
        assert!(get("E2B7:122C", &r).is_none());
        let f = route("37D7:2502", 0);
        let run = |b| {
            replay(
                &f,
                &[
                    &[90, 165, 7, 1, 0],
                    &[4, 90, 165, 1, 0, 0, 150, 1, 0, 0, 0, 0, b],
                ],
            )
        };
        let d = run(24).unwrap();
        assert!(d.charging && d.name.ends_with("Pro"));
        assert_eq!(d.percent, 80);
        assert!(run(42).unwrap().full);
        assert!(!run(26).unwrap().full);
        let d = get("1B1C:0A14", &[0, 0, 255, 0, 4]).unwrap();
        assert!(d.charging && d.percent == -1);
        assert!(!get("1B1C:0A14", &[0, 0, 0, 0, 0]).unwrap().connected);
    }
    #[test]
    fn control_feature_requires_vendor_slot_and_valid_battery() {
        let f = route("3434:D030", 0);
        let mut r = [81, 6, 1, 0, 52, 52, 51, 208, 0, 0, 0, 64, 1];
        let d = replay(&f, &[&r]).unwrap();
        assert_eq!(d.key, "keychron:D033");
        assert!(d.charging);
        assert_eq!(d.percent, 64);
        assert!(replay(&f, &[&r[..12]]).is_none());
        for i in [0, 1, 2, 4, 5, 11, 12] {
            let old = r[i];
            r[i] = 255;
            assert!(replay(&f, &[&r]).is_none());
            r[i] = old;
        }
        r[6..8].fill(0);
        assert!(replay(&f, &[&r]).is_none());
    }
    #[test]
    fn feature_retries_and_sibling_deciles() {
        let read = |id, r: &[u8]| replay(&route(id, 0), &[r]);
        assert_eq!(
            read("372E:1015", &[3, 0, 0, 1, 0, 79, 129, 55])
                .unwrap()
                .percent,
            55
        );
        let d = read("372E:1015", &[3, 0, 0, 1, 0, 1, 170, 0]).unwrap();
        assert!(d.charging && d.percent == 42);
        assert!(
            read("372E:1015", &[3, 0, 0, 3, 0, 1, 12, 0])
                .unwrap()
                .asleep
        );
        let mut frame = [0; 17];
        frame[..8].copy_from_slice(&[9, 4, 0, 0, 0, 0, 7, 1]);
        frame[16] = 64;
        assert_eq!(read("25A7:FA99", &frame).unwrap().percent, 70);
        frame[6] = 87;
        assert_eq!(read("25A7:FA99", &frame).unwrap().percent, 87);
        assert!(read("25A7:FA09", &frame).is_none());
        assert!(read("25A7:FA99", &frame[..8]).is_none());
        frame[..8].copy_from_slice(&[4, 0, 0, 0, 0, 34, 0, 0]);
        assert_eq!(read("25A7:FA99", &frame).unwrap().percent, 34);
        frame[..8].copy_from_slice(&[4, 0, 0, 0, 72, 1, 255, 0]);
        assert_eq!(read("25A7:FA99", &frame).unwrap().percent, 72);
    }
    #[test]
    fn overlapping_headset_layouts_reject_crossed_packets() {
        let mut b = [0; 64];
        b[..4].copy_from_slice(&[85, 101, 1, 73]);
        assert_eq!(replay(&route("10D6:B011", 0), &[&b]).unwrap().percent, 73);
        assert!(replay(&route("291D:385D", 0), &[&b]).is_none());
        b[2] = 70;
        b[3] = 0;
        let d = replay(&route("36F9:C001", 0), &[&b]).unwrap();
        assert!(d.charging && d.percent == -1);
        b[3] = 26;
        assert!(replay(&route("3837:600A", 0), &[&b]).unwrap().asleep);
        let mut r = [85, 170, 1, 1, 3, 0, 4, 34, 1, 178, 0];
        r[10] = r[3..10].iter().fold(0, |a, b| a ^ b);
        let f = route("3837:6011", 0);
        let d = replay(&f, &[&r]).unwrap();
        assert_eq!(d.percent, 50);
        assert!(d.charging);
        r[9] ^= 1;
        assert!(replay(&f, &[&r]).is_none());
        r[4] = 255;
        assert!(replay(&f, &[&r]).is_none());
    }
    #[test]
    fn expired_exchange_skips_retries_and_alternate_framing() {
        let mut flow = route("320F:50C3", 0);
        flow.steps[0].attempts = 3;
        flow.steps[0].alternate = vec![1, 2, 3, 4];
        crate::hid::traffic::test_expiry(|expire| {
            let mut calls = 0;
            let result = flow.execute(|_, _, _, _| {
                calls += 1;
                expire();
                None
            });
            assert!(result.is_none());
            assert_eq!(calls, 1);
        });
    }

    #[test]
    fn conditional_voltage_and_counter_echo() {
        let mut r = [0; 27];
        r[..3].copy_from_slice(&[78, 2, 151]);
        r[8..10].copy_from_slice(&3988u16.to_be_bytes());
        r[17] = 81;
        r[22] = 1;
        let f = route("1E71:2101", 0);
        let d = replay(&f, &[&r]).unwrap();
        assert_eq!((d.percent, d.millivolts, d.charging), (81, 3988, true));
        r[18] = 1;
        assert!(replay(&f, &[&r]).is_none());
        let f = route("320F:50C3", 0);
        let run = |bad| {
            f.execute(|_, q, _, accept| {
                let mut r = vec![0; 10];
                r[..4].copy_from_slice(q);
                r[8] = 80;
                r[1] ^= bad;
                accept(&r).then_some(r)
            })
        };
        assert!(run(1).is_none());
        assert_eq!(run(0).unwrap().percent, 80);
        let f = route("2023:F013", 0);
        let r = [0, 161, 0, 0, 2, 0, 131, 1, 32];
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 32);
        assert!(replay(&f, &[&r[1..]]).unwrap().charging);
        let f = route("3837:1014", 0);
        let mut r = [0; 64];
        r[..10].copy_from_slice(&[77, 1, 1, 14, 0, 9, 0, 0, 55, 56]);
        r[18..21].copy_from_slice(&[2, 0, 73]);
        r[22] = r[2..22].iter().fold(0, |a, b| a ^ b);
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 73);
        assert!(replay(&f, &[&r[..22]]).is_none());
        r[3] = 255;
        assert!(replay(&f, &[&r]).is_none());
        let d = replay(&route("38A6:0001", 0), &[&[85, 101, 70, 0]]).unwrap();
        assert!(d.charging);
    }
    #[test]
    fn sequence_and_forwarded_charging_queries() {
        let f = route("1532:0574", 0);
        let mut r = [0; 64];
        r[..14].copy_from_slice(&[2, 2, 96, 0, 0, 0, 5, 0, 128, 128, 33, 1, 1, 76]);
        r[62] = r[1..62].iter().fold(0, |a, b| a ^ b);
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 76);
        assert!(replay(&f, &[&r[..40]]).is_none());
        r[1] = 0;
        assert!(replay(&f, &[&r]).is_none());
        let f = route("1532:0576", 0);
        assert_eq!(f.steps[3].build(&[]).unwrap()[62], 199);
        let f = route("1532:0555", 0);
        assert!(
            f.steps
                .iter()
                .all(|s| s.enter.last() == Some(&1) && s.leave.last() == Some(&0))
        );
        let f = route("1532:053A", 0);
        assert!(f.steps[1].enter.is_empty());
    }
    #[test]
    fn framing_is_reused_across_requests_and_fallback() {
        let f = route("9886:002A", 0);
        let mut seen = Vec::new();
        let d = f
            .execute(|_, q, _, accept| {
                seen.push(q.to_vec());
                let mut r = vec![2, 2, 16, 1];
                match q {
                    [0, 2, 84] => {}
                    [0, 2, 124] => r[1] = 1,
                    [0, 2, 114, 1, 1] => {
                        r.resize(19, 0);
                        r[15..18].copy_from_slice(&[2, 4, 56])
                    }
                    _ => return None,
                }
                accept(&r).then_some(r)
            })
            .unwrap();
        assert_eq!(seen.len(), 4);
        assert!(d.charging);
        assert_eq!(d.percent, 56);
        assert_eq!(d.detail, "docked");
        let f = route("046D:0B0B", 0);
        assert_eq!(
            replay(&f, &[&[2, 12, 6, 0, 6, 12, 54, 0, 1]])
                .unwrap()
                .percent,
            54
        );
        assert!(replay(&f, &[&[2, 12, 7, 0, 6, 12, 54, 0, 1]]).is_none());
    }
    #[test]
    fn millivolt_tables_and_retry_sequences() {
        let f = route("0951:173F", 0);
        let mut r = [0; 13];
        r[..3].copy_from_slice(&[255, 18, 5]);
        let mut link = [0; 13];
        link[0] = 255;
        link[11] = 1;
        for (state, mv) in [(3, 3785u16), (5, 3946)] {
            r[9] = state;
            r[11..13].copy_from_slice(&mv.to_le_bytes());
            let d = replay(&f, &[&link, &r]).unwrap();
            assert_eq!(d.percent, 50);
            assert_eq!(d.charging, state == 5);
        }
        let f = route("0951:16C4", 0);
        assert!(replay(&f, &[&[33, 0, 0, 16, 12]]).unwrap().charging);
        assert!(
            replay(&f, &[&[33, 0, 0, 16, 11]]).is_some_and(|v| !v.charging && v.percent == 100)
        );
        let f = route("03F0:0F98", 0);
        let d = replay(
            &f,
            &[
                &[83, 1, 1, 0, 0, 0, 0, 0],
                &[255],
                &[81, 2, 64, 2, 0, 0, 16, 14],
            ],
        )
        .unwrap();
        assert_eq!(d.percent, 64);
        assert!(d.charging);
        let f = route("0951:16E1", 0);
        assert!(replay(&f, &[&[81, 0, 2, 236, 5, 0]]).unwrap().asleep);
        assert_eq!(replay(&f, &[&[81, 0, 0, 3, 69, 0]]).unwrap().percent, 69);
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
    fn product_matching_and_sequence_are_both_required() {
        let f = route("320F:5088", 1);
        assert_eq!(f.alias("VGN S99 2.4G Dongle"), Some("VGN S99"));
        assert!(f.alias("Unknown keyboard").is_none());
        assert!(route("373B:305F", 0).alias("VGN S99 2.4G Dongle").is_none());
        let d = f
            .execute(|_, q, _, accept| {
                assert_eq!(q[4], 6);
                let mut r = vec![4, q[1] ^ 1, q[2], 26, 2, 0, 0, 0, 97, 0];
                assert!(!accept(&r));
                r[1] = q[1];
                r[4] = 255;
                assert!(!accept(&r));
                r[4] = 2;
                accept(&r).then_some(r)
            })
            .unwrap();
        assert_eq!(d.percent, 97);
        let d = replay(&route("046A:00E3", 0), &[&[4, 0, 0, 26, 0, 0, 0, 0, 33, 0]]).unwrap();
        assert_eq!(d.percent, 33);
        assert!(!d.charging);
    }
    #[test]
    fn bridged_session_forwards_the_discovered_index_and_filters_acknowledgements() {
        let f = route("046D:0B21", 0);
        let mut seen = Vec::new();
        let d = f
            .execute(|_, q, _, accept| {
                seen.push(q.to_vec());
                let prefix = [80, 35];
                let data = match seen.len() {
                    1 => vec![0, 1, 3],
                    2 => vec![3, 16, 0, 6, 0, 0, 1, 7],
                    3 => vec![3, 16, 0, 6, 0, 7, 1, 87, 0, 2],
                    _ => vec![3, 16, 0, 6, 0, 7, 17, 15, 160],
                };
                let mut r = prefix.to_vec();
                r.extend([data.len() as u8 + 1, 0]);
                r.extend(data);
                assert!(!accept(&r[..r.len() - 1]));
                if seen.len() > 1 {
                    assert_eq!(q[4], 3);
                    let mut ack = r.clone();
                    ack[5] = 17;
                    assert!(!accept(&ack));
                }
                if seen.len() > 2 {
                    assert_eq!(q[9], 7);
                }
                accept(&r).then_some(r)
            })
            .unwrap();
        assert_eq!((d.percent, d.charging, d.millivolts), (87, true, 4000));
    }
    #[test]
    fn transaction_checksum_and_buds_ignore_case_level() {
        let d = route("054C:0FA8", 0)
            .execute(|_, q, _, accept| {
                let checksum = |s: &[u8]| s.iter().copied().fold(0u8, u8::wrapping_add);
                assert_eq!(q[13], checksum(&q[6..13]));
                let mut r = vec![
                    2, 14, 4, 255, 11, 0, 150, 195, 20, 4, 16, q[11], q[12], 0, 50,
                ];
                r.push(checksum(&r[5..]));
                assert!(accept(&r));
                r[14] += 1;
                assert!(!accept(&r));
                r[14] -= 1;
                Some(r)
            })
            .unwrap();
        assert_eq!(d.percent, 50);
        let d = replay(&route("0B05:1CAC", 0), &[&[204, 18, 18, 0, 0, 79, 65, 10]]).unwrap();
        assert_eq!((d.percent, d.batteries.len()), (65, 3));
        assert!(replay(&route("248A:FA02", 0), &[&[5, 0, 250, 72, 255, 255, 1]]).is_none());
        assert!(
            replay(&route("36F9:AA20", 0), &[&[85, 18, 3, 0, 1, 96, 1]])
                .unwrap()
                .full
        );
        assert!(replay(&route("36F9:AA20", 0), &[&[85, 18, 3, 0, 1, 96]]).is_none());
    }
    #[test]
    fn inverted_levels_and_foreign_receiver_filters() {
        let mut r = [
            18, 249, !0x37, !0x38, !0x16, !0x40, 0, 0, 0, 0, !9, !65, 255,
        ];
        assert!(replay(&route("5253:*", 0), &[&r]).is_none());
        assert_eq!(replay(&route("3837:1001", 0), &[&r]).unwrap().percent, 65);
        r[0] = 17;
        assert!(replay(&route("0BDA:4762", 0), &[&r]).is_none());
        r[2..6].copy_from_slice(&[!0xDA, !0x0B, !0x62, !0x47]);
        assert_eq!(replay(&route("0BDA:4762", 0), &[&r]).unwrap().percent, 65);
    }
    #[test]
    fn registered_status_and_relative_scale() {
        let mut r = [196, 15, 0, 0, 4, 65, 0, 3, 0, 66, 0, 78, 0, 0, 0];
        let sum = r[..13]
            .iter()
            .fold(0u16, |a, b| a.wrapping_sub(u16::from(*b)));
        r[13..].copy_from_slice(&sum.to_le_bytes());
        let f = route("352F:040E", 0);
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 78);
        r[8] = 2;
        assert!(replay(&f, &[&r]).is_none());
        let f = route("047F:02E6", 0);
        let mut r = vec![7, 1, 1, 16, 0, 2, 0, 0, 3, 10, 26, 3, 5, 1];
        let level = |r: Vec<u8>| f.fields[0].value(&[vec![], vec![], vec![], r]).map(|v| v.0);
        assert_eq!(level(r.clone()), Reading::new(75, true));
        r[11] = 5;
        assert!(level(r).is_none());
        let f = route("1E7D:3A3F", 0);
        let mut r = [138, 131, 6, 2, 3, 0, 160, 15, 0, 0, 0];
        assert_eq!(replay(&f, &[&r]).unwrap().percent, 92);
        r[10] = 1;
        assert_eq!(replay(&f, &[&r]).unwrap().percent, -1);
        assert!(!input_output_descriptor(
            75,
            &[133, 75, 129, 0, 133, 69, 145, 0]
        ));
        assert!(input_output_descriptor(75, &[133, 75, 129, 0, 145, 0]));
        assert!(!input_output_descriptor(75, &[133]));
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
        let mut frame = Vec::new();
        assert!(b.feed(&mut frame, &[6, 85, 187]).is_none());
        b.feed(&mut frame, &[6, 86, 38, 0]);
        b.feed(&mut frame, &[6, 88, 1]);
        assert!(b.feed(&mut frame, &[6, 85, 187]).is_some());
        let d = replay(&f, &[&[128, 0, 0, 0, 1, 1], &frame]).unwrap();
        assert!(d.charging);
        assert_eq!(d.percent, 38);
        assert_eq!(d.key, "bloody:3065");
    }

    #[test]
    fn incomplete_bursts_cannot_charge_the_next_sample() {
        let f = route("1956:3031", 0);
        let b = f.steps[1].burst.as_ref().unwrap();
        for level in [0, 38, 100] {
            let mut data = Vec::new();
            b.feed(&mut data, &[6, 88, 1]);
            b.feed(&mut data, &[6, 86, 255, 1]);
            assert!(b.feed(&mut data, &[6, 85, 187]).is_none());
            assert!(data.is_empty());
            b.feed(&mut data, &[6, 86, level]);
            assert!(!b.complete(&data));
            b.feed(&mut data, &[6, 86, level, 0]);
            assert!(b.complete(&data)); // usable even if the end marker is lost
            b.feed(&mut data, &[6, 85, 187]).unwrap();
            let d = replay(&f, &[&[128, 0, 0, 0, 1, 1], &data]).unwrap();
            assert_eq!((d.percent, d.charging), (i32::from(level), false));
        }
    }
}
