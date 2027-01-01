//! Small status-only fixtures from the public reports indexed in docs/audits.
//! Check the command, collection, parser and counterexamples without opening HID.
use super::*;

fn route(key: &str) -> Flow {
    let f = engine::BASE.configs.load(key).unwrap().flows[0].clone();
    assert!(f.valid(), "{key}");
    f
}

#[test]
fn split_feature_and_input_must_use_the_correct_interface_and_reply() {
    for key in [
        "047D:80D6",
        "14A5:C009",
        "260D:1062",
        "260D:1079",
        "260D:1125",
        "260D:2017",
        "3299:006A",
        "3299:006C",
        "3299:006E",
    ] {
        let f = route(key);
        let (iface, kind) = if key == "260D:2017" {
            (3, "headset")
        } else {
            (1, "mouse")
        };
        assert!(f.matches_layout(iface, 0xff01, 0, [17, 0, 0]), "{key}");
        assert!(!f.matches_layout(iface + 1, 0xff01, 0, [17, 0, 0]));
        assert!(!f.matches_layout(iface, 0xff01, 0, [16, 0, 0]));
        assert_eq!(f.steps[0].send_on, Some([0xff02, 2, iface as u16, 17, 17]));
        let mut r = [0; 17];
        r[..8].copy_from_slice(&[9, 4, 0, 0, 0, 0, 68, 1]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73]);
        assert_eq!(d.kind, kind);
        assert_eq!((d.percent, d.charging), (68, true));
        assert!(f.simulate(&q).is_none());
        assert!(f.simulate(&r[..16]).is_none());
        r[7] = 0;
        assert!(!f.simulate(&r).unwrap().1.charging);
        r[6] = 101;
        assert!(f.simulate(&r).is_none());
        r[6] = 90;
        r[1] = 3;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn unnumbered_status_is_not_a_request_echo_or_the_transient_startup_zero() {
    for (key, kind, levels) in [
        ("0DB0:1620", "keyboard", &[64, 67][..]),
        ("0DB0:1FC6", "mouse", &[26][..]),
    ] {
        let f = route(key);
        assert!(f.matches_layout(1, 0xff, 1, [65, 65, 0]));
        assert!(!f.matches_layout(1, 0xff, 1, [64, 64, 0]));
        assert!(f.steps[0].pad_output);
        let mut r = [0; 64];
        r[..8].copy_from_slice(&[13, 176, 1, 0, 0, 0, 5, 2]);
        for &pct in levels {
            r[8] = pct;
            r[9] = 2;
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q, [0, 13, 176, 1, 0, 0, 0, 5]);
            assert_eq!(d.kind, kind);
            assert_eq!((d.percent, d.charging), (pct.into(), false));
            assert!(f.simulate(&r[..63]).is_none());
            r[9] = 1;
            assert!(f.simulate(&r).unwrap().1.charging);
        }
        r[8] = 100;
        assert!(!f.simulate(&r).unwrap().1.charging);
        for (count, power) in [(0, 1), (0, 2), (101, 2), (50, 3), (255, 1)] {
            r[8] = count;
            r[9] = power;
            assert!(f.simulate(&r).is_none());
        }
        r[7..10].fill(0);
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn numbered_status_preserves_state_bit_and_little_endian_voltage() {
    let f = route("214E:0032");
    assert!(f.matches_layout(3, 0xff00, 1, [64; 3]));
    assert!(f.steps[0].pad_output);
    let mut r = [0; 64];
    r[..7].copy_from_slice(&[40, 18, 1, 22, 0, 0, 67]);
    for (pct, mv) in [(92, 4130u16), (94, 4157), (97, 4166)] {
        r[7] = pct;
        r[8..10].copy_from_slice(&mv.to_le_bytes());
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [41, 1, 1, 22, 0, 64]);
        assert_eq!(
            (d.percent, d.millivolts, d.charging),
            (pct.into(), mv.into(), false)
        );
        r[7] |= 0x80;
        let d = f.simulate(&r).unwrap().1;
        assert_eq!((d.percent, d.charging), (pct.into(), true));
    }
    r[7] = 0xff;
    assert!(f.simulate(&r).is_none());
    r[7] = 92;
    r[3] = 21;
    assert!(f.simulate(&r).is_none());
}

#[test]
fn pyramid_requires_a_status_payload_not_an_async_event() {
    let f = route("3854:0302");
    let wire = route("3854:0201");
    assert!(wire.alias("HORUSAF").is_some() && wire.alias("PYRAMID_DONGLE").is_none());
    assert!(f.matches_layout(2, 0xff60, 97, [65, 65, 0]));
    assert!(f.alias("PYRAMID_DONGLE").is_some());
    assert!(f.alias("HORUSAF").is_none());
    assert!(f.steps[0].pad_output);
    let mut r = [0; 64];
    for (a, b, pct, lo) in [(0x18, 0x85, 46, 0x70), (0x61, 0x21, 47, 0x6b)] {
        r[..16].copy_from_slice(&[1, 11, 19, 0, 1, 0, a, b, 1, 10, pct, lo, 14, 0, 255, 255]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 1, 139, 0, 0, 1, 0, 255, 255]);
        assert_eq!(d.percent, i32::from(pct));
        assert_eq!(d.kind, "mouse");
        check_handoff(d, wire.simulate(&r).unwrap().1);
        assert!(f.simulate(&r[..15]).is_none());
    }
    r[10] = 101;
    assert!(f.simulate(&r).is_none());
    r[10] = 47;
    r[8..10].fill(8);
    assert!(f.simulate(&r).is_none());
}

#[test]
fn plaintext_pad_rejects_empty_and_wrong_subcommands() {
    for (key, pct) in [("20BC:5158", 84), ("20BC:5159", 83), ("20BC:5174", 100)] {
        let f = route(key);
        assert!(f.matches_layout(1, 255, 3, [64, 64, 0]));
        assert!(!f.matches_layout(1, 1, 5, [15, 0, 0]));
        let mut r = [0; 64];
        r[..9].copy_from_slice(&[2, 21, pct, 0, 0x50, 1, 0, 0xf0, 0x0f]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [2, 21]);
        assert_eq!(d.kind, "gamepad");
        assert_eq!((d.percent, d.charging), (i32::from(pct), false));
        r[4] = 0x51;
        r[2] = 84;
        assert!(f.simulate(&r).unwrap().1.charging);
        r[3] = 1;
        assert!(f.simulate(&r).is_none());
        r[2..].fill(0);
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn shared_wired_keyboard_ids_do_not_claim_the_display_channel_or_unrelated_models() {
    for key in ["0C45:8009", "0C45:800A"] {
        let f = route(key);
        assert!(f.matches_layout(3, 0xff13, 1, [65; 3]));
        assert!(!f.matches_layout(2, 0xff68, 97, [65, 4097, 0]));
        assert!(f.alias("AK820").is_some());
        for name in [
            "AK980 PRO",
            "LT104",
            "AULA-S75Pro",
            "AK820 Max",
            "2.4G Dongle",
            "",
        ] {
            assert!(f.alias(name).is_none());
        }
        assert_eq!(f.steps[0].fill_feature, Some(0));
        assert_eq!(f.steps[0].delay, 60);
        let mut r = [0; 65];
        r[..3].copy_from_slice(&[0, 32, 1]);
        for level in 0..=255u8 {
            r[4] = level;
            let observed = f.simulate(&r).map(|(q, d)| {
                assert_eq!(q, [0, 32, 1]);
                d.percent
            });
            let expected = match level {
                1..=100 => Some(level.into()),
                255 => Some(100),
                _ => None,
            };
            assert_eq!(observed, expected);
        }
    }
}

fn padded<const N: usize>(header: &[u8]) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..header.len()].copy_from_slice(header);
    bytes
}

fn check_handoff(radio: Device, cable: Device) {
    assert_eq!(radio.key, cable.key);
    assert_eq!(cable.via, super::super::CABLE);
    assert!(cable.live() && radio.live());
    for order in [[radio.clone(), cable.clone()], [cable.clone(), radio]] {
        let mut rows = std::collections::BTreeMap::new();
        for d in order {
            super::super::combine(&mut rows, d);
        }
        assert_eq!(rows.len(), 1);
        let d = &rows[&cable.key];
        assert_eq!(
            (&d.via, d.percent, d.charging),
            (&cable.via, cable.percent, cable.charging)
        );
    }
}

#[test]
fn v2_property_reads_keep_command_status_charge_and_tenths_separate() {
    let mut dongle = None;
    for (key, endpoint, raw) in [
        ("1B1C:2B42", 1, 660u16),
        ("1B1C:2B42", 1, 940),
        ("1B1C:2B1B", 1, 180),
        ("1B1C:2B43", 0, 970),
        ("1B1C:2B40", 0, 750),
    ] {
        let f = route(key);
        assert!(f.matches_layout(1, 0xff42, 1, [65, 65, 0]));
        assert!(!f.matches_layout(2, 0xff42, 2, [65, 0, 0]));
        let frame =
            |v: u16| padded::<64>(&[endpoint, 0, 1, 2, 0, v as u8, (v >> 8) as u8]).to_vec();
        let mut calls = vec![];
        let d = f
            .execute(|s, q, _, accept| {
                assert!(s.pad_output);
                assert_eq!(q, [0, endpoint, 1, 1, 2, 15 + calls.len() as u8]);
                let r = if calls.is_empty() {
                    frame(raw)
                } else {
                    frame(endpoint as u16 + 1)
                };
                calls.push(q.to_vec());
                accept(&r).then_some(r)
            })
            .unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            (d.percent, d.charging, d.full),
            ((raw / 10).into(), endpoint == 0, false)
        );
        if key == "1B1C:2B42" {
            dongle = Some(d)
        } else if endpoint == 0 {
            check_handoff(dongle.clone().unwrap(), d);
        }
        let mut prefixed = vec![0];
        prefixed.extend(frame(raw));
        let only = f.decode_samples(&[prefixed]).unwrap();
        assert_eq!(only.percent, i32::from(raw / 10));
        assert!(!only.full && !only.charging);
        assert!(!f.decode_samples(&[frame(710), frame(3)]).unwrap().full);
        assert_eq!(
            f.decode_samples(&[frame(1000), frame(3)]).unwrap().full,
            key != "1B1C:2B1B"
        );
        for v in [0, 1, 2, 3, 1001, 65535] {
            assert!(f.decode_samples(&[frame(v), frame(660)]).is_none());
        }
        for pos in [0, 2, 3, 4] {
            let mut bad = frame(raw);
            bad[pos] ^= 1;
            assert!(f.decode_samples(&[bad]).is_none());
        }
    }
}

#[test]
fn use_actual_levels_for_the_same_mouse_on_radio_and_usb() {
    let get = |key, level, charging, mv: u16| {
        let f = route(key);
        assert!(f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
        assert_eq!(f.descriptor, Some([8, 17, 17]));
        let mut r = padded::<17>(&[8, 4, 0, 0, 0, 2, level, charging, (mv >> 8) as u8, mv as u8]);
        r[16] = r[..16].iter().fold(85u8, |a, b| a.wrapping_sub(*b));
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(
            (d.percent, d.charging, d.millivolts),
            (level.into(), charging == 1, i32::from(mv))
        );
        assert!(f.simulate(&q).is_none());
        r[6] ^= 1;
        assert!(f.simulate(&r).is_none());
        d
    };
    check_handoff(get("3554:F524", 40, 0, 3830), get("3554:F526", 95, 1, 4197));
}

#[test]
fn feature_only_mouse_requires_live_flags_and_the_right_revision() {
    let f = route("374A:A337");
    assert_eq!(f.release, Some(0x800));
    assert!(f.matches_layout(2, 65535, 2, [0, 0, 65]));
    assert!(!f.matches_layout(1, 65535, 2, [0, 0, 65]));
    for pct in [48, 72] {
        let mut r = padded::<65>(&[0, 0, 0, pct, 1, 0, 1, 2]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 247]);
        assert_eq!(d.percent, i32::from(pct));
        for (pos, val) in [(3, 255), (5, 1), (4, 0), (1, 247)] {
            let saved = r[pos];
            r[pos] = val;
            assert!(f.simulate(&r).is_none());
            r[pos] = saved;
        }
    }
}

#[test]
fn receiver_and_wired_headset_have_their_own_report_ids() {
    let read = |key, id, kind, pct, power| {
        let f = route(key);
        assert!(f.matches_layout(3, 0xff02, 2, [64, 64, 0]));
        assert_eq!(f.descriptor, Some([u16::from(id), 64, 64]));
        let mut r = padded::<64>(&[id, 53, 187, kind, 0, 1, pct, power]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [id, 53, 187, 1]);
        assert_eq!((d.percent, d.charging), (i32::from(pct), power == 1));
        for index in [0, 3, 5] {
            r[index] ^= 1;
            assert!(f.simulate(&r).is_none());
            r[index] ^= 1;
        }
        d
    };
    check_handoff(
        read("35BB:A00B", 208, 10, 65, 0),
        read("35BB:A211", 224, 7, 68, 1),
    );
}

#[test]
fn keyboard_status_checks_collection_checksum_charge_and_noise() {
    let f = route("19F5:8F10");
    assert!(f.matches_layout(1, 1, 0, [65, 65, 0]));
    let mut v = padded::<64>(&[170, 5, 0, 0, 56, 128, 0, 0]);
    v[40] = 77;
    v[3] = v[4..].iter().copied().fold(0u8, u8::wrapping_add);
    let (q, d) = f.simulate(&v).unwrap();
    assert_eq!(q, [0, 85, 5, 0, 184, 56, 128, 0, 0]);
    assert_eq!(d.percent, 77);
    for pos in [1, 3, 40, 63] {
        v[pos] ^= 1;
        assert!(f.simulate(&v).is_none());
        v[pos] ^= 1;
    }
    let f = route("413C:211D");
    assert!(f.matches_layout(1, 0xff00, 1, [65; 3]));
    assert_eq!(f.steps[0].size, 0);
    for (pct, charge) in [(37, 0), (92, 4)] {
        let mut r = padded::<64>(&[14, 161, pct, charge]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 14, 161]);
        assert_eq!((d.percent, d.charging), (pct.into(), charge == 4));
        r[3] = 3;
        assert!(f.simulate(&r).is_none());
        r[2..].fill(0);
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn es_feature_status_does_not_accept_pending_or_other_properties() {
    let read = |key, level, power| {
        let f = route(key);
        assert!(f.matches_layout(1, 0xff05, 1, [0, 0, 64]));
        let frame = |cmd, state, value| padded::<64>(&[14, 165, cmd, state, 1, value]).to_vec();
        assert_eq!(f.steps[0].request, [14, 165, 11, 1, 1]);
        assert_eq!(f.steps[1].request, [14, 165, 16, 1, 1]);
        for r in [
            frame(11, 3, 15),
            frame(255, 1, 1),
            frame(11, 1, 21),
            frame(11, 1, 255),
            frame(16, 1, 1),
        ] {
            assert!(f.decode_samples(&[r]).is_none());
        }
        let d = f
            .decode_samples(&[frame(11, 1, level), frame(16, 1, power)])
            .unwrap();
        assert_eq!((d.percent, d.charging), (i32::from(level) * 5, power == 1));
        assert!(
            !f.decode_samples(&[frame(11, 1, level), frame(16, 3, 1)])
                .unwrap()
                .charging
        );
        d
    };
    check_handoff(read("3710:5602", 13, 0), read("3710:9604", 14, 1));
    assert_ne!(read("3710:9605", 9, 0).key, route("3710:9604").key);
}

#[test]
fn shared_pad_cable_requires_an_identified_controller_before_querying() {
    let cable = route("3537:0575");
    // The charging dock can expose the same report sizes and usage.
    assert!(cable.matches_layout(-1, 0xfff0, 0x40, [64, 64, 0]));
    assert!(cable.needs_product_identity());
    for name in ["GameSir-Cyclone 2", "GAMESIR CYCLONE 2"] {
        assert_eq!(cable.alias(name), Some("GameSir Cyclone 2"));
    }
    for name in ["", "Gamepad", "GameSir G7 Pro 8K", "GameSir-Cyclone 2 Dock"] {
        assert_eq!(cable.alias(name), None);
    }
    assert!(route("3537:100B").aliases.is_empty());
}

#[test]
fn pad_cable_requires_status_and_does_not_relabel_an_empty_reply() {
    let f = route("3537:0575");
    assert_eq!(f.key, route("3537:100B").key);
    let mut r = padded::<64>(&[18]);
    assert!(f.simulate(&r).is_none());
    r[35] = 1;
    r[36] = 84;
    let (q, d) = f.simulate(&r).unwrap();
    assert_eq!(q, [15, 3]);
    assert_eq!((d.percent, d.charging), (84, true));
    r[36] = 101;
    assert!(f.simulate(&r).is_none());
}

#[test]
fn passive_keyboard_keeps_control_input_zero_and_ignores_lighting_events() {
    let read = |key, v| {
        let f = route(key);
        assert!(f.listen && f.steps[0].request.is_empty());
        assert_eq!(f.initial_input, Some(0));
        assert!(f.matches_layout(4, 0xffc1, 1, [65, 0, 0]));
        let r = padded::<64>(&[18, v]);
        let d = f.simulate(&r).unwrap().1;
        let mut control = vec![0];
        control.extend(r);
        assert_eq!(f.simulate(&control).unwrap().1.percent, d.percent);
        assert_eq!(
            (d.percent, d.charging),
            ((i32::from(v & 127) - 1) * 5, v & 128 != 0)
        );
        for header in [[188, 0], [18, 0], [18, 22], [18, 255]] {
            assert!(f.simulate(&padded::<64>(&header)).is_none());
        }
        d
    };
    check_handoff(read("1038:1630", 19), read("1038:1632", 148));
}

#[test]
fn short_mouse_status_requires_plausible_millivolts() {
    let f = route("17EF:6135");
    assert!(f.matches_layout(2, 1, 0, [65, 65, 0]));
    for lo in [26, 27] {
        let mut r = padded::<64>(&[11, 1, lo, 15, 60]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 11]);
        assert_eq!((d.percent, d.millivolts), (60, 3840 + i32::from(lo)));
        r[3] = 11;
        r[2] = 0;
        assert!(f.simulate(&r).is_none());
        r[3] = 15;
        r[0] = 13;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn headset_link_must_pass_integrity_before_the_level_request() {
    let f = route("36EB:1087");
    assert!(f.matches_layout(3, 0x8c, 1, [64, 64, 0]));
    let frame = |cmd, status, value, check: u16| {
        let mut r = padded::<64>(&[2, cmd, 1, status, value]);
        r[62..].copy_from_slice(&check.to_be_bytes());
        r.to_vec()
    };
    let link = frame(16, 0, 1, 0x71e1);
    let battery = frame(18, 0, 100, 0x6709);
    assert_eq!(f.steps[0].request, frame(16, 0, 0, 0x4b43));
    assert_eq!(f.steps[1].request, frame(18, 0, 0, 0x7112));
    for (reply, pct) in [(battery.clone(), 100), (frame(18, 0, 99, 0xc267), 99)] {
        let d = f.decode_samples(&[link.clone(), reply]).unwrap();
        assert_eq!(d.percent, pct);
        assert!(!d.charging && !d.full);
    }
    assert!(
        f.decode_samples(&[link.clone(), frame(18, 1, 0, 0x3f2a)])
            .is_none()
    );
    for damaged in [
        frame(16, 0, 0, 0x4b43),
        frame(16, 0, 1, 0x71e0),
        frame(16, 0, 1, 0xe171),
    ] {
        let mut sends = 0;
        let d = f.execute(|_, _, _, accept| {
            sends += 1;
            accept(&damaged).then(|| damaged.clone())
        });
        assert_eq!(sends, 1);
        assert!(d.is_none());
    }
    for pos in 0..64 {
        let mut bad = battery.clone();
        bad[pos] ^= 1;
        assert!(f.decode_samples(&[link.clone(), bad]).is_none());
    }
}

#[test]
fn controller_checks_the_entire_declared_payload_and_not_the_padding() {
    let f = route("2DC8:2069");
    assert!(f.matches_layout(1, 0xffa0, 1, [64, 64, 0]));
    assert!(!f.matches_layout(-1, 1, 5, [15, 0, 0]));
    let mut r = padded::<64>(&[2, 5, 0, 0, 192, 0, 46, 0, 127, 5, 46]);
    r[18..32].copy_from_slice(&[102, 32, 0, 57, 100, 0, 0, 0, 214, 2, 76, 173, 248, 80]);
    for mode in [4, 5] {
        r[1] = mode;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [129, 133, 192]);
        assert_eq!(d.percent, 57);
        for pos in [4, 6, 8, 9, 18, 21, 63] {
            r[pos] ^= 1;
            assert!(f.simulate(&r).is_none());
            r[pos] ^= 1;
        }
    }
    for length in [0, 3, 5, 47, 255] {
        r[6] = length;
        assert!(f.simulate(&r).is_none());
    }
    r[6] = 6;
    r[8..10].copy_from_slice(&0x0000u16.to_le_bytes());
    assert!(f.simulate(&r).is_none());
    r[8..10].copy_from_slice(&0xd772u16.to_le_bytes());
    r[24..].fill(0xa5);
    assert_eq!(f.simulate(&r).unwrap().1.percent, 57);
    r[23] ^= 1;
    assert!(f.simulate(&r).is_none());
}

#[test]
fn controller_frame_is_bound_to_the_battery_map_and_its_checksum() {
    let f = route("4131:3519");
    assert!(f.matches_layout(4, 0xff80, 1, [65, 65, 0]));
    let mut r = padded::<64>(&[
        165, 26, 204, 131, 161, 99, 14, 161, 101, 0, 161, 114, 131, 162, 109, 98, 77, 162, 115, 98,
        0, 162, 99, 115, 0, 105,
    ]);
    let (q, d) = f.simulate(&r).unwrap();
    assert_eq!(q, [0, 165, 8, 204, 129, 161, 99, 14, 12]);
    assert_eq!((d.percent, d.charging), (77, false));
    r[24] = 1;
    assert!(f.simulate(&r).is_none());
    r[25] += 1;
    assert!(f.simulate(&r).unwrap().1.charging);
    for (pos, val) in [(6, 15), (9, 1), (14, 110), (16, 0), (16, 101)] {
        let mut bad = r;
        bad[pos] = val;
        bad[25] = bad[..25].iter().copied().fold(0u8, u8::wrapping_add);
        assert!(f.simulate(&bad).is_none());
    }
}

#[test]
fn cable_keyboard_checks_packet_type_and_preserves_charge_flags() {
    let f = route("372E:103E");
    assert!(f.matches_layout(2, 0xff60, 97, [64, 64, 0]));
    let mut r = padded::<64>(&[9, 135, 0, 0, 1, 0, 2, 60]);
    for (flags, pct) in [(0, 60), (16, 61), (32, 62), (1, 100)] {
        r[7] = pct;
        r[8] = flags;
        r[63] = r[..63].iter().fold(255u8, |x, y| x.wrapping_sub(*y));
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(&q[..6], &[9, 135, 0, 0, 1, 0]);
        assert_eq!(q[63], 110);
        assert_eq!(
            (d.percent, d.charging, d.full),
            (pct.into(), flags >= 16, flags == 1)
        );
        assert!(f.simulate(&q).is_none());
        r[63] ^= 1;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn radio_link_precedes_measurement_and_usb_uses_only_the_measurement() {
    let radio = route("03F0:0BB8");
    let cable = route("03F0:0AB8");
    assert!(radio.matches_layout(2, 0xff90, 0xff00, [64; 3]));
    assert!(!radio.matches_layout(1, 65535, 1, [0, 0, 65]));
    let active = padded::<64>(&[83, 1, 1]).to_vec();
    let mut sample = padded::<64>(&[81, 2, 47, 0, 28, 0, 232, 14]).to_vec();
    assert!(
        radio
            .decode_samples(&[padded::<64>(&[83, 1, 0]).to_vec(), sample.clone()])
            .is_none()
    );
    let d = radio.decode_samples(&[active, sample.clone()]).unwrap();
    assert_eq!((d.percent, d.millivolts, d.charging), (47, 3816, false));
    sample[3] = 2;
    let (q, usb) = cable.simulate(&sample).unwrap();
    assert_eq!(q, [80, 2]);
    assert!(usb.charging);
    check_handoff(d, usb);
}

#[test]
fn four_grades_remain_text_and_notifications_do_not_cross_properties() {
    for (key, page, usage) in [("054C:0FAF", 0xff90, 0xff00), ("054C:0FAE", 0xff00, 1)] {
        let f = route(key);
        assert!(f.matches_layout(2, page, usage, [65; 3]));
        let status = |op, id, v| padded::<64>(&[op, id, 0, 1, v]).to_vec();
        for (i, label) in ["Low", "Medium", "Good", "High"].iter().enumerate() {
            let level = status(160, 4, i as u8);
            let d = f
                .decode_samples(&[level.clone(), status(153, 2, 1)])
                .unwrap();
            assert_eq!(&d.level, label);
            assert!(d.charging && !d.full);
            let d = f
                .decode_samples(&[status(153, 3, i as u8), status(160, 9, 0)])
                .unwrap();
            assert_eq!(&d.level, label);
            assert!(!d.charging);
            assert!(!f.decode_samples(&[level]).unwrap().charging);
        }
        for bad in [
            status(153, 2, 1),
            status(160, 9, 1),
            status(160, 4, 4),
            padded::<64>(&[160, 4]).to_vec(),
        ] {
            assert!(f.decode_samples(&[bad]).is_none());
        }
    }
}

#[test]
fn bridged_audio_discovers_both_indices_and_rejects_stale_acks_and_events() {
    let f = route("046D:0B45");
    assert!(f.matches_layout(3, 0xffa0, 1, [64, 64, 0]));
    assert!(!f.matches_layout(3, 0xff13, 1, [62, 62, 0]));
    for (bridge, feature, pct, power) in [(3, 5, 93, 2), (4, 12, 78, 0)] {
        let mut n = 0;
        let d = f
            .execute(|s, q, _, accept| {
                assert!(s.pad_output);
                let (expected, reply): (&[u8], &[u8]) = match n {
                    0 => (
                        &[80, 35, 5, 0, 0, 1, 0, 3],
                        &[80, 35, 6, 0, 0, 1, bridge, 0, 1],
                    ),
                    1 => (
                        &[80, 35, 10, 0, bridge, 17, 0, 5, 0, 0, 1, 1, 4],
                        &[80, 35, 11, 0, bridge, 16, 0, 6, 0, 0, 1, feature, 0, 3],
                    ),
                    2 => (
                        &[80, 35, 8, 0, bridge, 17, 0, 3, 0, feature, 1],
                        &[
                            80, 35, 11, 0, bridge, 16, 0, 6, 0, feature, 1, pct, 80, power,
                        ],
                    ),
                    _ => panic!("unexpected extra query"),
                };
                assert_eq!(q, expected);
                let mut raw = padded::<64>(reply);
                assert!(!accept(&[80, 35, 3, 0, bridge, 17]));
                if n != 0 {
                    for idx in [2, 3, 4, 5, 6, 7, 8, 9, 10] {
                        raw[idx] ^= 1;
                        assert!(!accept(&raw));
                        raw[idx] ^= 1;
                    }
                }
                n += 1;
                accept(&raw).then(|| raw.to_vec())
            })
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!((d.percent, d.charging), (pct.into(), power > 0));
    }
}

#[test]
fn status_byte_checks_come_before_keyboard_charge_mask_and_checksum() {
    let f = route("19F5:2620");
    assert!(f.matches_layout(3, 1, 0, [65, 65, 0]));
    assert!(!f.matches_layout(1, 1, 0, [65, 65, 0]));
    for (status, raw, expected) in [
        (0xff, 0, None),
        (0xff, 66, None),
        (0, 0, None),
        (0, 0xff, None),
        (0, 66, Some((66, false))),
        (0, 0xc2, Some((66, true))),
    ] {
        let mut r = padded::<65>(&[
            0,
            0xaa,
            5,
            status,
            0x21_u8.wrapping_add(raw),
            1,
            32,
            0,
            0,
            raw,
        ]);
        for b in [&r[..], &r[1..]] {
            assert_eq!(
                f.simulate(b).map(|(q, d)| {
                    assert_eq!(q, [0, 85, 5, 0, 33, 1, 32, 0, 0]);
                    (d.percent, d.charging)
                }),
                expected
            );
        }
        r[64] = 1;
        assert!(f.simulate(&r).is_none());
    }
    let id = (0x379a, 0x0300);
    assert!(super::super::boards::matched(id.0, id.1));
    let cfg = engine::BASE.configs.load("379A:0300").unwrap();
    let ep = &cfg.endpoints[0];
    assert!(ep.matches(3, (0xff60, 0x61), (33, 33, 0)));
    assert!(!ep.matches(4, (0xff60, 0x61), (65, 65, 0)));
    assert_eq!(
        engine::report(id, "Sonix")
            .decode(&[32, 1, 0, 62])
            .unwrap()
            .percent,
        62
    );
}

#[test]
fn replaceable_cell_level_never_infers_charging_from_an_unrelated_flag() {
    let f = route("0B05:1A24");
    assert!(f.matches_layout(2, 0xff01, 1, [65, 65, 0]));
    assert!(!f.matches_layout(4, 0xffc1, 1, [65, 65, 0]));
    let mut r = padded::<64>(&[18, 7, 0, 0, 52, 0, 0, 0, 0, 1]);
    let (q, d) = f.simulate(&r).unwrap();
    assert_eq!(q, [0, 18, 7]);
    assert_eq!((d.percent, d.charging), (52, false));
    r[4] = 0;
    assert!(f.simulate(&r).is_none());
    r[4] = 101;
    assert!(f.simulate(&r).is_none());
}

#[test]
fn nearlink_cable_and_receiver_use_distinct_ids_and_collections() {
    let read = |id, report, pg, level, charge| {
        let f = route(id);
        assert!(f.matches_layout(1, pg, 1, [64, 64, 0]));
        assert!(!f.matches_layout(1, pg ^ 1, 1, [64, 64, 0]));
        let mut r = padded::<64>(&[report, 13, 5, 26, 0, 0, 0, 0, level, charge]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!((q[0], q[3]), (report, 26));
        assert_ne!(&q[1..3], &[0, 0]);
        assert_eq!((d.percent, d.charging), (level as i32, charge != 0));
        r[0] ^= 1;
        assert!(f.simulate(&r).is_none());
        r[0] = report;
        r[3] = 27;
        assert!(f.simulate(&r).is_none());
        d
    };
    check_handoff(
        read("373B:108C", 5, 0xffb3, 42, 0),
        read("373B:108B", 4, 0xffb2, 43, 1),
    );
}

#[test]
fn page_status_rejects_other_commands_and_keeps_field_order_scoped_to_the_profile() {
    for (radio, cable, self_target) in [
        ("0047", "0046", false),
        ("0022", "0021", false),
        ("003B", "003A", false),
        ("006B", "006A", true),
        ("0033", "0032", true),
        ("0084", "0054", true),
        ("0050", "", false),
    ] {
        let read = |pid: &str, is_self: bool| {
            let f = route(&format!("373E:{pid}"));
            assert!(f.matches_layout(2, 65535, 0, [0, 0, 65]));
            assert!(!f.matches_layout(2, 65535, 1, [9, 0, 0]));
            let mut r = padded::<65>(&[0, 0xa1, 0, 0, 2, 0, 131, 1, 91]);
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q, [0, 0, 0, if is_self { 0 } else { 2 }, 2, 0, 131]);
            assert_eq!((d.percent, d.charging), (91, true));
            assert_eq!(f.simulate(&r[1..]).unwrap().1.percent, 91);
            r[7] = 91;
            r[8] = 0;
            assert_eq!(
                f.simulate(&r).map(|(_, d)| (d.percent, d.charging)),
                (pid == "0047").then_some((91, false))
            );
            r[8] = 49;
            assert!(f.simulate(&r).is_none());
            r[7] = 0;
            r[6] = 130;
            assert!(f.simulate(&r).is_none());
            r[6] = 131;
            r[8] = 255;
            assert!(f.simulate(&r).is_none());
            d
        };
        let main = read(radio, false);
        if !cable.is_empty() {
            check_handoff(main, read(cable, self_target));
        }
    }
}

#[test]
fn wired_status_uses_the_report_size_and_checks_the_mouse_identity() {
    for (pid, radio) in [(0x10, 0x10), (0x12, 0x30), (0x18, 0x31)] {
        let f = route(&format!("248A:FF{pid:02X}"));
        assert!(f.matches_layout(2, 140, 1, [33, 33, 1001]));
        let step = &f.steps[0];
        assert!(matches!(step.op, Op::Control));
        assert_eq!(step.control_size(1001), Some(21));
        let mut r = padded::<21>(&[81, 6, 1, 0, 138, 36, pid, 255, 0, 0, 0, 48, 1]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, padded::<21>(&[81, 6]));
        assert_eq!((d.percent, d.charging), (48, true));
        assert_eq!(d.key, format!("hid:248A:FF{radio:02X}"));
        assert_eq!(d.via, super::super::CABLE);
        r[11] = 100;
        r[12] = 2;
        assert!(f.simulate(&r).unwrap().1.full);
        for (pos, value) in [(1, 3), (6, pid + 1), (10, 1), (11, 255), (12, 3)] {
            let mut wrong = r;
            wrong[pos] = value;
            assert!(f.simulate(&wrong).is_none());
        }
    }
}

#[test]
fn duplex_status_requires_its_own_collection_and_a_checksum_in_every_profile() {
    let seal = |mut r: [u8; 17]| {
        r[16] = r[..16].iter().fold(85u8, |x, y| x.wrapping_sub(*y));
        r
    };
    let radio = seal(padded::<17>(&[8, 4, 0, 0, 0, 2, 55, 0, 15, 60]));
    let cable = seal(padded::<17>(&[8, 4, 0, 0, 0, 2, 95, 1, 15, 236]));
    for key in [
        "33E4:3854",
        "3554:F501",
        "3554:F507",
        "3554:F508",
        "3554:F50D",
        "3554:F50F",
        "3554:F517",
        "3554:F523",
        "3554:F535",
        "3554:F53C",
        "3554:F57C",
        "3554:F57D",
        "3554:F5F6",
        "3554:F5F7",
        "3554:FB1A",
        "3554:FB45",
        "3710:3414",
        "3710:3507",
        "3710:3524",
        "3710:5502",
        "3710:5504",
        "3710:7503",
        "373B:101A",
        "373B:101B",
        "373B:1040",
        "373B:104B",
        "373B:111A",
        "373B:11D8",
        "373B:11D9",
        "373B:11FE",
        "373B:1244",
        "373B:1278",
        "373B:129D",
        "373B:12A7",
        "373B:12CC",
        "3770:0100",
    ] {
        let f = route(key);
        assert_eq!(f.steps.len(), 1);
        assert_eq!(
            f.kind,
            if key == "373B:1244" {
                "keyboard"
            } else {
                "mouse"
            }
        );
        assert_eq!(
            f.steps[0].op,
            if key == "373B:1278" {
                Op::SetOutput
            } else {
                Op::Output
            }
        );
        assert_eq!(f.descriptor, Some([8, 17, 17]));
        assert!(f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
        assert!(!f.matches_layout(1, 0xff02, 2, [17, 0, 17]));
        assert!(!f.matches_layout(1, 0xff03, 2, [17, 17, 0]));
        let (q, d) = f.simulate(&radio).unwrap();
        assert_eq!(q, seal(padded::<17>(&[8, 4])));
        assert_eq!((d.percent, d.charging, d.millivolts), (55, false, 3900));
        assert!(f.simulate(&q).is_none());
        assert!(f.simulate(&radio[..16]).is_none());
        for (i, v) in [(0, 9), (1, 3), (2, 1), (5, 0), (6, 0), (6, 101), (7, 2)] {
            let mut bad = radio;
            bad[i] = v;
            assert!(f.simulate(&seal(bad)).is_none(), "{key} {i}");
        }
        let mut damaged = radio;
        damaged[9] += 1;
        assert!(f.simulate(&damaged).is_none());
    }
    assert!(route("3554:F523").matches_layout(2, 0xff02, 2, [17, 17, 0]));
    for (r, c) in [
        ("3554:F508", "3554:F507"),
        ("3554:F50D", "3554:F50F"),
        ("3554:F57C", "3554:F57D"),
        ("3554:F5F7", "3554:F5F6"),
        ("3710:5502", "3710:3524"),
        ("373B:1040", "373B:104B"),
        ("373B:1278", "373B:12A7"),
        ("373B:12CC", "373B:129D"),
    ] {
        let a = route(r).simulate(&radio).unwrap().1;
        let b = route(c).simulate(&cable).unwrap().1;
        assert_eq!((b.percent, b.charging, b.millivolts), (95, true, 4076));
        check_handoff(a, b);
    }
}

#[test]
fn keyboard_device_info_uses_only_the_small_channel() {
    let f = route("0C45:80A1");
    assert!(f.matches_layout(2, 0xff68, 97, [65, 65, 0]));
    assert!(!f.matches_layout(3, 0xff67, 97, [0, 4097, 65]));
    let mut v = padded::<64>(&[85, 16, 56, 0, 0, 0, 1, 0]);
    v[25] = 58;
    v[26] = 1;
    let (q, d) = f.simulate(&v).unwrap();
    assert_eq!(q, [0, 170, 16, 56, 0, 0, 0, 1, 0]);
    assert_eq!((d.percent, d.charging), (58, true));
    v[25] = 0;
    assert!(f.simulate(&v).is_none());
    v[25] = 58;
    v[2] = 24;
    assert!(f.simulate(&v).is_none());
    let cfg = engine::config("3434:D027");
    let accepts = |page, usage, len| {
        cfg.endpoints
            .iter()
            .filter(|e| e.matches(1, (page, usage), (len, len, 0)))
            .count()
    };
    assert_eq!(accepts(0xff60, 97, 33), 1);
    assert_eq!(accepts(0xffc1, 1, 65), 1);
    assert_eq!(accepts(1, 2, 8), 0);
}

#[test]
fn shared_model_bytes_are_not_brand_names_and_placeholder_charge_is_not_full() {
    let cfg = engine::config("249A:5C2F");
    for (i, (page, usage)) in [(1, 0), (0xff01, 16)].into_iter().enumerate() {
        let f = &cfg.flows[i];
        assert!(f.matches_layout(2, page, usage, [33, 33, 0]));
        assert!(!f.matches_layout(2, 140, 1, [33, 33, 0]));
        let read = |model: &[u8], level, power, online| {
            let mut v = [0u8; 32];
            v[0] = 16;
            v[4..8].copy_from_slice(model);
            v[12..15].copy_from_slice(&[power, level, online]);
            v[31] = v[4..31].iter().copied().fold(0u8, u8::wrapping_add);
            let d = f.simulate(&v).unwrap().1;
            v[31] ^= 1;
            assert!(f.simulate(&v).is_none());
            d
        };
        let d = read(b"M220", 49, 0, 1);
        assert_eq!(d.name, "Valkyrie VK M3 Lite");
        assert_eq!((d.percent, d.charging), (49, false));
        let d = read(b"M220", 100, 1, 1);
        assert!(d.connected && d.charging && !d.full && d.percent < 0);
        assert_eq!(read(b"M220", 100, 0, 1).percent, 100);
        assert_eq!(read(b"M220", 62, 1, 1).percent, 62);
        assert_eq!(read(b"M500", 100, 1, 1).percent, 100);
        assert!(!read(b"M500", 73, 0, 0).connected);
        assert!(!read(b"M620", 52, 0, 1).name.contains("AJ620"));
    }
}

#[test]
fn distinct_feature_lengths_are_alternatives_not_repeated_attempts_of_the_same_route() {
    for key in ["2717:50FC", "4C4A:4155"] {
        let fallback = engine::config(key);
        assert_eq!(alternatives(&fallback.flows, &fallback.flows[1]).count(), 0);
        assert!(alternatives(&fallback.flows, &fallback.flows[0]).eq([&fallback.flows[1]]));
    }
    for key in ["5253:1020", "5253:1021"] {
        let cfg = engine::config(key);
        let long = &cfg.flows[0];
        let short = &cfg.flows[1];
        let padded = &cfg.flows[2];
        assert!(alternatives(&cfg.flows, long).eq([short, padded]));
        assert!(alternatives(&cfg.flows, short).eq([padded]));
        assert_eq!(padded.key, long.key);
        assert!(padded.steps[0].descriptor_size);
        for (f, id) in [(long, 18), (short, 17)] {
            assert!(f.matches_layout(2, 0xff01, 1, [65; 3]));
            assert!(!f.matches_layout(2, 0xff0b, 260, [61; 3]));
            let mut v = vec![255; if id == 17 { 21 } else { 65 }];
            v[..6].copy_from_slice(&[id, 249, 0xac, 0xad, 0xce, 0xff]);
            v[10] = 246;
            v[11] = 255 - 61;
            let (q, d) = f.simulate(&v).unwrap();
            assert_eq!(d.percent, 61);
            assert!(!d.charging);
            assert_eq!(&q[..2], &[id, 249]);
            if id == 17 {
                assert_eq!(q.len(), 21);
                assert_eq!(f.steps[0].control_size(65), Some(21));
            }
            v[12] = 254;
            assert!(f.simulate(&v).unwrap().1.charging);
            v[0] ^= 3;
            assert!(f.simulate(&v).is_none());
            v[0] = id;
            v[2] ^= 1;
            assert!(f.simulate(&v).is_none());
        }
    }
}

#[test]
fn compact_feature_receivers_do_not_write_or_consume_the_mouse_input() {
    for key in ["3554:FC00", "3554:FC03", "3554:FC04"] {
        let f = route(key);
        assert!(f.matches_layout(1, 0xff02, 2, [0, 0, 8]));
        assert!(!f.matches_layout(1, 1, 2, [8, 0, 0]));
        assert!(!f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
        assert!(!f.matches_layout(0, 0xff02, 2, [0, 0, 8]));
        assert_eq!(f.steps.len(), 1);
        assert!(matches!(f.steps[0].op, Op::Get));
        for pct in [0, 74, 100] {
            let r = [6, 0, 2, 0, 219, pct, 20, 128];
            let (q, device) = f.simulate(&r).unwrap();
            assert_eq!(q, [6]);
            assert_eq!(device.percent, i32::from(pct));
            assert!(!device.charging);
            for (i, value) in [(0, 7), (2, 1), (3, 2), (5, 101), (6, 19), (7, 0)] {
                let mut unrelated = r;
                unrelated[i] = value;
                assert!(f.simulate(&unrelated).is_none());
            }
            assert!(f.simulate(&r[..7]).is_none());
        }
    }
}

#[test]
fn shared_receiver_only_listens_for_identified_voltage_telemetry() {
    let f = route("248A:8373");
    assert!(f.matches_layout(0, 1, 0, [33, 33, 8]));
    assert!(!f.matches_layout(0, 0xff00, 0, [8, 8, 8]));
    assert!(!f.matches_layout(1, 1, 6, [9, 2, 0]));
    assert!(f.alias("Wireless Receiver").is_none());
    assert!(f.alias("SMX Bonobo V2 RGB 94 grey").is_some());
    assert!(f.listen && f.initial_input == Some(5));
    let mut r = [0; 33];
    r[..7].copy_from_slice(&[5, 73, 250, 72, 234, 3, 0]);
    let (q, device) = f.simulate(&r).unwrap();
    assert!(q.is_empty());
    assert_eq!(device.percent, 90);
    for (i, value) in [(0, 4), (2, 251), (3, 70), (5, 0), (6, 255)] {
        let mut unrelated = r;
        unrelated[i] = value;
        assert!(f.simulate(&unrelated).is_none());
    }
}

#[test]
fn shared_receiver_accepts_k7_identity_only_when_connected() {
    // K7 Ultra short feature reply, protocol example §3.1:
    // https://github.com/aipno/mchose-linux/blob/main/docs/PROTOCOL.md
    // https://github.com/duyban23/mchose-battery documents the 5253:1020 pairing.
    let cfg = engine::config("5253:1020");
    let mut frame = [0xff; 21];
    frame[..14].copy_from_slice(&[
        0x11, 0xf9, 0xc8, 0xc7, 0xaf, 0xbe, 0xe3, 0xfa, 0xfa, 0xff, 0xf6, 0xe3, 0xff, 0xe1,
    ]);
    let flow = &cfg.flows[1];
    assert!(flow.matches_layout(2, 0xff01, 1, [65; 3]));
    let (request, device) = flow.simulate(&frame).expect("K7 Ultra 3837:4150");
    assert_eq!(request.len(), 21);
    assert_eq!(&request[..2], &[0x11, 0xf9]);
    assert!(request[2..].iter().all(|b| *b == 0xff));
    assert_eq!(device.percent, 28);
    assert!(!device.charging);
    for (index, id) in [(0, 0x12), (2, 0x11)] {
        let mut padded = [0xff; 65];
        padded[..frame.len()].copy_from_slice(&frame);
        padded[0] = id;
        assert_eq!(cfg.flows[index].simulate(&padded).unwrap().1.percent, 28);
        padded[10] |= 8;
        assert!(cfg.flows[index].simulate(&padded).is_none());
    }
    let mut charging = frame;
    charging[12] = 0xfe;
    assert!(flow.simulate(&charging).unwrap().1.charging);
    for (i, byte) in [(4, 0xae), (5, 0xbf), (10, 0xfe), (11, 154)] {
        let mut bad = frame;
        bad[i] = byte;
        assert!(flow.simulate(&bad).is_none());
    }
    assert!(
        engine::config("5253:1021").flows[1]
            .simulate(&frame)
            .is_none()
    );
}
