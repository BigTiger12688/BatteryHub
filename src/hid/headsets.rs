//! Serial framing shared by Windows transports.
fn checksum(b: &[u8]) -> u8 {
    b.iter().copied().fold(0, u8::wrapping_add)
}

pub(crate) fn sony_request(id: u16) -> [u8; 14] {
    let [lo, hi] = id.to_le_bytes();
    let mut r = [2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, lo, hi, 0];
    r[13] = checksum(&r[6..13]);
    r
}

#[cfg(test)]
fn sony_payload(r: &[u8], id: u16) -> Option<&[u8]> {
    let [2, len @ 14..=62, body @ ..] = r else {
        return None;
    };
    let packet = body.get(..*len as usize)?;
    sony_body(packet, id)
}

pub(crate) fn sony_body(packet: &[u8], id: u16) -> Option<&[u8]> {
    if !(14..=258).contains(&packet.len()) {
        return None;
    }
    let (&sum, data) = packet.split_last()?;
    if !matches!(
        data,
        [4, 0xFF, _, 0, 0x96, 0xC3, 0x10..=0x1F, 4, 0x10 | 0xA0, ..]
    ) || data[9..11] != id.to_le_bytes()
        || data[2] as usize + 3 != packet.len()
        || checksum(&data[3..]) != sum
    {
        return None;
    }
    data.get(11..)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sony_packet_and_transaction_checks() {
        assert_eq!(
            sony_request(2),
            [2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, 2, 0, 0xA1]
        );
        // H9 event from upstream sony_inzone_protocol_test.cpp with HID envelope.
        let mut r = [
            2, 14, 4, 0xFF, 11, 0, 0x96, 0xC3, 0x14, 4, 0x10, 2, 0, 0, 50, 0xB5,
        ];
        assert_eq!(sony_payload(&r, 2), Some(&[0, 50][..]));
        assert!(sony_payload(&r, 3).is_none());
        assert!(sony_payload(&r[..15], 2).is_none());
        r[15] ^= 1;
        assert!(sony_payload(&r, 2).is_none());
    }
}
