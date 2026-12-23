//! Protocol captures and generated boundary cases, based on upstream tests.
//! These unit tests never enumerate hardware or open a radio.
use super::*;
fn pct(parts: Parts) -> [Option<u8>; 3] {
    parts.levels.map(|v| v.map(|n| n.percent))
}
fn rejects_truncation(bytes: &[u8], read: impl Fn(&[u8]) -> Option<Parts>) {
    for i in 0..bytes.len() {
        assert!(
            read(&bytes[..i]).is_none(),
            "accepted partial packet at {i}"
        )
    }
}
#[test]
fn galaxy_v2_and_original() {
    // GalaxyBudsClient ExtendedStatusUpdate vectors from upstream.
    let mut plus = [
        0xfd, 0x1b, 0x10, 0x61, 13, 0, 87, 84, 1, 0, 0x11, 101, 0, 0, 0, 3, 0, 0x22, 1, 4, 1, 4, 1,
        0, 0, 0, 3, 0, 0x1e, 0x55, 0xdd,
    ];
    let legacy = [
        0xfe, 1, 0x12, 0x61, 3, 0, 70, 95, 1, 0, 0, 0, 0, 2, 1, 7, 0, 0x22, 1, 0xa5, 0x75, 0xee,
    ];
    assert_eq!(
        pct(galaxy(&plus, false).unwrap()),
        [Some(87), Some(84), None]
    );
    assert_eq!(
        pct(galaxy(&legacy, true).unwrap()),
        [Some(70), Some(95), None]
    );
    assert_eq!(galaxy(&legacy, false), None);
    rejects_truncation(&plus, |v| galaxy(v, false));
    plus[6] ^= 1;
    assert_eq!(galaxy(&plus, false), None);
    let mut frame = vec![0xfd, 10, 0, 0x60, 0, 40, 20, 0, 0, 0, 80];
    frame.extend(crc16(&frame[3..], false).to_le_bytes());
    frame.push(0xdd);
    assert_eq!(
        pct(galaxy(&frame, false).unwrap()),
        [Some(40), Some(20), Some(80)]
    );
    frame[2] |= 0x20;
    assert_eq!(galaxy(&frame, false), None);
}
#[test]
fn huawei_validates_nested_tlv() {
    assert_eq!(crc16(b"123456789", false), 0x31c3);
    assert_eq!(huawei_query().len(), 14);
    for (id, expected) in [
        ("huawei", huawei_query()),
        ("moto", moto_query()),
        ("nothing", nothing_query()),
    ] {
        assert_eq!(crate::hid::system::query(id, 0).unwrap().0, expected);
    }
    for (i, v) in [5, 3, 4, 1].into_iter().enumerate() {
        assert_eq!(
            crate::hid::system::query("soundcore", i).unwrap().0,
            soundcore_request(v)
        )
    }

    let mut frame = vec![0x5a, 0, 13, 0, 1, 8, 2, 3, 90, 80, 65, 3, 3, 0, 1, 1];
    let mut checksum = crc16(&frame, false);
    frame.extend(checksum.to_be_bytes());
    rejects_truncation(&frame, huawei);
    let values = huawei(&frame).unwrap();
    assert_eq!(
        values.levels,
        [
            Level::new(90, false),
            Level::new(80, true),
            Level::new(65, true)
        ]
    );
    frame[7] = 4;
    checksum = crc16(&frame[..16], false);
    frame[16..].copy_from_slice(&checksum.to_be_bytes());
    assert_eq!(huawei(&frame), None);
    frame[7] = 3;
    assert_eq!(huawei(&frame), None);
}
#[test]
fn nothing_command_push_and_noise() {
    assert_eq!(crc16(b"123456789", true), 0x4b37);
    assert_eq!(nothing_query().len(), 10);
    let mut frame = vec![0x55, 0x60, 1, 7, 0xc0, 7, 0, 2, 3, 2, 85, 3, 228, 4, 60];
    frame.extend(crc16(&frame, true).to_le_bytes());
    let values = nothing(&frame).unwrap();
    assert_eq!(
        values.levels,
        [
            Level::new(85, false),
            Level::new(100, true),
            Level::new(60, false)
        ]
    );
    rejects_truncation(&frame, nothing);
    let mut event = vec![0x55, 0x60, 1, 1, 0xe0, 7, 0, 2, 3, 2, 42, 3, 255, 4, 218];
    event.extend(crc16(&event, true).to_le_bytes());
    frame.extend([0, 17, 0x55]);
    frame.extend(event);
    assert_eq!(pct(nothing(&frame).unwrap()), [Some(42), None, Some(90)]);
    *frame.last_mut().unwrap() ^= 1;
    assert_eq!(nothing(&frame), Some(values));
}
#[test]
fn moto_validates_envelope_and_crc() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    assert_eq!(moto_query().len(), 22);
    let mut reply = b"HEAD\x0b\x00\x00\x09\x00\x00\x03\x00\x02\x00\xff\xdd\x46".to_vec();
    reply.extend(crc32(&reply).to_le_bytes());
    reply.extend(b"TAIL");
    rejects_truncation(&reply, moto);
    assert_eq!(
        moto(&reply).unwrap().levels,
        [None, Level::new(93, true), Level::new(70, false)]
    );
    reply[14] ^= 1;
    assert_eq!(moto(&reply), None);
}
#[test]
fn message_stream_keeps_complete_items() {
    let data = [
        3, 1, 0, 3, 0x15, 0xae, 0x46, 3, 2, 0, 6, 1, 2, 3, 4, 5, 6, 3, 3, 0, 3, 0xff, 23, 0xac,
    ];
    let info = stream(&data);
    assert_eq!(info.model, Some(0x15ae46));
    assert_eq!(info.address, Some(0x010203040506));
    assert_eq!(
        info.battery.unwrap().levels,
        [None, Level::new(23, false), Level::new(44, true)]
    );
    rejects_truncation(&data, |v| stream(v).battery);
    assert_eq!(stream(&data[..16]).address, None);
    assert_eq!(stream(&data[..16]).model, info.model);
}
#[test]
fn flip_requires_both_product_and_address() {
    let mut data = vec![
        0xaa, 0x12, 3, 0, 0x44, 0x8a, 0xaa, 0x12, 4, 0, 0x42, 0x21, 7,
    ];
    let addr = 0x010203040506;
    assert!(jbl(&data, addr, 42).is_none());
    data.extend([0xaa, 0x12, 8, 0, 0x48, 1, 2, 3, 4, 5, 6]);
    assert!(jbl(&data, addr, 42).unwrap().speaker);
    assert_eq!(
        jbl(&data, 0x060504030201, 42).unwrap().levels[0],
        Level::new(10, true)
    );
    rejects_truncation(&data, |v| jbl(v, addr, 42));
    data[12] = 8;
    assert!(jbl(&data, addr, addr).is_none());
}
#[test]
fn soundcore_level_state_and_model_scales() {
    assert_eq!(soundcore_request(3), [8, 0xee, 0, 0, 0, 1, 3, 10, 0, 4]);
    let q30 = [9, 255, 0, 0, 1, 1, 3, 11, 0, 1, 25];
    let mut scale = Scale::default();
    scale.identify(b"04.333028AABBCCDDEEFF");
    assert_eq!(
        scale
            .decode(&soundcore_body(&q30, 3).unwrap(), &[1])
            .unwrap()
            .levels[0],
        Level::new(20, true)
    );
    assert_eq!(soundcore_body(&q30, 4), None);
    assert_eq!(soundcore_body(&q30[..10], 3), None);
    let dual = [9, 255, 0, 0, 1, 1, 3, 12, 0, 3, 4, 32];
    let body = soundcore_body(&dual, 3).unwrap();
    assert_eq!(
        scale.decode(&body, &[1, 0]).unwrap().levels,
        [Level::new(60, true), Level::new(80, false), None]
    );
    assert_eq!(
        Scale::by_name("liberty 5")
            .decode(&[0], &[])
            .unwrap()
            .levels[0],
        Level::new(10, false)
    );
    assert_eq!(
        Scale::by_name("liberty 4 pro")
            .decode(&[82], &[])
            .unwrap()
            .levels[0],
        Level::new(82, false)
    );
    scale.identify(b"01.2301.233959ABCDEF012345");
    assert_eq!(
        pct(scale.state(&[0, 0, 3, 4, 1, 0]).unwrap()),
        [Some(30), Some(40), None]
    );
}
#[test]
fn sony_escape_resync_and_caps() {
    let payload = [0x23, 9, 0x3e, 0, 0x3c, 1, 0x3d];
    let mut buf = vec![0x3e, 0x3d, 0x3c, 0x3e, 77];
    let mut message = sony_frame(12, 1, &payload);
    let end = message.pop().unwrap();
    buf.extend(message);
    assert!(sony_next(&mut buf).is_none());
    buf.push(end);
    assert_eq!(sony_next(&mut buf), Some((12, 1, payload.to_vec())));
    assert_eq!(
        sony_battery(&payload).unwrap().levels,
        [Level::new(62, false), Level::new(60, true), None]
    );
    assert_eq!(
        sony_caps(&[7, 0, 2, 0x29, 0, 0x22, 1]),
        Some(vec![(9, Some(2))])
    );
    assert_eq!(
        sony_caps(&[7, 0, 1, 0x28, 0]),
        Some(vec![(8, None), (0, None)])
    );
    assert_eq!(sony_caps(&[7, 0, 2, 0x28, 0]), None);
    assert!(sony_battery(&[0x11, 0x09, 60, 1]).is_none());
    let mut bad = sony_frame(12, 0, &payload);
    bad[2] ^= 1;
    assert!(sony_next(&mut bad).is_none());
}
#[test]
fn malformed_streams_do_not_panic() {
    let mut data = [0u8; 65];
    let mut x = 0x900du32;
    for i in 0..600 {
        for b in &mut data {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (x >> 24) as u8
        }
        data[0] = [0xfd, 0xfe, 0xaa, 0x55, 0x5a, 9, 0x3e][i % 7];
        let p = &data[..i % 66];
        let _ = (
            galaxy(p, false),
            galaxy(p, true),
            jbl(p, 4, 0),
            nothing(p),
            huawei(p),
            stream(p),
            moto(p),
            soundcore_body(p, 1),
            sony_next(&mut p.to_vec()),
            sony_battery(p),
            sony_caps(p),
        );
    }
}
