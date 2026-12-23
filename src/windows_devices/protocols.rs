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
fn positive(value: u8, charging: bool) -> Option<Level> {
    Level::new(value, charging).filter(|l| l.percent != 0)
}
fn frames(bytes: &[u8], start: u8) -> impl DoubleEndedIterator<Item = &[u8]> {
    bytes
        .iter()
        .enumerate()
        .filter_map(move |(index, &b)| (b == start).then_some(&bytes[index..]))
}
pub fn galaxy(data: &[u8], legacy: bool) -> Option<Parts> {
    let (som, eom) = if legacy { (0xfe, 0xee) } else { (0xfd, 0xdd) };
    frames(data, som).rev().find_map(|f| {
        let header = u16::from_le_bytes(f.get(1..3)?.try_into().ok()?);
        if !legacy && header & 0x2000 != 0 {
            return None;
        }
        let n = if legacy {
            f[2] as usize
        } else {
            (header & 0x3ff) as usize
        };
        if n < 3 || *f.get(3 + n)? != eom {
            return None;
        }
        let body = &f[3..n + 1];
        if crc16(body, false) != u16::from_le_bytes([f[n + 1], f[n + 2]]) {
            return None;
        }
        let i = match body[0] {
            0x60 => 2,
            0x61 => 3,
            _ => return None,
        };
        Parts::buds([
            positive(*body.get(i)?, false),
            positive(*body.get(i + 1)?, false),
            if legacy {
                None
            } else {
                body.get(i + 5).and_then(|v| positive(*v, false))
            },
        ])
    })
}
#[cfg(test)]
pub fn huawei_query() -> Vec<u8> {
    let mut v = vec![0x5a, 0, 9, 0, 1, 8, 1, 0, 2, 0, 3, 0];
    v.extend(crc16(&v, false).to_be_bytes());
    v
}
pub fn huawei(data: &[u8]) -> Option<Parts> {
    frames(data, 0x5a).find_map(|f| {
        let [_, a, b, 0, 1, 8 | 0x27, ..] = f else {
            return None;
        };
        let end = usize::from(u16::from_be_bytes([*a, *b])) + 3;
        if !(6..=4094).contains(&end)
            || crc16(f.get(..end)?, false).to_be_bytes() != f.get(end..end + 2)?
        {
            return None;
        }
        let mut p = &f[6..end];
        let (mut levels, mut charging) = ([0; 3], [0; 3]);
        while !p.is_empty() {
            let [kind, len, tail @ ..] = p else {
                return None;
            };
            let (value, rest) = tail.split_at_checked(*len as usize)?;
            match (kind, len) {
                (2, 3) => levels.copy_from_slice(value),
                (3, 3) => charging.copy_from_slice(value),
                _ => {}
            }
            p = rest;
        }
        Parts::buds(std::array::from_fn(|i| {
            positive(levels[i], charging[i] == 1)
        }))
    })
}
#[cfg(test)]
pub fn nothing_query() -> Vec<u8> {
    let mut v = vec![0x55, 0x60, 1, 7, 0xc0, 0, 0, 1];
    v.extend(crc16(&v, true).to_le_bytes());
    v
}
pub fn nothing(data: &[u8]) -> Option<Parts> {
    frames(data, 0x55).rev().find_map(|f| {
        let [_, 0x60, 1, a, b, len, _, _, ..] = f else {
            return None;
        };
        if !matches!((*a, *b), (7, 0xc0) | (1, 0xe0)) {
            return None;
        }
        let end = 8 + *len as usize;
        if crc16(f.get(..end)?, true).to_le_bytes() != f.get(end..end + 2)? {
            return None;
        }
        let (&count, payload) = f[8..end].split_first()?;
        let mut levels = [None; 3];
        for pair in payload.get(..2 * count as usize)?.as_chunks::<2>().0 {
            if (2..=4).contains(&pair[0]) {
                levels[pair[0] as usize - 2] = Level::packed(pair[1]);
            }
        }
        Parts::buds(levels)
    })
}
#[cfg(test)]
pub fn moto_query() -> Vec<u8> {
    let mut v = b"HEAD\x08\x00\x00\x05\x80\x00\x00\x00\x01\x00".to_vec();
    v.extend(crc32(&v).to_le_bytes());
    v.extend(b"TAIL");
    v
}
pub fn moto(data: &[u8]) -> Option<Parts> {
    frames(data, b'H').find_map(|f| {
        let rest = f.strip_prefix(b"HEAD")?;
        let n = u16::from_le_bytes(rest.get(..2)?.try_into().ok()?) as usize;
        if !(11..=4096).contains(&n)
            || rest.get(n + 6..n + 10)? != b"TAIL"
            || crc32(&f[..6 + n]).to_le_bytes() != rest[n + 2..n + 6]
        {
            return None;
        }
        let [0, 5 | 9, _, _, a, b, _, _, l, r, c, ..] = &rest[2..2 + n] else {
            return None;
        };
        let len = usize::from(u16::from_le_bytes([*a, *b]));
        if !(3..=n - 8).contains(&len) {
            return None;
        }
        Parts::buds([*l, *r, *c].map(Level::packed))
    })
}
fn be48(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |a, &b| a << 8 | u64::from(b))
}
#[derive(Default)]
pub struct Stream {
    pub model: Option<u64>,
    pub address: Option<u64>,
    pub battery: Option<Parts>,
}
pub fn stream(mut bytes: &[u8]) -> Stream {
    let mut out = Stream::default();
    while let [group, code, a, b, rest @ ..] = bytes {
        let Some((data, tail)) = rest.split_at_checked(u16::from_be_bytes([*a, *b]) as usize)
        else {
            break;
        };
        bytes = tail;
        match (*group, *code, data) {
            (3, 1, [_, _, _]) => out.model = Some(be48(data)),
            (3, 2, [_, _, _, _, _, _]) => out.address = Some(be48(data)).filter(|a| *a != 0),
            (3, 3, [one]) => out.battery = Level::packed(*one).map(|l| Parts::single(l, false)),
            (3, 3, [_, _, ..]) => {
                out.battery = Parts::buds(std::array::from_fn(|i| Level::packed(*data.get(i)?)))
            }
            _ => {}
        }
    }
    out
}
pub fn jbl(mut bytes: &[u8], expected: u64, advertised: u64) -> Option<Parts> {
    let (mut pid, mut addr, mut battery) = (None, None, None);
    while let Some(f) = frames(bytes, 0xaa).next() {
        let (head, len) = match f.get(1)? {
            0x92 | 0x96..=0x99 => (
                4,
                u16::from_be_bytes(f.get(2..4)?.try_into().ok()?) as usize,
            ),
            _ => (3, *f.get(2)? as usize),
        };
        if len > 4096 {
            return None;
        }
        let (body, tail) = f[head..].split_at_checked(len)?;
        bytes = tail;
        if f[1] != 0x12 {
            continue;
        }
        match body {
            [0, 0x42, a, b] => pid = Some(u16::from_be_bytes([*a, *b])),
            [0, 0x48, rest @ ..] if rest.len() == 6 => addr = Some(be48(rest)),
            [0, 0x44, h] => battery = Level::packed(*h),
            _ => {}
        }
    }
    if pid != Some(0x2107)
        || (advertised != expected
            && addr != Some(expected)
            && addr != Some(expected.swap_bytes() >> 16))
    {
        return None;
    }
    Some(Parts::single(battery?, true))
}
#[cfg(test)]
pub fn soundcore_request(id: u8) -> Vec<u8> {
    let mut packet = vec![8, 0xee, 0, 0, 0, 1, id, 10, 0];
    packet.push(sum(&packet));
    packet
}
pub fn soundcore_body(data: &[u8], id: u8) -> Option<Vec<u8>> {
    frames(data, 9).rev().find_map(|f| {
        let [_, 0xff, 0, 0, 1, 1, cmd, a, b, ..] = f else {
            return None;
        };
        let n = usize::from(u16::from_le_bytes([*a, *b]));
        if *cmd != id || !(10..=1024).contains(&n) || sum(f.get(..n - 1)?) != *f.get(n - 1)? {
            return None;
        }
        Some(f[9..n - 1].to_vec())
    })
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
        Self::configured(
            name,
            &crate::hid::system::source("soundcore")
                .unwrap()
                .audio
                .unwrap(),
        )
    }
    pub fn configured(name: &str, a: &crate::hid::system::Audio) -> Self {
        let (factor, offset) = a
            .scales
            .iter()
            .find(|(names, _, _)| names.iter().any(|n| name.contains(n)))
            .map_or((0, 0), |(_, f, o)| (*f, *o));
        Self {
            factor,
            offset,
            dual: false,
            config: a.clone(),
        }
    }
    pub fn identify(&mut self, body: &[u8]) {
        let Some(serial) = body.windows(16).enumerate().find_map(|(i, w)| {
            if i > 0
                && (body[i - 1].is_ascii_digit() || body[i - 1] == b'.')
                && !(i >= 5
                    && body[i - 3] == b'.'
                    && body[i - 5..i - 3]
                        .iter()
                        .chain(&body[i - 2..i])
                        .all(u8::is_ascii_digit))
            {
                return None;
            }
            (w[0] == b'3'
                && w[1..4].iter().all(u8::is_ascii_digit)
                && w[4..]
                    .iter()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
            .then_some(w)
        }) else {
            return;
        };
        let code = &serial[..4];
        if let Some((_, factor, offset)) =
            self.config.codes.iter().find(|(codes, _, _)| {
                codes.is_empty() || codes.iter().any(|n| n.as_bytes() == code)
            })
        {
            self.factor = *factor;
            self.offset = *offset;
        }
        self.dual = code[1] == b'9' || self.config.dual.iter().any(|v| v.as_bytes() == code);
    }
    pub fn decode(&self, values: &[u8], charging: &[u8]) -> Option<Parts> {
        let level = |i: usize| {
            let v = *values.get(i)?;
            let factor = match (self.factor, v) {
                (_, 101..) => return None,
                (0, 0..=5) => 20,
                (0, 6..=10) => 10,
                (0, _) => 1,
                (f, _) => f,
            };
            Level::new(
                v.saturating_add(self.offset)
                    .saturating_mul(factor)
                    .min(100),
                charging.get(i) == Some(&1),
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
        if self.dual {
            self.decode(body.get(2..4)?, body.get(4..6)?)
        } else {
            self.decode(body.get(..1)?, body.get(1..2)?)
        }
    }
}
pub fn sony_frame(kind: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut raw = vec![kind, seq];
    raw.extend((payload.len() as u32).to_be_bytes());
    raw.extend(payload);
    raw.push(sum(&raw));
    let mut out = vec![0x3e];
    for b in raw {
        if matches!(b, 0x3c..=0x3e) {
            out.extend([0x3d, b & 0xef])
        } else {
            out.push(b)
        }
    }
    out.push(0x3c);
    out
}
fn sony_body(mut bytes: &[u8]) -> Option<(u8, u8, Vec<u8>)> {
    let mut raw = Vec::new();
    while let Some((&b, rest)) = bytes.split_first() {
        if b == 0x3d {
            let (&escaped, tail) = rest.split_first()?;
            if !matches!(escaped, 0x2c..=0x2e) {
                return None;
            }
            raw.push(escaped | 0x10);
            bytes = tail;
        } else {
            raw.push(b);
            bytes = rest;
        }
    }
    let n = u32::from_be_bytes(raw.get(2..6)?.try_into().ok()?) as usize;
    if raw.len() != n.checked_add(7)? || raw[1] > 1 || sum(&raw[..6 + n]) != raw[6 + n] {
        return None;
    }
    Some((raw[0], raw[1], raw[6..6 + n].to_vec()))
}
pub fn sony_next(buf: &mut Vec<u8>) -> Option<(u8, u8, Vec<u8>)> {
    while let Some(end) = buf.iter().position(|&b| b == 0x3c) {
        let msg = buf[..end]
            .iter()
            .rposition(|&b| b == 0x3e)
            .and_then(|start| sony_body(&buf[start + 1..end]));
        buf.drain(..=end);
        if msg.is_some() {
            return msg;
        }
    }
    None
}
pub fn sony_caps(packet: &[u8]) -> Option<Vec<(u8, Option<u8>)>> {
    let [7, 0, n, body @ ..] = packet else {
        return None;
    };
    let (mut single, mut dual, mut case) = (None, None, None);
    for pair in body.get(..2 * (*n as usize))?.as_chunks::<2>().0 {
        let t = pair[0] & 15;
        match pair[0] {
            0x20 | 0x28 => single = Some(t),
            0x21 | 0x29 => dual = Some(t),
            0x22 | 0x2a => case = Some(t),
            _ => {}
        }
    }
    if let Some(t) = dual {
        return Some(vec![(t, case)]);
    }
    Some(if single? == 8 {
        vec![(8, None), (0, None)]
    } else {
        vec![(0, None)]
    })
}
pub fn sony_battery(p: &[u8]) -> Option<Parts> {
    match p {
        [0x11 | 0x23 | 0x25, 0, l, c, ..] | [0x23 | 0x25, 8, l, c, ..] => {
            Some(Parts::single(Level::new(*l, *c == 1)?, false))
        }
        [0x11 | 0x23 | 0x25, 1, l, a, r, b, ..] | [0x23 | 0x25, 9, l, a, r, b, ..] => {
            Parts::buds([positive(*l, *a == 1), positive(*r, *b == 1), None])
        }
        [0x11 | 0x23 | 0x25, 10, l, c, ..] | [0x23 | 0x25, 2, l, c, ..] => {
            Parts::buds([None, None, positive(*l, *c == 1)])
        }
        _ => None,
    }
}
