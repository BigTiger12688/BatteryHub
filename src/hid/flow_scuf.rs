//! SCUF Blitzwave single-report sessions on the cable and linked dongle.
//! Wire format and test vectors: Wireless-Device-Battery-Monitor, scuf_protocol.h.
use super::HidDevice;

fn crc(bytes: &[u8]) -> [u8; 2] {
    let mut crc = 0xffff_u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc.to_le_bytes()
}

// Only three commands are used. Their short payloads always fit one COBS block.
fn frame(header: [u8; 2], command: u16, payload: &[u8]) -> Vec<u8> {
    let mut raw = Vec::from(header);
    raw.extend(command.to_le_bytes());
    raw.extend(payload);
    raw.extend(crc(&raw));
    let mut wire = Vec::from(header);
    for run in raw[2..].split(|&b| b == 0) {
        wire.push(1 + run.len() as u8);
        wire.extend(run);
    }
    wire.push(0);
    wire
}

fn reply(host: u8, session: u8, command: u16, packet: &[u8]) -> Option<Vec<u8>> {
    let packet = match packet {
        [1 | 3, rest @ ..] => rest,
        rest => rest,
    };
    let header = packet.get(..2)?;
    if header != [4 << 2 | host << 5, 2 | session << 4] {
        return None;
    }
    let body = &packet[2..];
    let mut encoded = &body[..body.iter().position(|&b| b == 0)?];
    let mut raw = header.to_vec();
    while let Some((&distance, bytes)) = encoded.split_first() {
        let (run, rest) = bytes.split_at_checked(usize::from(distance) - 1)?;
        raw.extend(run);
        if !rest.is_empty() && distance != 255 {
            raw.push(0);
        }
        encoded = rest;
    }
    if raw.len() < 7 || raw[2..4] != command.to_le_bytes() {
        return None;
    }
    let (data, check) = raw.split_at(raw.len() - 2);
    (crc(data) == check).then(|| data[4..].to_vec())
}

fn battery(
    token: [u8; 4],
    mut send: impl FnMut(u8, u16, &[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let ack = send(0, 0, &token)?;
    let [0, session @ 0..=15, rest @ ..] = ack.as_slice() else {
        return None;
    };
    if !rest.starts_with(&token) {
        return None;
    }
    let status = send(*session, 29, &[]);
    // Hand back even a timed-out or malformed session before validating status.
    for _ in 0..2 {
        let released = send(*session, 1, &[*session]);
        if released
            .as_ref()
            .is_some_and(|r| !matches!(r.first(), None | Some(4 | 6)))
        {
            break;
        }
    }
    match status?.as_slice() {
        [0, level @ 0..=100, charging @ 0..=2, ..] => Some(vec![*level, *charging]),
        _ => None,
    }
}

pub(super) fn read(dev: &HidDevice, size: u16, host: u8, timeout: u16) -> Option<Vec<u8>> {
    if !matches!(host, 2 | 3) || !(64..=1024).contains(&size) {
        return None;
    }
    let mut token = [0; 4];
    getrandom::fill(&mut token).ok()?;
    battery(token, |session, cmd, payload| {
        let mut packet = vec![2];
        packet.extend(frame([host << 2 | 4 << 5, 1 | session << 4], cmd, payload));
        packet.resize(size.into(), 0);
        super::super::query(dev, &packet, timeout.into(), |r| {
            let data = reply(host, session, cmd, r)?;
            if cmd == 0 && data.first() == Some(&0) && data.get(2..6) != Some(&token) {
                return None;
            }
            Some(data)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_frame_crc_padding_and_session_identity() {
        assert_eq!(
            frame([0x8c, 0x11], 29, &[]),
            [0x8c, 0x11, 2, 29, 3, 0xb6, 0x17, 0]
        );
        for level in [0, 85] {
            let f = frame([0x70, 0x12], 29, &[0, level, 1]);
            assert_eq!(reply(3, 1, 29, &f).unwrap(), [0, level, 1]);
            assert!(reply(2, 1, 29, &f).is_none());
            assert!(reply(3, 2, 29, &f).is_none());
            assert!(reply(3, 1, 1, &f).is_none());
            assert!(reply(3, 1, 29, &f[..f.len() - 1]).is_none());
            let mut packet = vec![1];
            packet.extend(&f);
            packet.resize(65, 0);
            assert_eq!(reply(3, 1, 29, &packet).unwrap(), [0, level, 1]);
            packet[f.len() - 1] ^= 0x55;
            assert!(reply(3, 1, 29, &packet).is_none());
        }
    }

    #[test]
    fn release_on_failed_status_and_retry_busy_release() {
        for status in [None, Some(vec![0, 101, 1]), Some(vec![0, 70, 1])] {
            let mut sent = vec![];
            let result = battery([1; 4], |session, cmd, payload| {
                sent.push((session, cmd, payload.to_vec()));
                match cmd {
                    0 => Some(vec![0, 3, 1, 1, 1, 1]),
                    29 => status.clone(),
                    1 => Some(vec![if sent.len() == 3 { 4 } else { 0 }]),
                    _ => unreachable!(),
                }
            });
            assert_eq!(
                sent,
                [
                    (0, 0, vec![1; 4]),
                    (3, 29, vec![]),
                    (3, 1, vec![3]),
                    (3, 1, vec![3])
                ]
            );
            assert_eq!(
                result,
                (status == Some(vec![0, 70, 1])).then_some(vec![70, 1])
            );
        }
        assert!(
            battery([2; 4], |_, cmd, _| {
                assert_eq!(cmd, 0);
                Some(vec![0, 3, 1, 1, 1, 1])
            })
            .is_none()
        );
    }
}
