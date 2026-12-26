//! Bluetooth packet codecs adapted from krisgfx9/Wireless-Device-Battery-Monitor
//! (GPL-3.0-or-later), src/drivers/*_protocol.h, moto_buds.cpp and fastpair_stream.h.
//! Decoders receive bounded, accumulated stream buffers, never assume one recv = one frame.
use super::earbuds::{Level, Parts};
#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;

fn crc16(bytes: &[u8], modbus: bool) -> u16 {
    let mut crc: u16 = if modbus { 0xffff } else { 0 };
    for &b in bytes {
        if modbus {
            crc ^= u16::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 != 0 { 0xa001 } else { 0 };
            }
        } else {
            crc ^= u16::from(b) << 8;
            for _ in 0..8 {
                crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
            }
        }
    }
    crc
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    !c
}
fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}
fn frames(bytes: &[u8], start: u8) -> impl DoubleEndedIterator<Item = &[u8]> {
    bytes
        .iter()
        .enumerate()
        .filter_map(move |(index, &b)| (b == start).then_some(&bytes[index..]))
}
#[cfg(test)]
pub fn huawei_query() -> Vec<u8> {
    let mut v = vec![0x5a, 0, 9, 0, 1, 8, 1, 0, 2, 0, 3, 0];
    v.extend(crc16(&v, false).to_be_bytes());
    v
}
#[cfg(test)]
pub fn nothing_query() -> Vec<u8> {
    let mut v = vec![0x55, 0x60, 1, 7, 0xc0, 0, 0, 1];
    v.extend(crc16(&v, true).to_le_bytes());
    v
}
#[cfg(test)]
pub fn moto_query() -> Vec<u8> {
    let mut v = b"HEAD\x08\x00\x00\x05\x80\x00\x00\x00\x01\x00".to_vec();
    v.extend(crc32(&v).to_le_bytes());
    v.extend(b"TAIL");
    v
}
#[cfg(test)]
pub fn soundcore_request(id: u8) -> Vec<u8> {
    let mut packet = vec![8, 0xee, 0, 0, 0, 1, id, 10, 0];
    packet.push(sum(&packet));
    packet
}
use super::spec::*;

pub(super) fn accepts(when: &[Predicate], data: &[u8]) -> bool {
    when.iter().all(|&[i, m, a, b]| {
        data.get(i as usize)
            .is_some_and(|v| (a..=b).contains(&(v & m)))
    })
}
impl RequestCheck {
    pub(crate) fn apply(&self, q: &mut [u8]) -> Option<()> {
        let (head, tail) = q.split_at_mut_checked(self.at as usize)?;
        let bytes = head.get(self.from as usize..)?;
        match self.check {
            Check::Crc16Le => tail
                .get_mut(..2)?
                .copy_from_slice(&crc16(bytes, false).to_le_bytes()),
            Check::Crc16Be => tail
                .get_mut(..2)?
                .copy_from_slice(&crc16(bytes, false).to_be_bytes()),
            Check::ModbusLe => tail
                .get_mut(..2)?
                .copy_from_slice(&crc16(bytes, true).to_le_bytes()),
            Check::Crc32Le => tail
                .get_mut(..4)?
                .copy_from_slice(&crc32(bytes).to_le_bytes()),
            Check::Sum8 => *tail.first_mut()? = sum(bytes),
        }
        Some(())
    }
}
impl Length {
    fn read(&self, f: &[u8]) -> Option<usize> {
        let tail = f.get(self.at as usize..)?;
        let value = match self.format {
            Integer::U8 => u16::from(*tail.first()?),
            Integer::Le16 => u16::from_le_bytes(*tail.first_chunk()?),
            Integer::Be16 => u16::from_be_bytes(*tail.first_chunk()?),
        };
        let n = (value & self.mask).checked_add_signed(self.add)?;
        (self.min..=self.max).contains(&n).then_some(n as usize)
    }
}
impl Packet {
    fn extract<'a>(&self, f: &'a [u8], cmd: Option<u8>) -> Option<&'a [u8]> {
        if !f.starts_with(&self.prefix) {
            return None;
        }
        let end = self.end.read(f)?;
        let (frame, tail) = f.split_at_checked(end)?;
        if !accepts(&self.when, frame)
            || !self.signatures.is_empty()
                && !self
                    .signatures
                    .iter()
                    .any(|(i, v)| frame.get(*i as usize..).is_some_and(|s| s.starts_with(v)))
            || self
                .command_at
                .is_some_and(|i| frame.get(i as usize).copied() != cmd || cmd.is_none())
            || self
                .inner_length
                .as_ref()
                .is_some_and(|l| l.read(frame).is_none_or(|n| n > end))
        {
            return None;
        }
        let bytes = frame.get(self.check_from as usize..)?;
        let tail = match self.check {
            Check::Crc16Le => tail.strip_prefix(&crc16(bytes, false).to_le_bytes())?,
            Check::Crc16Be => tail.strip_prefix(&crc16(bytes, false).to_be_bytes())?,
            Check::ModbusLe => tail.strip_prefix(&crc16(bytes, true).to_le_bytes())?,
            Check::Crc32Le => tail.strip_prefix(&crc32(bytes).to_le_bytes())?,
            Check::Sum8 => tail.strip_prefix(&[sum(bytes)])?,
        };
        tail.starts_with(&self.suffix).then_some(())?;
        frame.get(self.payload as usize..)
    }
    fn find<T>(
        &self,
        data: &[u8],
        cmd: Option<u8>,
        mut parse: impl FnMut(&[u8]) -> Option<T>,
    ) -> Option<T> {
        let mut iter = frames(data, *self.prefix.first()?);
        let mut read = |f: &[u8]| parse(self.extract(f, cmd)?);
        if self.newest {
            iter.rev().find_map(read)
        } else {
            iter.find_map(&mut read)
        }
    }
    pub(super) fn body(&self, data: &[u8], cmd: u8) -> Option<Vec<u8>> {
        self.find(data, Some(cmd), |v| Some(v.to_vec()))
    }
    pub(super) fn decode(&self, data: &[u8]) -> Option<Parts> {
        let decoder = self.decoder.as_ref()?;
        self.find(data, None, |p| match decoder {
            Decoder::Fixed { layouts } => fixed(layouts, p),
            Decoder::Tlv {
                level_tag,
                charge_tag,
                charge_value,
                parts,
                positive,
            } => {
                let mut levels = None;
                let mut charging = None;
                let mut rest = p;
                while !rest.is_empty() {
                    let [tag, n, tail @ ..] = rest else {
                        return None;
                    };
                    let (v, next) = tail.split_at_checked(*n as usize)?;
                    rest = next;
                    if n != parts {
                        continue;
                    }
                    if tag == level_tag {
                        levels = Some(v)
                    }
                    if tag == charge_tag {
                        charging = Some(v)
                    }
                }
                Parts::buds(std::array::from_fn(|i| {
                    let level = *levels?.get(i)?;
                    Level::new(level, charging.and_then(|c| c.get(i)) == Some(charge_value))
                        .filter(|_| !positive || level > 0)
                }))
            }
            Decoder::Records { records } => {
                let mut levels = [None; 4];
                records.merge(p, &mut levels)?;
                parts(levels, false)
            }
        })
    }
}
pub(super) fn fixed(layouts: &[Layout], data: &[u8]) -> Option<Parts> {
    layouts.iter().find_map(|l| {
        if data.len() < l.min as usize || !accepts(&l.when, data) {
            return None;
        }
        let mut levels = [None; 3];
        for &(slot, at, mask, charge, cm, expected) in &l.fields {
            let Some(v) = data.get(at as usize) else {
                continue;
            };
            let n = v & mask;
            let c = charge
                .and_then(|i| data.get(i as usize))
                .is_some_and(|b| b & cm == expected);
            *levels.get_mut(slot as usize)? = Level::new(n, c).filter(|_| !l.positive || n != 0);
        }
        if l.single {
            Some(Parts::single(levels[0]?, false))
        } else {
            Parts::buds(levels)
        }
    })
}
pub(super) fn parts([l, r, c, s]: [Option<Level>; 4], speaker: bool) -> Option<Parts> {
    s.map(|v| Parts::single(v, speaker))
        .or_else(|| Parts::buds([l, r, c]))
}
impl Records {
    pub(super) fn merge<'a>(
        &self,
        p: &'a [u8],
        levels: &mut [Option<Level>; 4],
    ) -> Option<&'a [u8]> {
        let (&n, p) = p.split_first()?;
        if n == 0 || n > self.max_count {
            return Some(p);
        }
        let (items, rest) = p.split_at_checked(n as usize * self.stride as usize)?;
        for item in items.chunks_exact(usize::from(self.stride).max(1)) {
            if !accepts(&self.when, item) {
                continue;
            }
            let id = *item.get(self.id_at as usize)?;
            let Some(&[_, slot]) = self.slots.iter().find(|[tag, _]| *tag == id) else {
                continue;
            };
            let value = *item.get(self.level_at as usize)? & self.level_mask;
            let state = *item.get(self.status_at as usize)? & self.status_mask;
            if self.invalid.contains(&state) || value == 0 && self.skip_zero.contains(&state) {
                continue;
            }
            let value = Level::new(value, self.charging.contains(&state));
            if !self.keep_valid || value.is_some() {
                *levels.get_mut(slot as usize)? = value
            }
        }
        Some(rest)
    }
}

fn integer(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |a, &b| a << 8 | u64::from(b))
}
#[derive(Default)]
pub struct Stream {
    pub model: Option<u64>,
    pub address: Option<u64>,
    pub battery: Option<Parts>,
}
impl TaggedStream {
    fn item<'a>(&self, f: &'a [u8]) -> Option<(u8, u16, &'a [u8], &'a [u8])> {
        let (&group, mut data) = f.strip_prefix(self.prefix.as_slice())?.split_first()?;
        let mut tag = None;
        if !self.tag_in_body {
            let (v, t) = data.split_at_checked(self.tag_width as usize)?;
            tag = Some(integer(v) as u16);
            data = t;
        }
        let width = if self.extended.contains(&group) {
            2
        } else {
            self.length_width as usize
        };
        let (len, data) = data.split_at_checked(width)?;
        let n = integer(len);
        if n > self.max_body as u64 {
            return None;
        }
        let (body, tail) = data.split_at_checked(n as usize)?;
        if group != self.group {
            return Some((group, 0, &[], tail));
        }
        if let Some(tag) = tag {
            return Some((group, tag, body, tail));
        }
        let (tag, body) = body.split_at_checked(self.tag_width as usize)?;
        Some((group, integer(tag) as u16, body, tail))
    }
    pub(super) fn decode(&self, mut data: &[u8]) -> Stream {
        let mut out = Stream::default();
        while !data.is_empty() {
            if !self.prefix.is_empty() {
                let Some(pos) = data
                    .windows(self.prefix.len())
                    .position(|w| w == self.prefix)
                else {
                    break;
                };
                data = &data[pos..];
            }
            let Some((group, tag, body, tail)) = self.item(data) else {
                if self.expected_model.is_some() {
                    return Stream::default();
                }
                break;
            };
            data = tail;
            if group != self.group {
                continue;
            }
            if tag == self.model_tag && body.len() == self.model_bytes as usize {
                out.model = Some(integer(body))
            } else if tag == self.address_tag && body.len() == 6 {
                out.address = Some(integer(body)).filter(|v| *v != 0)
            } else if tag == self.battery_tag && !body.is_empty() {
                let level = |i: usize| {
                    let b = *body.get(i)?;
                    Level::new(b & self.level_mask, b & self.charge_mask != 0)
                };
                if body.len() == 1 {
                    out.battery = level(0).map(|l| Parts::single(l, self.speaker))
                } else if !self.speaker {
                    out.battery = Parts::buds(std::array::from_fn(level))
                }
            }
        }
        out
    }
    pub(super) fn addressed(&self, data: &[u8], expected: u64, advertised: u64) -> Option<Parts> {
        let s = self.decode(data);
        if s.model != Some(u64::from(self.expected_model?))
            || advertised != expected
                && s.address != Some(expected)
                && !(self.reverse_address && s.address == Some(expected.swap_bytes() >> 16))
        {
            return None;
        }
        s.battery
    }
}
#[derive(Clone)]
pub struct Scale {
    factor: u8,
    offset: u8,
    dual: bool,
    config: crate::hid::system::Audio,
}
#[cfg(test)]
impl Default for Scale {
    fn default() -> Self {
        Self::by_name("")
    }
}
impl Scale {
    #[cfg(test)]
    pub fn by_name(name: &str) -> Self {
        let config = crate::hid::system::source("soundcore")
            .unwrap()
            .audio
            .unwrap();
        Self::configured(Self::parameters(name, &config), &config)
    }
    pub(super) fn parameters(name: &str, a: &crate::hid::system::Audio) -> (u8, u8) {
        a.scales
            .iter()
            .find(|(names, _, _)| names.iter().any(|n| name.contains(n)))
            .map_or((0, 0), |(_, f, o)| (*f, *o))
    }
    pub fn configured((factor, offset): (u8, u8), a: &crate::hid::system::Audio) -> Self {
        Self {
            factor,
            offset,
            dual: false,
            config: a.clone(),
        }
    }
    pub fn identify(&mut self, body: &[u8]) {
        let Some(plan) = self.config.reading.as_ref() else {
            return;
        };
        let spec = &plan.model;
        let digits = spec.digits as usize;
        let width = spec.width as usize;
        let version = spec.version_digits as usize;
        let Some(code) = body.windows(width.max(1)).enumerate().find_map(|(i, w)| {
            let prefix = &body[..i];
            if prefix
                .last()
                .is_some_and(|v| v.is_ascii_digit() || *v == spec.separator)
            {
                let v = prefix.get(i.checked_sub(2 * version + 1)?..)?;
                if v[version] != spec.separator
                    || !v[..version]
                        .iter()
                        .chain(&v[version + 1..])
                        .all(u8::is_ascii_digit)
                {
                    return None;
                }
            }
            let (code, tail) = w.split_at_checked(digits)?;
            (code.starts_with(spec.prefix.as_bytes())
                && code.iter().all(u8::is_ascii_digit)
                && tail
                    .iter()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
            .then_some(code)
        }) else {
            return;
        };
        if let Some((_, f, o)) =
            self.config.codes.iter().find(|(codes, _, _)| {
                codes.is_empty() || codes.iter().any(|n| n.as_bytes() == code)
            })
        {
            self.factor = *f;
            self.offset = *o;
        }
        self.dual = spec
            .dual_prefix
            .iter()
            .any(|s| code.starts_with(s.as_bytes()))
            || self.config.dual.iter().any(|s| s.as_bytes() == code);
    }
    pub fn decode(&self, values: &[u8], charging: &[u8]) -> Option<Parts> {
        let plan = self.config.reading.as_ref()?;
        let level = |i: usize| {
            let v = *values.get(i)?;
            if v > 100 {
                return None;
            }
            let factor = if self.factor == 0 {
                plan.factors.iter().find(|[max, _]| v <= *max)?[1]
            } else {
                self.factor
            };
            Level::new(
                v.saturating_add(self.offset)
                    .saturating_mul(factor)
                    .min(100),
                charging.get(i) == Some(&plan.charge_value),
            )
        };
        if values.len() == 1 {
            Some(Parts::single(level(0)?, false))
        } else {
            Parts::buds([level(0), level(1), None])
        }
    }
    pub fn state(mut self, body: &[u8]) -> Option<Parts> {
        self.identify(body);
        let [level, charge, count] =
            self.config.reading.as_ref()?.layouts[usize::from(self.dual)].map(usize::from);
        self.decode(
            body.get(level..level + count)?,
            body.get(charge..charge + count)?,
        )
    }
}
impl Escaped {
    fn special(&self, b: u8) -> bool {
        [self.start, self.end, self.escape].contains(&b)
    }
    pub(super) fn frame(&self, kind: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
        let mut raw = vec![kind, seq];
        let len = (payload.len() as u32).to_be_bytes();
        raw.extend(&len[4 - usize::from(self.length_bytes.min(4))..]);
        raw.extend(payload);
        raw.push(sum(&raw));
        let mut out = vec![self.start];
        for b in raw {
            if self.special(b) {
                out.extend([self.escape, b & !self.escape_bit])
            } else {
                out.push(b)
            }
        }
        out.push(self.end);
        out
    }
    fn body(&self, bytes: &[u8]) -> Option<(u8, u8, Vec<u8>)> {
        let mut raw = Vec::new();
        let mut bytes = bytes.iter().copied();
        while let Some(b) = bytes.next() {
            if b == self.escape {
                let escaped = bytes.next()?;
                if escaped & self.escape_bit != 0 || !self.special(escaped | self.escape_bit) {
                    return None;
                }
                raw.push(escaped | self.escape_bit)
            } else {
                raw.push(b)
            }
        }
        let (&checksum, frame) = raw.split_last()?;
        let header = 2 + self.length_bytes as usize;
        let n = integer(frame.get(2..header)?);
        if frame.len() as u64 != header as u64 + n
            || frame[1] & !self.sequence_mask != 0
            || sum(frame) != checksum
        {
            return None;
        }
        Some((frame[0], frame[1], frame[header..].to_vec()))
    }
    pub(super) fn next(&self, buf: &mut Vec<u8>) -> Option<(u8, u8, Vec<u8>)> {
        while let Some(end) = buf.iter().position(|&b| b == self.end) {
            let msg = buf[..end]
                .iter()
                .rposition(|&b| b == self.start)
                .and_then(|start| self.body(&buf[start + 1..end]));
            buf.drain(..=end);
            if msg.is_some() {
                return msg;
            }
        }
        None
    }
}
impl Capabilities {
    pub(super) fn variants(&self, packet: &[u8]) -> Option<Vec<(u8, Option<u8>)>> {
        let (&count, body) = packet.strip_prefix(self.prefix.as_slice())?.split_first()?;
        let mut single = None;
        let mut pair = None;
        let mut case = None;
        for item in body
            .get(..count as usize * self.stride as usize)?
            .chunks_exact(usize::from(self.stride).max(1))
        {
            let code = *item.get(self.code_at as usize)?;
            if let Some((_, values)) = self.single.iter().find(|(id, _)| *id == code) {
                single = Some(values)
            }
            if let Some([_, v]) = self.pair.iter().find(|v| v[0] == code) {
                pair = Some(*v)
            }
            if let Some([_, v]) = self.case.iter().find(|v| v[0] == code) {
                case = Some(*v)
            }
        }
        if let Some(v) = pair {
            return Some(vec![(v, case)]);
        }
        Some(single?.iter().map(|&v| (v, None)).collect())
    }
}
