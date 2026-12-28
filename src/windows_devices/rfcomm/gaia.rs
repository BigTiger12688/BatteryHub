//! GAIA v1/v3/v4 framing and model-gated RFCOMM reads. Layout from PairFree's
//! docs/beyerdynamic/PROTOCOL.md (67877f47). USB HID is a different transport.
use super::Parts;
use crate::windows_devices::parts::Level;

// Socket::query accumulates bounded fragments. Never search inside a malformed
// packet for another header, or treat a notification as a query response.
pub(super) fn payload<'a>(
    mut buf: &'a [u8],
    request: &[u8],
    accept: impl Fn(&[u8]) -> bool,
) -> Option<&'a [u8]> {
    let &[
        0xff,
        version @ (1 | 3 | 4),
        0,
        size,
        vendor_hi,
        vendor_lo,
        hi,
        lo,
        ref data @ ..,
    ] = request
    else {
        return None;
    };
    let bit = if version == 1 { 0x80 } else { 1 };
    if data.len() != usize::from(size) || hi & bit != 0 || (version != 1 && lo >= 128) {
        return None;
    }
    while !buf.is_empty() {
        let &[0xff, ver @ (1 | 3 | 4), flags @ 0..=3, size, ..] = buf else {
            return None;
        };
        let (at, len) = if flags & 2 == 0 {
            (4, usize::from(size))
        } else {
            (5, usize::from(u16::from_be_bytes([size, *buf.get(4)?])))
        };
        if len > 1024 || (ver == 1 && flags & 2 != 0) {
            return None;
        }
        let (frame, rest) = buf.split_at_checked(at + 4 + len + usize::from(flags & 1))?;
        if flags & 1 != 0 && frame.iter().fold(0, |xor, byte| xor ^ byte) != 0 {
            return None;
        }
        if ver == version && frame[at..at + 4] == [vendor_hi, vendor_lo, hi | bit, lo] {
            let data = &frame[at + 4..at + 4 + len];
            // The legacy GAIA acknowledgement starts with a status byte.
            let data = if ver == 1 {
                data.strip_prefix(&[0])?
            } else {
                data
            };
            if accept(data) {
                return Some(data);
            }
        }
        buf = rest;
    }
    None
}

pub(super) fn reply(buf: &[u8], request: &[u8]) -> Option<[u8; 3]> {
    let data = payload(buf, request, |_| true)?;
    let mut slots = [255; 3];
    let n = data.len().min(slots.len());
    slots[..n].copy_from_slice(&data[..n]);
    (n > 0).then_some(slots)
}

pub(super) fn read(
    model: u16,
    single: bool,
    steps: &[(Vec<u8>, u64, u64)],
    mut query: impl FnMut(Option<&[u8]>, &[u8], u64) -> Option<[u8; 3]>,
) -> Option<Parts> {
    // SDK routes start with a framework request. Its reply may be coalesced
    // with the type reply and is not a prerequisite for the type request.
    let (init, identity, level) = match steps {
        [id, battery] => (None, id, battery),
        [setup, id, battery] => (Some(setup.0.as_slice()), id, battery),
        _ => return None,
    };
    let id = query(init, &identity.0, identity.1)?[0];
    if u16::from(id) != model {
        return None;
    }
    let slots = query(None, &level.0, level.1)?;
    if single {
        Some(Parts::single(Level::new(slots[0], false)?, false))
    } else {
        Parts::buds(slots.map(|v| Level::new(v, false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(ver: u8) -> Vec<(Vec<u8>, u64, u64)> {
        let mut steps = Vec::new();
        if ver == 3 {
            steps.push((vec![255, 3, 0, 0, 0, 29, 0, 1], 2000, 0));
        }
        for command in [0, 6] {
            steps.push((vec![255, ver, 0, 0, 46, 80, 34, command], 2000, 0));
        }
        steps
    }

    #[test]
    fn gaia_checks_wire_id_before_reading_single_and_split_levels() {
        for (ver, id, single) in [(3, 1, false), (3, 9, true), (4, 0, false), (4, 8, true)] {
            let steps = commands(ver);
            for actual in [id, id ^ 1, 255] {
                let mut calls = 0;
                let result = read(u16::from(id), single, &steps, |init, q, _| {
                    let cmd = if calls == 0 { 0 } else { 6 };
                    assert_eq!(
                        init,
                        (ver == 3 && cmd == 0).then_some([255, 3, 0, 0, 0, 29, 0, 1].as_slice())
                    );
                    assert_eq!(q, [255, ver, 0, 0, 46, 80, 34, cmd]);
                    calls += 1;
                    let mut data = Vec::new();
                    if init.is_some() {
                        data.extend([255, 3, 0, 1, 0, 29, 1, 1, 3]);
                    }
                    if cmd == 0 {
                        data.extend([255, ver, 0, 1, 46, 80, 35, 0, actual]);
                    } else {
                        data.extend([255, ver, 0, 3, 46, 80, 35, 6, 73, 21, 98]);
                    }
                    reply(&data, q)
                });
                if actual != id {
                    assert!(result.is_none());
                    assert_eq!(calls, 1);
                    continue;
                }
                assert_eq!(calls, 2);
                let mut d = crate::Device::default();
                let part = result.unwrap();
                part.apply(&mut d);
                assert!(!d.charging && d.kind == "headset");
                if single {
                    assert_eq!(d.percent, 73);
                    assert!(d.batteries.is_empty());
                } else {
                    assert_eq!(
                        d.batteries
                            .iter()
                            .map(|x| (x.name.as_str(), x.percent))
                            .collect::<Vec<_>>(),
                        [("Left", 73), ("Right", 21), ("Case", 98)]
                    );
                }
            }
        }
    }
    #[test]
    fn gaia_only_accepts_complete_correlated_replies() {
        let q = [255, 4, 0, 0, 46, 80, 34, 6];
        let b = [255, 4, 0, 1, 46, 80, 35, 6, 72];
        for i in 0..b.len() {
            assert_eq!(reply(&b[..i], &q), None);
        }
        for (i, v) in [
            (0, 0),
            (1, 3),
            (2, 4),
            (3, 0),
            (3, 2),
            (4, 0),
            (5, 0),
            (6, 34),
            (7, 0),
            (7, 134),
        ] {
            let mut bad = b;
            bad[i] = v;
            assert_eq!(reply(&bad, &q), None);
        }
        let mut buf = vec![255, 4, 0, 1, 46, 80, 35, 0, 8];
        buf.extend(b);
        assert_eq!(reply(&buf, &q), Some([72, 255, 255]));
        let mut frame = vec![255, 4, 3, 0, 1, 46, 80, 35, 6, 90];
        frame.push(frame.iter().fold(0, |v, b| v ^ b));
        assert_eq!(reply(&frame, &q), Some([90, 255, 255]));
        frame[9] ^= 1;
        assert_eq!(reply(&frame, &q), None);
        let steps = commands(4);
        for value in 0..=255 {
            for single in [false, true] {
                let result = read(8, single, &steps, |_, q, _| {
                    Some([if q[7] == 0 { 8 } else { value }, 255, 255])
                });
                assert_eq!(result.is_some(), value <= 100);
            }
        }
        let right_only = read(0, false, &steps, |_, q, _| {
            Some(if q[7] == 0 {
                [0, 255, 255]
            } else {
                [255, 75, 255]
            })
        })
        .unwrap();
        assert_eq!(right_only.levels, [None, Level::new(75, false), None]);
    }
}
