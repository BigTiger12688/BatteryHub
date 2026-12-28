//! Read-only MIY BHP. See PairFree docs/beyerdynamic/PROTOCOL.md (67877f47).
//! Only GET_API_VERSION, framework info, BHP version and BHP status are sent.
use super::{Parts, gaia};
use crate::windows_devices::parts::Level;

// All fields we use are singular varints or length-delimited submessages.
// Parse the entire bounded message, including unknown fields. An absent field
// is distinct from zero. Neither truncated fields nor duplicate values win.
fn varint(buf: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for shift in (0..=63).step_by(7) {
        let (&byte, rest) = buf.split_first()?;
        if shift == 63 && byte > 1 {
            return None;
        }
        *buf = rest;
        n |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(n);
        }
    }
    None
}

#[derive(Clone, Copy)]
struct Message<'a>(&'a [u8]);
impl<'a> Message<'a> {
    fn field(self, key: u64) -> Option<Option<&'a [u8]>> {
        let mut data = self.0;
        let mut found = None;
        while !data.is_empty() {
            let tag = varint(&mut data)?;
            if !(8..=u32::MAX as u64).contains(&tag) {
                return None;
            }
            let n = match tag & 7 {
                0 => {
                    let mut rest = data;
                    varint(&mut rest)?;
                    data.len() - rest.len()
                }
                1 => 8,
                2 => usize::try_from(varint(&mut data)?).ok()?,
                5 => 4,
                _ => return None,
            };
            let (bytes, rest) = data.split_at_checked(n)?;
            data = rest;
            if tag >> 3 == key >> 3 && (tag != key || found.replace(bytes).is_some()) {
                return None;
            }
        }
        Some(found)
    }
    fn nested(self, id: u64) -> Option<Self> {
        Some(Self(self.field(id * 8 + 2)??))
    }
    fn number(self, id: u64) -> Option<u64> {
        varint(&mut self.field(id * 8)??)
    }
    fn optional(self, id: u64) -> Option<u64> {
        match self.field(id * 8)? {
            Some(mut bytes) => varint(&mut bytes),
            None => Some(0),
        }
    }
    fn valid(self, command: u8) -> Option<Self> {
        if self.optional(4)? != 0 {
            return None;
        }
        if let Some(header) = self.field(10)?
            && let Some(mut cmd) = Message(header).field(8)?
            && varint(&mut cmd)? != u64::from(command)
        {
            return None;
        }
        // Never use part of a multi-chunk protobuf as a complete read.
        if let Some(next) = self.field(18)?
            && Message(next).optional(1)? != 0
        {
            return None;
        }
        Some(self)
    }
}

pub(super) fn response(data: &[u8], request: &[u8], side: Option<u8>) -> Option<Vec<u8>> {
    gaia::payload(data, request, |bytes| {
        side.is_none_or(|channel| {
            Message(bytes).nested(1).and_then(|h| h.number(3)) == Some(u64::from(channel))
        })
    })
    .map(<[u8]>::to_vec)
}

fn request(version: u8, command: u8, side: Option<u8>) -> Vec<u8> {
    let mut bytes = vec![255, version, 0, if side.is_some() { 6 } else { 2 }];
    if version == 1 {
        bytes.extend([0x2e, 0x50, 0, command]);
    } else {
        bytes.extend([0, 0x1d, 0x80, command]);
    }
    bytes.extend([0x18, 0]); // chunk zero
    if let Some(channel) = side {
        bytes.extend([0x0a, 2, 0x18, channel]);
    }
    bytes
}

pub(super) fn read(
    model: u16,
    single: bool,
    handshake: &[u8],
    mut query: impl FnMut(Option<&[u8]>, &[u8], Option<u8>) -> Option<Vec<u8>>,
) -> Option<Parts> {
    let api = query(None, handshake, None)?;
    let &version @ (1 | 3 | 4) = api.first()? else {
        return None;
    };
    let framework = [255, version, 0, 0, 0, 29, 0, 1];
    let identity = query(
        (version != 1).then_some(framework.as_slice()),
        &request(version, 0, None),
        None,
    )?;
    let info = Message(&identity).valid(0)?.nested(5)?;
    let protocol = info.nested(1)?;
    if info.nested(3)?.number(1)? != u64::from(model) || protocol.number(1)? & (1 << 21) == 0 {
        return None;
    }
    let limit = protocol.optional(2)?;
    let mut status = |side| {
        let req = request(version, 21, side);
        if limit != 0 && limit < (req.len() - 8) as u64 {
            return None;
        }
        let bytes = query(None, &req, side)?;
        let msg = Message(&bytes).valid(21)?;
        let n = u8::try_from(msg.nested(15)?.number(2)?).ok()?;
        let channel = msg.nested(1).and_then(|h| h.number(3));
        Some((channel, Level::new(n, false)?))
    };
    let first = status(None);
    if single {
        return Some(Parts::single(first?.1, false));
    }
    // TWS channel 0 is right, 1 is left. Never infer the side from request order.
    let mut levels = [None; 3];
    for channel in [0u8, 1] {
        let matches = |(actual, _): &(Option<u64>, Level)| *actual == Some(u64::from(channel));
        levels[1 - channel as usize] = first
            .filter(matches)
            .or_else(|| status(Some(channel)).filter(matches))
            .map(|(_, level)| level);
    }
    Parts::buds(levels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::system;
    fn identity(id: u8) -> Vec<u8> {
        vec![0x2a, 11, 0x0a, 5, 8, 128, 128, 128, 1, 0x1a, 2, 8, id]
    }
    fn answer(q: &[u8], bytes: &[u8]) -> Vec<u8> {
        let mut wire = q[..8].to_vec();
        if q[1] == 1 {
            wire[6] |= 128;
            wire.push(0);
        } else {
            wire[6] |= 1;
        }
        wire.extend(bytes);
        wire[3] = (wire.len() - 8) as u8;
        wire
    }
    #[test]
    fn bhp_negotiates_all_versions_and_routes_four_models() {
        for (name, id) in [
            ("Blue Byrd (2nd gen.)", 1),
            ("Blue BYRD ANC", 2),
            ("Xelento 2 wireless", 3),
            ("Free BYRD", 4),
        ] {
            let mut group = super::super::super::bluetooth::Group::default();
            group.name = name.into();
            let model = super::super::identify(&group).unwrap();
            assert_eq!(model.rule(), "beyerdynamic-bhp");
            assert_eq!(model.product, Some(u16::from(id)));
            assert_eq!(model.single, id != 4);
            assert_eq!(
                system::source(model.rule()).unwrap().services,
                ["00001107d10211e19b2300025b00a5a5"]
            );
            let steps = system::commands(model.rule()).unwrap();
            for v in [1, 3, 4] {
                let mut calls = 0;
                let p = read(
                    model.product.unwrap(),
                    model.single,
                    &steps[0].0,
                    |init, q, side| {
                        calls += 1;
                        let cmd = if calls == 2 { 0 } else { 21 };
                        if calls == 1 {
                            assert_eq!(q, [255, 1, 0, 0, 0, 10, 3, 0]);
                        } else {
                            assert_eq!(q[1], v);
                            if v == 1 {
                                assert_eq!(q[4..8], [46, 80, 0, cmd]);
                            } else {
                                assert_eq!(q[4..8], [0, 29, 128, cmd]);
                            }
                            assert_eq!(&q[8..10], &[24, 0]);
                            if let Some(s) = side {
                                assert_eq!(q[10..], [10, 2, 24, s]);
                            }
                        }
                        assert_eq!(
                            init,
                            (calls == 2 && v != 1)
                                .then_some([255, v, 0, 0, 0, 29, 0, 1].as_slice())
                        );
                        let data = match calls {
                            1 => vec![v, 1, 0],
                            2 => identity(id),
                            3 => vec![122, 2, 16, 68],
                            _ => vec![
                                10,
                                2,
                                24,
                                side.unwrap(),
                                122,
                                2,
                                16,
                                if side == Some(0) { 83 } else { 25 },
                            ],
                        };
                        let mut all = init.map(|f| answer(f, &[v])).unwrap_or_default();
                        all.extend(answer(q, &data));
                        for n in 0..all.len() {
                            assert!(response(&all[..n], q, side).is_none());
                        }
                        response(&all, q, side)
                    },
                )
                .unwrap();
                let mut d = crate::Device::default();
                p.apply(&mut d);
                p.configure(model.rule(), &mut d).unwrap();
                if id == 4 {
                    assert_eq!(calls, 5);
                    assert_eq!(
                        d.batteries
                            .iter()
                            .map(|c| (c.name.as_str(), c.percent))
                            .collect::<Vec<_>>(),
                        [("Left", 25), ("Right", 83)]
                    );
                } else {
                    assert_eq!(calls, 3);
                    assert_eq!(d.percent, 68);
                    assert!(d.batteries.is_empty());
                }
            }
        }
    }

    #[test]
    fn bhp_rejects_unsupported_truncated_or_ambiguous_data() {
        let hello = [255, 1, 0, 0, 0, 10, 3, 0];
        let mut error = answer(&hello, &[3]);
        error[8] = 1;
        assert!(response(&error, &hello, None).is_none());
        let mut no_status = identity(4);
        no_status[8] = 2;
        for id in [
            identity(2),
            no_status,
            vec![42, 255],
            vec![8, 128],
            vec![255; 11],
            [identity(4), vec![32, 1]].concat(),
            [identity(4), vec![18, 2, 8, 1]].concat(),
        ] {
            let mut calls = 0;
            assert!(
                read(4, false, &hello, |_, _, _| {
                    calls += 1;
                    Some(if calls == 1 { vec![3] } else { id.clone() })
                })
                .is_none()
            );
            assert_eq!(calls, 2);
        }
        let right = [10, 2, 24, 0, 122, 2, 16, 75];
        let left = [10, 2, 24, 1, 122, 2, 16, 0];
        let q = request(3, 21, Some(1));
        assert_eq!(response(&answer(&q, &right), &q, Some(1)), None);
        assert_eq!(
            response(
                &[answer(&q, &right), answer(&q, &left)].concat(),
                &q,
                Some(1)
            ),
            Some(left.to_vec())
        );
        for bad in [
            vec![122, 2, 16, 101],
            vec![122, 2, 16, 255],
            vec![122, 4, 16, 2, 16, 3],
            vec![122, 0],
            vec![122, 2, 16, 6, 32, 2],
            vec![122, 2, 16, 4, 10, 2, 8, 3],
        ] {
            assert!(
                read(1, true, &hello, |_, q, _| Some(match q[7] {
                    _ if q == hello => vec![1],
                    0 => identity(1),
                    _ => bad.clone(),
                }))
                .is_none()
            );
        }
        let p = read(4, false, &hello, |_, q, side| match (q[7], side) {
            _ if q == hello => Some(vec![4]),
            (0, _) => Some(identity(4)),
            (21, Some(1)) => Some(left.to_vec()),
            _ => None,
        })
        .unwrap();
        assert_eq!(p.levels, [Level::new(0, false), None, None]);
    }
}
