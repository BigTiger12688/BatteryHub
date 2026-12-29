//! Offline checks of the exact rules used by the polling engine.
use super::*;

fn at(id: &str, i: usize) -> Flow {
    let f = engine::BASE.configs.load(id).unwrap().flows[i].clone();
    assert!(f.valid(), "{id}");
    f
}

fn route(id: &str) -> Flow {
    at(id, 0)
}

fn replay(f: &Flow, frame: &[u8]) -> Option<Device> {
    f.decode_echo(|_| frame.to_vec())
}

#[test]
fn jz_m5_uses_the_mouse_collection_and_checks_the_reply_before_decoding() {
    // #38 and the Windows sample in MoFeng2223/BrimDeck#640.
    let f = route("362D:D107");
    assert!(f.matches_layout(1, 0xffc1, 1, [64, 64, 0]));
    for (iface, page, usage, sizes) in [
        (3, 0xff60, 0x61, [33, 33, 0]),
        (1, 0x008c, 1, [33, 33, 0]),
        (1, 0xffc1, 1, [64, 33, 0]),
        (1, 0xffc1, 1, [33, 64, 0]),
        (2, 0xffc1, 1, [64, 64, 0]),
    ] {
        assert!(!f.matches_layout(iface, page, usage, sizes));
    }
    assert_eq!(f.steps.len(), 1);
    assert!(f.steps[0].pad_output);
    let mut reply = [0u8; 64];
    reply[..21].copy_from_slice(&[
        0xb4, 6, 0, 0x11, 0x11, 1, 0x20, 3, 0x40, 6, 0x60, 9, 0x80, 12, 0xa0, 15, 21, 5, 4, 10,
        0x62,
    ]);
    let mouse = f
        .decode_echo(|request| {
            assert_eq!(request, [0xb3, 6]);
            reply.to_vec()
        })
        .unwrap();
    assert_eq!(mouse.kind, "mouse");
    assert_eq!((mouse.percent, mouse.charging), (98, false));
    reply[20] |= 0x80;
    let charging = replay(&f, &reply).unwrap();
    assert_eq!((charging.percent, charging.charging), (98, true));
    assert!(replay(&f, &reply[..20]).is_none());
    for (offset, invalid) in [(0, 0xb3), (1, 7), (20, 0), (20, 0x80), (20, 101), (20, 255)] {
        let mut bad = reply;
        bad[offset] = invalid;
        assert!(replay(&f, &bad).is_none());
    }
}

#[test]
fn reported_model_names_do_not_gate_verified_battery_layouts() {
    // Public captures, not a reading from the requester in #22.
    // https://github.com/Renly1994/xiaotang-daozai/issues/554
    // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4656
    let f = route("3837:1015");
    let mut r = [0; 64];
    r[..29].copy_from_slice(&[
        0x4d, 1, 1, 20, 0, 9, 0, 0, 0x37, 0x38, 0x29, 0x20, 3, 2, 0, 0, 0, 0x10, 2, 0, 0x3b, 0,
        0x0e, 0xc9, 0, 0xff, 0xd6, 0xff, 0x23,
    ]);
    for residual in [0, 0xda] {
        r[31..33].copy_from_slice(&[0x23, residual]);
        let d = replay(&f, &r).unwrap();
        assert_eq!(d.name, "MCHOSE G87 V3");
        assert_eq!((d.percent, d.charging), (59, false));
    }
    let mut other = r;
    other[10] = 0x25;
    other[19..29].copy_from_slice(&[1, 70, 0, 12, 0xe4, 0, 0xff, 0xff, 0xff, 0x55]);
    let d = replay(&f, &other).unwrap();
    assert_eq!(d.name, "MCHOSE G98 V3");
    assert_eq!((d.percent, d.charging), (70, true));

    // An unseen model in the same verified format gets a neutral label.
    // No retry, alternate query or model-specific fallback is required.
    let seal = |r: &mut [u8; 64]| r[28] = r[2..28].iter().fold(0, |a, b| a ^ b);
    r[10] = 0x42;
    seal(&mut r);
    let mut count = 0;
    let d = f
        .execute(|_, q, _, accept| {
            count += 1;
            assert_eq!(q, &[77, 1, 1, 0, 0, 9, 0, 0, 8]);
            accept(&r).then(|| r.to_vec())
        })
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(d.name, "MCHOSE wireless keyboard");
    assert_eq!((d.percent, d.charging), (59, false));
    assert!(replay(&f, &r[..28]).is_none());
    let mut bad_sum = r;
    bad_sum[20] += 1;
    assert!(replay(&f, &bad_sum).is_none());
    for (pos, byte) in [
        (0, 0),
        (2, 0),
        (3, 19),
        (5, 8),
        (8, 0),
        (10, 0),
        (10, 255),
        (11, 0x21),
        (12, 0),
        (17, 0),
        (18, 0),
        (18, 255),
        (19, 2),
        (20, 101),
        (21, 1),
    ] {
        let mut bad = r;
        bad[pos] = byte;
        seal(&mut bad);
        assert!(replay(&f, &bad).is_none(), "offset {pos} = {byte}");
    }
}

#[test]
fn invalid_or_duplicate_model_selectors_are_not_silently_ignored() {
    let mut f = route("1915:0723");
    let entry = f.models[0].clone();
    f.models.push(entry);
    assert!(!f.valid());
    f.models.pop();
    assert!(f.valid());
    f.model_at = Some([1, 0]);
    assert!(!f.valid());
    f.model_at = None;
    assert!(!f.valid());

    let mut f = route("1D57:212C");
    f.steps[0].accept.retain(|test| test[1] != 1);
    assert!(replay(&f, &[3, 14, 64, 3, 81]).is_some());
    assert!(replay(&f, &[3, 15, 64, 3, 81]).is_none());
    f.name = "Wireless mouse".into();
    let unnamed = replay(&f, &[3, 15, 64, 3, 81]).unwrap();
    assert_eq!(unnamed.name, "Wireless mouse");
    assert!(unnamed.charging && unnamed.percent == -1);
}

#[test]
fn shared_ids_choose_only_the_reported_model() {
    let keyboard = route("3837:1015");
    for (model, name) in [(0x23, "MCHOSE K87 V3"), (0x25, "MCHOSE G98 V3")] {
        let mut r = [0u8; 29];
        r[..12].copy_from_slice(&[77, 1, 1, 20, 0, 9, 0, 0, 55, 56, model, 32]);
        r[18..21].copy_from_slice(&[1, 1, 56]);
        let seal = |r: &mut [u8; 29]| r[28] = r[2..28].iter().fold(0, |a, b| a ^ b);
        seal(&mut r);
        let d = replay(&keyboard, &r).unwrap();
        assert_eq!(d.name, name);
        assert!(d.charging && d.percent == 56);
        r[20] += 1;
        assert!(replay(&keyboard, &r).is_none());
        r[10] = 0x24;
        seal(&mut r);
        assert!(replay(&keyboard, &r).is_none());
    }
    let mouse = route("1915:0723");
    for (model, name) in [
        (0x8c, "Darmoshark M3S Pro"),
        (0x8e, "Darmoshark M3 Pro Max"),
    ] {
        let mut r = [0u8; 64];
        r[..7].copy_from_slice(&[65, 0, model, 1, 0, 0, 82]);
        r[63] = 161u8.wrapping_sub(r[..63].iter().copied().fold(0, u8::wrapping_add));
        let d = replay(&mouse, &r).unwrap();
        assert_eq!((d.name.as_str(), d.percent), (name, 82));
        assert!(replay(&mouse, &r[..63]).is_none());
        r[63] ^= 1;
        assert!(replay(&mouse, &r).is_none());
        r[63] ^= 1;
        r[2] -= 1;
        r[63] += 1;
        assert!(replay(&mouse, &r).is_none());
    }
}

#[test]
fn cable_identity_and_passive_readings_do_not_leak_across_models() {
    let cable = route("41E4:1101");
    assert_eq!(cable.key, route("3837:100C").key);
    assert_eq!(cable.require_name.as_deref(), Some("MCHOSE A5 V2 Ultra"));
    let mut r = [255; 13];
    r[..4].copy_from_slice(&[18, 249, 27, 190]);
    r[11] = 190;
    r[12] = 254;
    let d = replay(&cable, &r).unwrap();
    assert_eq!(d.percent, 65);
    assert!(d.charging);
    r[2..4].copy_from_slice(&[200, 199]);
    assert!(replay(&cable, &r).is_none());
    assert_eq!(
        route("0BDA:4762").alias("G3 Mouse"),
        Some("MCHOSE G3 Mouse")
    );
    assert_eq!(route("0BDA:4762").alias("G3 Mouse Pro"), None);
    let g3 = route("0BDA:4762");
    let mut status = [255u8; 13];
    status[..6].copy_from_slice(&[17, 249, 37, 244, 157, 184]);
    assert!(replay(&g3, &status).is_none());
    assert!(g3.decode_echo(|q| q.to_vec()).is_none());
    status[11] = 192;
    assert_eq!(replay(&g3, &status).unwrap().percent, 63);

    let f = route("1D57:FA60");
    let mut confirm = sample::Confirm::default();
    let status = [3, 14, 64, 1, 79];
    assert!(confirm.feed(&f, &status).is_none());
    let d = confirm.feed(&f, &status).unwrap();
    assert_eq!((d.name.as_str(), d.percent), ("Attack Shark G3 Pro", 79));
    let d = replay(&route("1D57:212C"), &[3, 14, 64, 3, 81]).unwrap();
    assert!(d.charging && d.percent == -1);
    assert!(replay(&route("1D57:212C"), &[3, 15, 64, 3, 81]).is_none());
}

#[test]
fn sora_8k_accepts_charging_as_a_link_signal_but_not_an_idle_echo() {
    for id in [
        "1915:AE12",
        "1915:AE14",
        "1915:AE16",
        "1915:AE8A",
        "1915:AE8C",
    ] {
        let f = route(id);
        let mut r = [0; 32];
        r[0..2].copy_from_slice(&[5, 21]);
        r[9] = 48;
        assert!(replay(&f, &r).is_none());
        r[10] = 1;
        let d = replay(&f, &r).unwrap();
        assert!(d.charging && d.percent == 48);
        r[9] = 0;
        assert_eq!(replay(&f, &r).unwrap().percent, 100);
        r[9] = 101;
        assert!(replay(&f, &r).is_none());
    }
}

#[test]
fn gamebooster_rejects_echo_foreign_selector_and_old_sequence() {
    for (id, selector) in [("B832:0011", 16), ("B6A4:40C1", 0)] {
        let f = route(id);
        let mut old = 0;
        let d = f
            .execute(|_, q, attempt, accept| {
                assert_eq!((q.len(), q[2], q[3]), (41, selector, 129));
                assert_ne!(q[4], 0);
                assert!(!accept(q));
                if attempt == 0 {
                    old = q[4];
                    return None;
                }
                let mut r = q.to_vec();
                r[9..12].copy_from_slice(&[1, 159, 8]);
                r[4] = old;
                assert!(!accept(&r));
                r[4] = q[4];
                r[2] ^= 16;
                assert!(!accept(&r));
                r[2] ^= 16;
                assert!(accept(&r));
                Some(r)
            })
            .unwrap();
        assert!(d.charging && d.percent == 31);
    }
}

#[test]
fn eweadn_fallback_checks_sequence_length_and_link() {
    let rk = route("372E:103F");
    let other = at("372E:103F", 1);
    assert!(other.fallback);
    let mut r = [3, 0, 0, 1, 2, 1, 182, 0];
    assert_eq!(replay(&rk, &r).unwrap().percent, 54);
    r[5] = 0;
    assert!(replay(&rk, &r).is_none());
    assert!(replay(&other, &r).is_none());
    r[4] = 0;
    assert!(replay(&other, &r).unwrap().charging);
    r[3] = 3;
    assert!(replay(&other, &r).is_none());
    r[3] = 1;
    r[6] = 128;
    assert!(replay(&other, &r).is_none());
}

#[test]
fn strict_tiny_reports_and_collections() {
    let p = route("3662:2012");
    let mut r = [0u8; 17];
    r[..8].copy_from_slice(&[8, 4, 0, 0, 0, 2, 52, 1]);
    r[16] = 18;
    let d = replay(&p, &r).unwrap();
    assert!(d.charging && d.percent == 52);
    r[16] += 1;
    assert!(replay(&p, &r).is_none());
    r[0] = 9;
    r[5] = 0;
    r[6] = 10;
    let f = route("25A7:FA92");
    assert!(replay(&f, &r).is_none());
    r[6] = 11;
    assert_eq!(replay(&f, &r).unwrap().percent, 11);
    let f = route("373B:133F");
    assert!(f.matches_layout(1, 0xff05, 1, [8, 65, 0]));
    assert!(!f.matches_layout(1, 0xff05, 1, [7, 65, 0]));
    assert!(!f.matches_layout(1, 0xff01, 1, [8, 65, 0]));
    let d = f
        .decode_samples(&[
            vec![8, 114, 0, 0, 0, 7, 1, 64],
            vec![8, 114, 0, 0, 0, 15, 1, 1],
        ])
        .unwrap();
    assert_eq!(d.name, "VXE R1 SE Plus");
    assert!(d.charging && d.percent == 64);
    let f = route("046A:01DA");
    assert_eq!(f.key, route("046A:01DB").key);
    assert!(replay(&f, &[4, 114, 0, 26, 3, 0, 0, 85, 0, 0]).is_none());
    assert_eq!(
        replay(&f, &[4, 0, 0, 26, 3, 0, 0, 85, 62, 1])
            .unwrap()
            .percent,
        62
    );
}

#[test]
fn akko_feature_only_status_requires_link_before_alternate_query() {
    let f = route("25A7:2420");
    assert!(f.matches_layout(0, 1, 6, [8, 1, 65]));
    assert!(!f.matches_layout(1, 1, 6, [8, 1, 65]));
    assert!(f.steps.iter().all(|s| s.op == Op::Control));
    let mut r = [0u8; 65];
    r[2..7].copy_from_slice(&[80, 1, 1, 0, 1]);
    let d = f
        .execute(|_, q, _, ok| {
            assert_eq!(q[1], 131);
            ok(&r).then(|| r.to_vec())
        })
        .unwrap();
    assert_eq!((d.percent, d.charging), (80, true));
    r[6] = 7;
    assert!(
        f.execute(|_, q, _, ok| {
            assert_eq!(q[1], 131);
            ok(&r).then(|| r.to_vec())
        })
        .is_none()
    );
    for linked in [false, true] {
        let mut asked = false;
        let d = f.execute(|_, q, _, ok| {
            let mut r = vec![0; 65];
            match q[1] {
                131 => {}
                253 => r[1..3].copy_from_slice(&[170, if linked { 85 } else { 0 }]),
                251 => {
                    asked = true;
                    r[1..5].copy_from_slice(&[1, 42, 0, 0]);
                }
                _ => panic!("unrelated command"),
            }
            ok(&r).then_some(r)
        });
        assert_eq!(asked, linked);
        assert_eq!(d.map(|d| d.percent), linked.then_some(42));
    }
}

#[test]
fn nearlink_push_and_mi_queries_filter_command_echoes() {
    let f = route("7768:642D");
    assert!(
        f.steps[..6]
            .iter()
            .all(|s| s.op == Op::SetOutput && s.request.len() == 64)
    );
    let mut reports = vec![vec![]; 6];
    reports.push(vec![6, 250, 3, 0, 0, 3, 51, 1]);
    let d = f.decode_samples(&reports).unwrap();
    assert_eq!((d.percent, d.charging), (51, true));
    reports[6][7] = 2;
    assert!(f.decode_samples(&reports).is_none());
    reports[6] = vec![6, 5, 0, 0, 0, 0, 0, 0];
    assert!(f.decode_samples(&reports).is_none());
    let f = route("2717:50FC");
    assert_eq!(replay(&f, &[22, 2, 1, 42]).unwrap().percent, 42);
    assert_eq!(replay(&f, &[0, 22, 2, 1, 73]).unwrap().percent, 73);
    assert!(replay(&f, &[0, 0, 22, 2, 1, 73]).is_none());
    assert!(replay(&f, &[22, 2, 1, 101]).is_none());
}

#[test]
fn vgn_and_nuphy_validate_headers_and_battery_offsets() {
    for id in ["391D:1A16", "391D:1A01", "391D:1001", "3837:4042"] {
        let w = engine::report_by_id(id, "Yongjiaxin").unwrap();
        for prefix in [85, 170] {
            let mut r = [prefix, 48, 0, 0, 0, 0, 0, 0, 73, 1];
            assert_eq!(w.decode(&r), Reading::new(73, true));
            assert!(w.decode(&r[..9]).is_none());
            r[1] = 49;
            assert!(w.decode(&r).is_none());
            r[..2].copy_from_slice(&[171, 48]);
            assert!(w.decode(&r).is_none());
        }
    }
    let pro = engine::report_by_id("391D:1A03", "Yongjiaxin").unwrap();
    assert!(pro.decode(&[170, 48, 0, 0, 0, 0, 0, 0, 73, 1]).is_none());
    let f = route("19F5:8F01");
    let mut r = [0u8; 64];
    r[..6].copy_from_slice(&[170, 5, 0, 157, 54, 64]);
    r[40] = 39;
    let d = replay(&f, &r).unwrap();
    assert_eq!((d.percent, d.charging), (39, false));
    r[3] ^= 1;
    assert!(replay(&f, &r).is_none());
    assert!(replay(&route("19F5:A011"), &r).is_none());
}
