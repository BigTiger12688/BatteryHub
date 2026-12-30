//! Offline frame tests. No devices or OS handles required.
use super::*;

fn route(id: &str) -> Flow {
    engine::BASE.configs.load(id).unwrap().flows[0].clone()
}

#[test]
fn bundled_bluetooth_readers_keep_exact_models_and_read_only_plans() {
    for (id, codec) in [
        ("beyerdynamic", "gaiaBattery"),
        ("beyerdynamic-gaia", "gaiaBattery"),
        ("beyerdynamic-verio", "gaiaBattery"),
        ("beyerdynamic-bhp", "bhpBattery"),
        ("beyerdynamic-miy", "miyProperty"),
    ] {
        let mut f = route(id);
        let source = f.source().unwrap();
        assert_eq!(source.transport, "rfcomm");
        let audio = source.audio.as_ref().unwrap();
        assert_eq!(audio.codec, codec);
        assert!(audio.exact && !audio.allow_audio && f.fixed_steps);
        assert!(!audio.model_ids.is_empty() || !source.names.is_empty());
        f.steps[0].request[0] ^= 1;
        assert!(!f.valid(), "{id} allowed a different command");
    }
}

// Synthetic USB envelope. Realtek's sample reports BAS 0x010B over UART.
// USB forwarding on this dongle has not been established.
#[test]
fn mmx150_receiver_is_input_only_and_ignores_update_and_link_traffic() {
    let f = route("2E50:0035");
    // This receiver rejects GET_INPUT. Never try a firmware transfer to
    // determine link state or block the scan waiting for an unsolicited event.
    assert!(f.listen && f.initial_input.is_none() && f.fixed_steps);
    assert_eq!(f.wait_for_signal, Some(true));
    assert!(f.show_receiver(&engine::BASE.configs.load("2E50:0035").unwrap()));
    assert_eq!(f.listen_wait_ms(true, true), 0);
    assert_eq!(f.listen_wait_ms(true, false), 1500);
    assert_eq!(f.listen_ttl(), 360);
    assert!(f.steps.len() == 1 && f.steps[0].op == Op::Input && f.steps[0].request.is_empty());
    assert!(f.matches_layout(3, 0xff07, 0x0212, [63, 61, 63]));
    assert!(!f.matches_layout(3, 0xb, 5, [3, 3, 0]));
    assert!(!f.matches_layout(3, 0xc, 1, [3, 0, 0]));
    assert!(!f.matches_layout(3, 0xff0b, 0x0104, [61, 61, 61]));
    assert!(!f.matches_layout(3, 0xff07, 0x0222, [63, 61, 63]));
    assert!(!f.matches_layout(3, 0xff07, 0x0212, [63, 0, 63]));
    let mut report = [0; 63];
    report[0] = 0x27;
    assert!(f.simulate(&report).is_none());
    assert!(f.simulate(&[0x27, 4, 0, 0x14, 0, 42, 1]).is_none());
    report[..7].copy_from_slice(&[0x27, 4, 0, 0x0b, 1, 42, 73]);
    for n in 0..=255 {
        report[6] = n;
        let actual = f.simulate(&report).map(|(q, d)| {
            assert!(q.is_empty() && !d.charging && d.connected && !d.replayed);
            d.percent
        });
        assert_eq!(actual, (n <= 100).then_some(i32::from(n)));
    }
    report[6] = 45;
    for i in 0..7 {
        assert!(f.simulate(&report[..i]).is_none());
    }
    for (at, b) in [
        (0, 0x2c),
        (0, 0x3c),
        (0, 0x3d),
        (0, 0x81),
        (1, 5),
        (2, 1),
        (3, 0x14),
        (4, 2),
        (5, 0),
    ] {
        let mut bad = report;
        bad[at] = b;
        assert!(f.simulate(&bad).is_none());
    }
    // HFP values with an unknown scale must never be presented as a percentage.
    assert!(f.simulate(&[0x27, 5, 0, 0x87, 3, 1, 0, 7]).is_none());
    assert!(
        f.simulate(&[0x3c, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
            .is_none()
    );
}

#[test]
fn mmx150_waiting_receiver_is_not_a_connected_or_empty_battery() {
    let f = route("2E50:0035");
    let attach = |mut d: Device| {
        d.usb_id = Some((0x2e50, 0x0035));
        d
    };
    let waiting = attach(f.silent_receiver());
    assert!(!waiting.connected && !waiting.asleep && !waiting.live());
    assert!(!waiting.charging && !waiting.full && !waiting.low_signal);
    assert_eq!(waiting.percent, -1);
    let mut monitor = crate::monitor::Monitor::default();
    for now in [1000, 1060] {
        assert!(monitor.accept(vec![waiting.clone()], now).is_empty());
        let status = monitor.status();
        let rows = status["devices"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["readingState"], "unknown");
        assert_eq!(rows[0]["readingReason"], "radioSilent");
        assert!(rows[0]["lastReadingAt"].is_null());
    }
    let active = attach(f.simulate(&[0x27, 4, 0, 11, 1, 42, 73]).unwrap().1);
    assert_eq!(active.key, waiting.key);
    monitor.receive_power(vec![active], 1070);
    let status = monitor.status();
    let rows = status["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["readingState"], "current");
    assert_eq!(rows[0]["percent"], 73);
    monitor.accept(vec![waiting], 1431);
    let row = &monitor.status()["devices"][0];
    assert_eq!(row["lastReadingAt"], 1070);
    assert_eq!(row["readingState"], "lastKnown");
    assert_eq!(row["readingReason"], "radioSilent");
}

#[test]
fn waiting_for_signal_requires_a_dedicated_input_collection_and_respects_opt_out() {
    let mut f = route("2E50:0035");
    assert!(f.valid());
    f.wait_for_signal = Some(false);
    assert!(f.valid() && !f.show_receiver(&engine::BASE.configs.load("2E50:0035").unwrap()));
    f.wait_for_signal = Some(true);
    f.listen = false;
    assert!(!f.valid());
    f.listen = true;
    f.bluetooth = Some(true);
    assert!(!f.valid());
    f.bluetooth = None;
    f.page = Some(1);
    assert!(!f.valid());
    f.page = Some(0xff07);
    f.sizes.clear();
    assert!(!f.valid());
}

#[test]
fn encrypted_kp40_and_plain_gamepad_packets() {
    for id in ["20BC:5145", "20BC:5146", "20DD:5145", "20DD:5146"] {
        let f = route(id);
        // Encoded 0x2C is level 0x64; the low nibble is XORed with 8.
        let (q, d) = f.simulate(&[2, 173, 0x2c, 0, 9]).unwrap();
        assert_eq!(q, [2, 173]);
        assert_eq!((d.percent, d.charging), (100, true));
        assert!(f.simulate(&[2, 173, 0, 0, 0]).is_none());
        assert!(f.simulate(&[2, 37, 0x2c, 0, 9]).is_none());
    }
    for id in ["3537:6700", "3537:6701", "3537:1022"] {
        let f = route(id);
        let mut r = [0; 37];
        r[0] = 18;
        assert!(f.simulate(&r).is_none());
        r[35] = 3;
        r[36] = 81;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [15, 242]);
        assert_eq!((d.percent, d.charging), (81, true));
        r[0] = 16;
        assert!(f.simulate(&r).is_none());
    }
    for id in ["413D:2104", "413D:2106", "413D:2204", "3537:2106"] {
        let f = route(id);
        let mut r = [165, 6, 4, 55, 1, 231];
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 165, 4, 4, 173]);
        assert_eq!((d.percent, d.charging), (55, true));
        r[5] ^= 1;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn scuf_unlinked_has_no_session_or_level() {
    for id in ["1B1C:3A3F", "1B1C:3A40", "1B1C:3A41"] {
        let f = route(id);
        let (q, d) = f.simulate(&[80, 1]).unwrap();
        assert_eq!(q, [if f.wired { 2 } else { 3 }]);
        assert_eq!((d.percent, d.charging), (80, true));
        assert!(f.simulate(&[101, 0]).is_none());
        assert!(f.simulate(&[100, 2]).unwrap().1.full);
    }
    let f = route("1B1C:3A42");
    assert_eq!(f.steps[0].op, Op::Present);
    let (q, d) = f.simulate(&[1]).unwrap();
    assert!(q.is_empty() && !d.connected && d.percent == -1);
}

#[test]
fn separate_hyperx_and_steelseries_status_layouts() {
    let f = route("03F0:0CBD");
    let d = f
        .decode_samples(&[
            vec![83, 1, 1, 0, 0, 0, 0, 0],
            vec![81, 2, 55, 1, 0, 0, 160, 15],
        ])
        .unwrap();
    assert_eq!((d.percent, d.charging, d.millivolts), (55, true, 4000));
    assert!(
        f.decode_samples(&[vec![], vec![81, 2, 121, 1, 0, 0, 160, 15]])
            .is_none()
    );
    let f = route("03F0:0AC1");
    let d = f
        .decode_samples(&[
            vec![102, 130, 1, 0, 0],
            vec![102, 138, 1, 0, 0],
            vec![102, 137, 15, 160, 55],
        ])
        .unwrap();
    assert_eq!((d.percent, d.charging, d.millivolts), (55, true, 4000));
    assert!(f.simulate(&[102, 130, 1, 0, 0]).is_none());
    for id in ["1038:2255", "1038:2264"] {
        let f = route(id);
        let (_, d) = f.simulate(&[0, 1, 0, 78, 1, 0, 0]).unwrap();
        assert_eq!((d.percent, d.charging), (78, true));
        assert!(!f.simulate(&[0, 2, 0, 78, 1, 0, 0]).unwrap().1.connected);
        assert!(f.simulate(&[0, 1, 0, 78, 1]).is_none());
    }
    let f = route("1038:22AB");
    let (_, d) = f.simulate(&[0, 0, 51, 2, 0, 0, 0]).unwrap();
    assert_eq!((d.percent, d.charging), (51, true));
    assert!(!f.simulate(&[0, 0, 51, 0, 0, 0, 0]).unwrap().1.connected);
    let f = route("1038:1874");
    assert_eq!(f.simulate(&[210, 11]).unwrap().1.percent, 50);
    assert!(f.simulate(&[64, 255]).is_none());
}

#[test]
fn turtle_beach_late_feature_replies_and_control_reports() {
    let f = route("10F5:5017");
    for working_target in [0, 1] {
        let d = f
            .decode_echo(|q| {
                if q[2] == 68 && q[1] != working_target {
                    return vec![];
                }
                vec![6, q[1], q[2], 8, 17, 2, 1, 40]
            })
            .unwrap();
        assert_eq!((d.percent, d.charging), (40, false));
    }
    assert!(f.simulate(&[6, 1, 0, 8, 17, 2, 1, 40]).is_none());
    for pid in [0x2232, 0x2235, 0x2238, 0x223c, 0x2242, 0x224c, 0x224e] {
        let f = route(&format!("10F5:{pid:04X}"));
        let (q, d) = f.simulate(&[71, 1]).unwrap();
        assert_eq!(q[1], 22);
        assert_eq!(q[12], q[20]);
        assert_eq!((d.percent, d.charging), (71, true));
        assert!(f.simulate(&[101]).is_none());
    }
    for id in ["10F5:226B", "10F5:2267"] {
        let f = route(id);
        let d = f.decode_samples(&[vec![], vec![64]]).unwrap();
        assert_eq!((d.percent, d.charging), (64, false));
        assert!(f.decode_samples(&[vec![], vec![110]]).is_none());
    }
}

#[test]
fn sony_mc_sabres_and_audio_pipe_frames() {
    for id in ["054C:0E4C", "054C:0EC0"] {
        let f = route(id);
        let (_, d) = f.simulate(&[176, 0, 0, 73, 8, 0, 0, 0]).unwrap();
        assert!(d.connected && d.percent == 73);
        assert!(f.simulate(&[175, 0, 0, 73, 8, 0, 0, 0]).is_none());
    }
    let f = route("3837:6013");
    let mut packet = [85, 170, 1, 1, 3, 0, 4, 34, 1, 178, 0];
    packet[10] = packet[3..10].iter().fold(0, |a, b| a ^ b);
    assert_eq!(f.simulate(&packet).unwrap().1.percent, 50);
    packet[10] ^= 1;
    assert!(f.simulate(&packet).is_none());
    for pid in [0x2b28, 0x2b35] {
        let f = engine::report((0x1b1c, pid), "Compx");
        let mut r = [8, 4, 0, 0, 0, 1, 62, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        r[16] = r[..16].iter().fold(85u8, |a, b| a.wrapping_sub(*b));
        assert_eq!(f.decode(&r).unwrap().percent, 62);
        r[16] ^= 1;
        assert!(f.decode(&r).is_none());
    }
    for id in ["3329:4BA8", "3329:4BA9"] {
        let f = route(id);
        assert_eq!(f.simulate(&[214, 12, 0, 0, 65]).unwrap().1.percent, 65);
        assert!(f.simulate(&[214, 12, 0, 0, 255]).is_none());
    }
    for id in ["3738:00EE", "3738:00F0"] {
        let f = route(id);
        assert_eq!(
            f.simulate(&[5, 93, 5, 0, 214, 12, 0, 0, 97])
                .unwrap()
                .1
                .percent,
            97
        );
        assert!(f.simulate(&[5, 91, 5, 0, 214, 12, 0, 0, 97]).is_none());
    }
    let mut r = [7, 192, 10, 9, 0, 0, 40, 1, 1, 0, 0, 70, 0, 0];
    let f = route("413C:A529");
    assert!(f.simulate(&r).is_none());
    r[13] = r[3..13].iter().fold(0, |a, b| a ^ b);
    assert_eq!(f.simulate(&r).unwrap().1.percent, 70);
}

#[test]
fn blackshark_console_handshakes_and_checksum() {
    for id in ["1532:0A58", "1532:101E", "1532:0A51", "1532:101C"] {
        let f = route(id);
        let mut r = vec![0; 15];
        r[0] = 2;
        r[2] = 96;
        r[10] = 33;
        r[13] = 55;
        r[14] = 1;
        let d = f
            .decode_samples(&[vec![], vec![], vec![], r.clone()])
            .unwrap();
        assert_eq!((d.percent, d.charging), (55, true));
        r[13] = 255;
        assert!(f.decode_samples(&[vec![], vec![], vec![], r]).is_none());
    }
    for id in ["1532:0A5B", "1532:1021"] {
        let f = route(id);
        let run = |corrupt| {
            f.decode_echo(|q| {
                let mut r = q.to_vec();
                r[1] = 2;
                r[10] = if q[8] == 128 { 74 } else { 1 };
                r[62] = r[3..61].iter().fold(corrupt, |a, b| a ^ b);
                r
            })
        };
        let d = run(0).unwrap();
        assert_eq!((d.percent, d.charging), (74, true));
        assert!(run(1).is_none());
    }
}

#[test]
fn nari_cable_bits_and_specific_v9_unset_state() {
    for id in ["1532:051A", "1532:051C", "1532:051E"] {
        let f = route(id);
        let mut r = vec![0; 64];
        r[..15].copy_from_slice(&[255, 15, 5, 254, 18, 4, 31, 8, 5, 5, 0, 0, 15, 160, 54]);
        let d = f.simulate(&r).unwrap().1;
        assert!(d.charging && d.percent == -1);
        r[9] = 6;
        assert!(f.simulate(&r).unwrap().1.full);
        r[9] = 3;
        assert_eq!(f.simulate(&r).unwrap().1.percent, 54);
        r[0] = 1;
        assert!(f.simulate(&r).is_none());
    }
    let f = route("291D:385D");
    let (_, d) = f.simulate(&[85, 101, 40, 0]).unwrap();
    assert_eq!((d.percent, d.charging), (40, false));
    assert!(f.simulate(&[85, 101, 0, 0]).is_none());
    assert!(f.simulate(&[85, 101, 40, 9]).is_none());
    assert!(f.simulate(&[85, 101, 100, 4]).unwrap().1.full);
}

#[test]
fn dual_8k_cable_charge_without_fake_level_and_transient_full() {
    let cable = route("35BB:D3F8");
    let wireless = route("35BB:D3F9");
    assert_eq!(wireless.key, cable.key);
    let mut r = [0; 64];
    r[..2].copy_from_slice(&[161, 2]);
    r[26..34].copy_from_slice(&[2, 37, 1, 188, 2, 38, 1, 3]);
    let d = cable.simulate(&r).unwrap().1;
    assert!(d.charging && d.percent == -1);
    assert!(wireless.simulate(&r).is_none());
    r[29] = 100;
    assert!(cable.simulate(&r).unwrap().1.full);
    r[33] = 1;
    assert!(cable.simulate(&r).is_none());
    let mut levels = [100, 82].into_iter();
    let d = sample::recheck_full("transient".into(), &wireless, 0, || {
        r[29] = levels.next()?;
        Some(wireless.simulate(&r)?.1)
    })
    .unwrap();
    assert_eq!(d.percent, 82);
    let mut reads = 0;
    let full = sample::recheck_full("second-unit".into(), &wireless, 0, || {
        reads += 1;
        r[29] = 100;
        Some(wireless.simulate(&r)?.1)
    })
    .unwrap();
    assert_eq!((reads, full.percent), (2, 100));
    // A quick replug can reuse an identical endpoint. Recheck the first full
    // report again even though the previous receiver was already online.
    sample::sync(|p| p != "second-unit");
    let mut levels = [100, 67].into_iter();
    let after = sample::recheck_full("second-unit".into(), &wireless, 0, || {
        r[29] = levels.next()?;
        Some(wireless.simulate(&r)?.1)
    })
    .unwrap();
    assert_eq!(after.percent, 67);
    let mut levels = [100].into_iter();
    assert!(
        sample::recheck_full("failed-confirmation".into(), &wireless, 0, || {
            r[29] = levels.next()?;
            Some(wireless.simulate(&r)?.1)
        })
        .is_none()
    );
    r[27] = 0;
    assert!(wireless.simulate(&r).is_none());
}

#[test]
fn kraken_checksum_domain_and_transaction_bits() {
    for id in ["1532:056C", "1532:0568", "1532:0588", "1532:056E"] {
        let f = route(id);
        let run = |include_id: bool, corrupt: u8, seq: u8| {
            f.decode_echo(|q| {
                let mut r = vec![0; 64];
                r[0] = 2;
                r[2] = (q[2] & 31) ^ seq;
                r[8..14].copy_from_slice(&[
                    128,
                    q[9],
                    q[10],
                    1,
                    1,
                    if q[10] == 33 { 43 } else { 1 },
                ]);
                r[62] = r[usize::from(!include_id)..62]
                    .iter()
                    .fold(corrupt, |a, b| a ^ b);
                r
            })
        };
        for include_id in [true, false] {
            let d = run(include_id, 0, 0).unwrap();
            assert_eq!((d.percent, d.charging), (43, true));
            assert!(run(include_id, 1, 0).is_none());
            assert!(run(include_id, 0, 1).is_none());
        }
    }
}

#[test]
fn ikf_end_marker_and_zhuaudio_subscription() {
    for id in [
        "38B1:3411",
        "38B1:3412",
        "38B1:3418",
        "38B1:3419",
        "38B1:341A",
    ] {
        let f = route(id);
        let mut r = [3, 85, 128, 0, 8, 0, 255, 1, 4, 12, 88, 0, 0, 170];
        assert_eq!(f.simulate(&r).unwrap().1.percent, 88);
        r[13] = 0;
        assert!(f.simulate(&r).is_none());
        r[13] = 170;
        r[8] = 55;
        assert!(f.simulate(&r).is_none());
    }
    let cfg = engine::BASE.configs.load("3654:5055").unwrap();
    for f in &cfg.flows {
        let level = vec![206, 238, 128, 0, 8, 0, 255, 7, 4, 7, 20, 0, 0, 170];
        let mut input = vec![vec![]; 7];
        input.push(level);
        assert_eq!(f.decode_samples(&input).unwrap().percent, 20);
        input[7][9] = 0;
        assert!(f.decode_samples(&input).is_none());
    }
}

#[test]
fn graphite_version_and_pointer_gate_before_battery() {
    let cfg = engine::BASE.configs.load("4C4A:4155").unwrap();
    let f = &cfg.flows[0];
    assert_eq!(f.release, Some(18));
    assert!(cfg.flows[1].audio_estimate.is_some());
    let mut rows = vec![vec![0; 64]; 4];
    rows[0][..12].copy_from_slice(&[170, 1, 0, 0, 3, 9, 255, 37, 18, 4, 23, 8]);
    rows[1][..7].copy_from_slice(&[170, 3, 4, 192, 249, 0, 1]);
    rows[2][..4].copy_from_slice(&[170, 3, 32, 1]);
    rows[2][33..35].copy_from_slice(&3890u16.to_le_bytes());
    rows[3][..4].copy_from_slice(&[170, 3, 1, 77]);
    let d = f.decode_samples(&rows).unwrap();
    assert_eq!((d.percent, d.charging, d.millivolts), (77, true, 3890));
    rows[3][3] = 255;
    assert_eq!(f.decode_samples(&rows).unwrap().percent, 80);
    rows[2][34] = 0;
    assert!(f.decode_samples(&rows).is_none());
    rows[2][34] = 15;
    rows[1][3] = 0;
    assert!(f.decode_samples(&rows).is_none());
    let mut edited = f.clone();
    edited.steps[2].request[7] ^= 1;
    assert!(!edited.compatible(f));
}
