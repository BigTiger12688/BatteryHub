//! MIY legacy properties over SPP. The service number is local to the
//! current connection. See PairFree docs/beyerdynamic/PROTOCOL.md.
use super::Parts;
use crate::windows_devices::parts::Level;

fn frame<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    // Some Aventho firmware prefixes the first frame with extra bytes.
    let start = bytes.iter().position(|&b| b == 0x55)?;
    let input = bytes.get(start..)?;
    let size = u16::from_be_bytes([*input.get(1)?, *input.get(2)?]) as usize;
    if !(5..=1024).contains(&size) {
        return None;
    }
    let (packet, rest) = input.split_at_checked(size)?;
    *bytes = rest;
    Some(&packet[3..])
}

pub(super) fn battery_service(mut bytes: &[u8]) -> Option<u8> {
    let mut found = None;
    let mut seen = [false; 256];
    loop {
        let packet = frame(&mut bytes)?;
        let [_, flags, id, uuid @ .., 0xaa] = packet else {
            return None;
        };
        if *id == 255 {
            return found;
        }
        if *id == 0 || std::mem::replace(&mut seen[usize::from(*id)], true) {
            return None;
        }
        let battery = uuid == [0x2a, 0x19]
            || (uuid.len() == 16
                && uuid.starts_with(&[0x2a, 0x19])
                && uuid[2..].iter().all(|&b| b == 0))
            || uuid
                == [
                    0, 0, 0x2a, 0x19, 0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
                ];
        if flags & 0x80 != 0 && battery && found.replace(*id).is_some() {
            return None;
        }
    }
}

pub(super) fn level(mut bytes: &[u8], service: u8) -> Option<Parts> {
    while !bytes.is_empty() {
        match frame(&mut bytes)? {
            [id, value] | [id, value, 0xaa] if *id == service => {
                return Some(Parts::single(Level::new(*value, false)?, false));
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn miy_discovers_readable_sig_battery_before_polling() {
        for name in [
            "Amiron wireless",
            "Aventho wireless",
            "Blue Byrd",
            "Lagoon ANC",
            "Xelento wireless",
        ] {
            let mut group = super::super::Group::default();
            group.name = name.into();
            let model = super::super::identify(&group).unwrap();
            assert_eq!(model.rule(), "beyerdynamic-miy");
        }
        let data = [
            0x55, 0, 9, 0, 0x80, 0x18, 0x2a, 0x19, 0xaa, 0x55, 0, 7, 0, 0, 255, 0xaa,
        ];
        for i in 0..data.len() {
            assert_eq!(battery_service(&data[..i]), None);
        }
        assert_eq!(battery_service(&data), Some(0x18));
        for (i, x) in [(2, 0), (4, 0x40), (5, 0), (7, 0x18), (8, 0), (14, 3)] {
            let mut bad = data;
            bad[i] = x;
            assert_eq!(battery_service(&bad), None);
        }
        assert_eq!(battery_service(&[&data[..9], &data[..]].concat()), None);
        let mut long = vec![0, 0x55, 0, 23, 0, 0x80, 27, 0x2a, 0x19];
        long.extend([0; 14]);
        long.extend(&data[8..]);
        assert_eq!(battery_service(&long), Some(27));
        assert_eq!(
            level(&[0x55, 0, 6, 24, 99, 0xaa], 24).unwrap().levels[0],
            Level::new(99, false)
        );
        assert_eq!(
            level(&[0x55, 0, 5, 24, 72], 24).unwrap().levels[0],
            Level::new(72, false)
        );
        assert!(level(&[0x55, 0, 5, 23, 72], 24).is_none());
        assert!(level(&[0x55, 0, 5, 24, 101], 24).is_none());
    }
}
