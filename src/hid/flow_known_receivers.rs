//! Offline receiver protocol regression tests.
use super::*;

fn route(id: &str, idx: usize) -> Flow {
    engine::BASE.configs.load(id).unwrap().flows[idx].clone()
}

#[test]
fn feature_09_ignores_the_padded_request_and_mismatched_headers() {
    let flow = route("258A:0138", 0);
    let mut frame = [0; 520];
    frame[..8].copy_from_slice(&[9, 12, 9, 1, 1, 0, 1, 0]);
    assert_eq!(flow.steps[0].request, &frame[..8]);
    assert!(flow.steps[0].send_once);
    assert_eq!(flow.steps[0].attempts, 3);
    assert_eq!(flow.steps[0].delay, 60);
    assert!(flow.simulate(&frame).is_none());
    assert!(flow.simulate(&frame[..8]).is_none());
    frame[8] = 101;
    assert!(flow.simulate(&frame).is_none());
    frame[8] = 100;
    let d = flow.simulate(&frame).unwrap().1;
    assert_eq!(d.percent, 100);
    assert!(!d.charging);
    frame[1] = 9;
    assert!(flow.simulate(&frame).is_none());
}

fn checksum(mut frame: Vec<u8>, size: usize, target: u8) -> Vec<u8> {
    frame.resize(size, 0);
    frame[size - 1] = frame.iter().fold(target, |n, b| n.wrapping_sub(*b));
    frame
}

// Independent fixtures for every family in the dated receiver audit. These
// exercise the installed flows and all their report slots without opening HID.
fn fixture(family: &str, q: &[u8]) -> Vec<u8> {
    match family {
        "Compx" => match q[1] {
            3 => checksum(vec![8, 3, 0, 0, 0, 0, 1], 17, 0x55),
            4 => checksum(vec![8, 4, 0, 0, 0, 0, 64, 0, 15, 160], 17, 0x55),
            _ => panic!("wrong Compx command"),
        },
        "Bitmouse" => vec![8, 114, 0, 0, 0, q[6], 1, if q[6] == 7 { 64 } else { 1 }],
        "Holtek" => vec![130, 0, 0, 0, 0, 0, 0, 0, 192, 1],
        "DriverCore" => vec![0, 161, 0, 2, 2, 0, 131, 1, 64, 0],
        "Launcher" => checksum(vec![65, 0, 140, 1, 0, 1, 64], 64, 0xa1),
        "Icarus" => vec![6, 5, 38, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64],
        "Raigor" => vec![181, 5, 148, 4, 53, 9, 64, 56],
        "Telink" => vec![81, 6, 1, 0, 138, 36, 0, 0, 0, 0, 9, 64, 1],
        "Sinowealth" => match q[1] {
            128 => vec![5, 128, 1, 0, 0, 0, 0, 0],
            144 => vec![5, 144, 17, 64, 0, 0, 0, 0],
            _ => panic!("wrong Sinowealth command"),
        },
        "Feature09" => vec![9, 12, 9, 1, 1, 0, 1, 0, 64],
        "Semico" | "SemicoMouse" => vec![170, 85, 204, 51, 14, 64, 2],
        "Blk" => vec![85, 101, 64, 3],
        "Xiberia" => {
            let mut frame = vec![85, 101, 0, 64];
            frame.resize(64, 0);
            frame
        }
        "NearLink" => {
            let mut frame = vec![161, 2];
            frame.resize(20, 0);
            frame.extend([2, 37, 64]);
            frame
        }
        "Hecate" => vec![q[0], 53, 187, if q[0] == 208 { 10 } else { 7 }, 0, 1, 64, 1],
        "Yjx" => vec![170, 48, 0, 0, 0, 0, 0, 0, 64, 1],
        "Evision" | "EvisionMouse" => vec![4, q[1], q[2], 26, q[4], 0, 0, 0, 64, 1],
        "Iqunix" => vec![4, 0, 0, 26, 0, 0, 0, 1, 64, 1],
        _ => panic!("no receiver fixture for {family}"),
    }
}

#[test]
fn every_reviewed_receiver_is_bound_to_its_protocol_and_layout() {
    let audit = include_str!("../../docs/audits/wdbm-20261226/devices.csv");
    let mut checked = std::collections::BTreeSet::new();
    for line in audit.lines() {
        let Some((left, right)) = line.split_once(",known_receivers.cpp,") else {
            continue;
        };
        let id = left.split(',').nth(2).unwrap();
        let family = right.split(',').next().unwrap();
        assert!(checked.insert(id), "{id}");
        let (page, usage, input, output, feature, iface) = match family {
            "Compx" => (0xff02, 2, 17, 17, 0, 1),
            "Bitmouse" => (0xff05, 1, 64, 64, 0, 1),
            "Holtek" => (0xff10, 1, 65, 65, 9, 1),
            "DriverCore" => (0xffff, 0, 0, 0, 65, 1),
            "Launcher" => (0xff0a, 1, 65, 65, 0, 1),
            "Icarus" => (0xffb2, 1, 64, 64, 0, 1),
            "Raigor" => (0xffb5, 1, 8, 8, 0, 1),
            "Telink" => (0x008c, 1, 33, 33, 1001, 1),
            "Sinowealth" => (0xff00, 1, 0, 0, 8, 1),
            "Feature09" => (0xff02, 2, 8, 0, 520, 1),
            "Semico" | "SemicoMouse" => (0xff02, 2, 65, 65, 0, 0),
            "Blk" | "Xiberia" => (0xff90, 1, 64, 64, 0, 1),
            "NearLink" => (0xffa0, 2, 64, 64, 0, 1),
            "Hecate" => (0xff02, 2, 64, 64, 0, 1),
            "Yjx" => (0xff01, 16, 65, 65, 0, 1),
            "Evision" | "EvisionMouse" | "Iqunix" => (0xff1c, 0x92, 64, 64, 0, 1),
            _ => panic!("unknown receiver family {family}"),
        };
        let (vid, pid) = crate::hid::models::pair(id).unwrap();
        assert!(crate::hid::matched(vid, pid));
        assert!(!crate::hid::safety::blocked_product((vid, pid)));
        let f = route(id, usize::from(id == "320F:22BA"));
        assert!(
            f.valid() && f.matches_layout(iface, page, usage, [input, output, feature]),
            "{id}"
        );
        assert!(!f.matches_layout(iface, 1, 6, [9, 2, 0]), "{id}");
        assert!(
            !f.matches_layout(iface, page, usage, [input + 1, output, feature]),
            "{id}"
        );
        assert!(
            !f.matches_layout(iface, page, usage, [input, output + 1, feature]),
            "{id}"
        );
        if feature > 0 {
            assert!(
                !f.matches_layout(iface, page, usage, [input, output, feature - 1]),
                "{id}"
            );
        }
        if matches!(
            family,
            "Feature09" | "Sinowealth" | "Semico" | "SemicoMouse"
        ) {
            assert!(
                !f.matches_layout(1 - iface, page, usage, [input, output, feature]),
                "{id}"
            );
        }
        let slow = matches!(family, "Evision" | "Iqunix" | "Semico");
        assert_eq!(f.cache, Some([if slow { 600 } else { 0 }, 600]), "{id}");
        assert_eq!(f.first_attempts, Some(5), "{id}");
        let d = f
            .decode_echo(|q| fixture(family, q))
            .unwrap_or_else(|| panic!("no sample for {id}"));
        assert_eq!(d.percent, 64, "{id}");
        assert_eq!(d.grace_sec, 1800, "{id}");
        assert_eq!(d.key, format!("hid:{id}"));
        let cable = matches!(
            id,
            "373B:11DB"
                | "373B:1264"
                | "373B:1224"
                | "373B:1263"
                | "373B:1223"
                | "373B:1305"
                | "373B:1312"
                | "373B:12DC"
                | "373B:112D"
                | "2022:2867"
        );
        assert_eq!(d.via == crate::hid::CABLE, cable, "{id}");
        assert_eq!(
            d.kind,
            if slow {
                "keyboard"
            } else if matches!(family, "Xiberia" | "Blk" | "Hecate") {
                "headset"
            } else {
                "mouse"
            },
            "{id}"
        );
        assert!(f.simulate(&[0; 64]).is_none(), "{id}");
        if family == "NearLink" {
            let alt = route(id, 1);
            assert!(alt.matches_layout(1, page, usage, [64, 256, 0]));
            assert!(!alt.matches_layout(1, page, usage, [64, 128, 0]));
            assert_eq!(alt.decode_echo(|q| fixture(family, q)).unwrap().percent, 64);
        }
    }
    assert_eq!(checked.len(), 241);
}

#[test]
fn nearlink_excludes_the_second_collection_and_invalid_battery_reports() {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/device-trials/373B-10C9.json"
    ))
    .unwrap();
    let f = route("373B:10C9", 0);
    let previously_shared: Flow =
        serde_json::from_value(file["config"]["flows"][0].clone()).unwrap();
    assert_eq!(f, previously_shared);
    assert!(f.valid());
    assert_eq!(f.release, Some(0x0120));
    assert_eq!(f.descriptor, Some([8, 17, 17]));
    assert!(f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
    assert!(!f.matches_layout(1, 0xff02, 2, [20, 20, 0]));
    assert!(!f.matches_layout(1, 0xff04, 2, [0, 0, 8]));
    assert!(!f.matches_layout(2, 1, 2, [8, 0, 0]));
    assert_eq!(f.steps.len(), 1);
    assert_eq!(f.steps[0].request, checksum(vec![8, 4], 17, 0x55));
    let frame = |n, level, state| checksum(vec![8, 4, 0, 0, 0, n, level, state], 17, 0x55);
    for (n, pct, status) in [(2, 0, 0), (2, 65, 1), (4, 100, 0)] {
        let d = f.decode_samples(&[frame(n, pct, status)]).unwrap();
        assert_eq!((d.percent, d.charging), (i32::from(pct), status == 1));
    }
    let mut damaged = frame(2, 60, 0);
    damaged[16] ^= 1;
    for bad in [
        damaged,
        f.steps[0].request.clone(),
        frame(2, 101, 0),
        frame(2, 55, 2),
        checksum(vec![8, 3, 0, 0, 0, 2, 1], 17, 0x55),
        frame(1, 33, 0),
        vec![8; 16],
    ] {
        assert!(f.decode_samples(&[bad]).is_none());
    }
}

#[test]
fn compx_knows_offline_silent_and_sleeping_receivers() {
    let f = route("379A:3904", 0);
    let d = f.decode_echo(|q| fixture("Compx", q)).unwrap();
    assert_eq!((d.percent, d.millivolts, d.charging), (64, 4000, false));
    let mut writes = 0;
    let d = f
        .execute(|_, q, _, accept| {
            writes += 1;
            assert_eq!(q[1], 3);
            let r = checksum(vec![8, 3], 17, 0x55);
            assert!(accept(&r));
            Some(r)
        })
        .unwrap();
    assert_eq!(writes, 1);
    assert!(!d.connected && d.percent < 0);
    let mut battery = fixture("Compx", &[8, 4]);
    assert_eq!(
        f.decode_samples(&[vec![], battery.clone()])
            .unwrap()
            .percent,
        64
    );
    battery[16] ^= 1;
    assert!(f.decode_samples(&[vec![], battery.clone()]).is_none());
    let d = f
        .decode_samples(&[fixture("Compx", &[8, 3]), battery])
        .unwrap();
    assert!(d.asleep && d.percent < 0);
    assert!(
        f.decode_samples(&[vec![], f.steps[1].request.clone()])
            .is_none()
    );
}

#[test]
fn evision_keyboard_mouse_and_iqunix_are_not_interchangeable() {
    let iq = route("320F:5048", 0);
    let (q, d) = iq.simulate(&[4, 0, 0, 26, 0, 0, 0, 1, 58, 1]).unwrap();
    assert_eq!(q, [4, 0, 0, 26]);
    assert_eq!(d.percent, 58);
    assert!(!d.charging);
    let keyboard = route("3738:00C1", 0);
    let mut first = vec![];
    let d = keyboard
        .execute(|_, q, a, accept| {
            assert_eq!(q[4], 0);
            let r = fixture("Evision", q);
            if a == 0 {
                first = r;
                return None;
            }
            assert_ne!(&q[1..3], &first[1..3]);
            assert!(!accept(&first));
            assert!(accept(&r));
            Some(r)
        })
        .unwrap();
    assert!(d.charging && d.percent == 64);
    assert!(
        keyboard
            .decode_echo(|q| vec![4, q[1], q[2], 26, 0, 0, 0, 1, 50, 1])
            .is_none()
    );
    let mouse = route("320F:706E", 0);
    for (pct, flag) in [(0, 0), (101, 0), (55, 3)] {
        assert!(
            mouse
                .decode_echo(|q| vec![4, q[1], q[2], 26, 2, 0, 0, 0, pct, flag])
                .is_none()
        );
    }
    let d = mouse
        .decode_echo(|q| {
            assert_eq!(q[4], 2);
            vec![4, q[1], q[2], 26, 2, 0, 0, 0, 97, 0]
        })
        .unwrap();
    assert_eq!(d.percent, 97);
    assert!(!d.charging);
}

#[test]
fn aula_watch_uses_its_own_product_name_and_transaction() {
    let aula = route("320F:22BA", 0);
    let mouse = route("320F:22BA", 1);
    assert!(aula.watch.is_some());
    assert_eq!(aula.require_name.as_deref(), Some("AULA-X9"));
    assert_eq!(aula.interface, Some(1));
    assert_eq!(mouse.exclude_name.as_deref(), Some("aula-x9"));
    assert_eq!(mouse.steps[0].request, [4, 0, 0, 26, 2]);
    let mut writes = vec![];
    let d = aula
        .execute(|_, q, _, accept| {
            writes.push(q[3]);
            let r = vec![4, 0, 0, q[3], 0, 0, 0, 0, 80, 1];
            assert!(accept(&r));
            Some(r)
        })
        .unwrap();
    assert_eq!(writes, [1, 26, 2]);
    assert!(d.charging && d.percent == 80);
    assert!(
        crate::hid::autodetect::family((0x320f, 0x22ba), 1, (0xff1c, 0x92), (64, 64, 0)).is_none()
    );
}

#[test]
fn launcher_filter_and_zero_battery_rules_are_protocol_specific() {
    let launch = route("1915:0728", 0);
    for tag in [140, 142] {
        let mut r = checksum(vec![65, 0, tag, 1, 0, 1, 42], 64, 161);
        let d = launch.simulate(&r).unwrap().1;
        assert_eq!(d.percent, 42);
        assert!(!d.charging);
        r[63] ^= 1;
        assert!(launch.simulate(&r).is_none());
    }
    assert!(
        launch
            .simulate(&checksum(vec![65, 0, 141, 1, 0, 0, 42], 64, 161))
            .is_none()
    );
    let core = route("3662:2006", 0);
    let mut r = fixture("DriverCore", &[]);
    r[8] = 0;
    let d = core.simulate(&r).unwrap().1;
    assert!(!d.connected && d.percent < 0);
    r[8] = 91;
    r.remove(0);
    r.push(0);
    let d = core.simulate(&r).unwrap().1;
    assert_eq!(d.percent, 91);
    assert!(d.charging);
    let raigor = route("32C2:0018", 0);
    assert!(raigor.simulate(&[181, 5, 148, 4, 0, 0, 0, 0]).is_none());
    assert_eq!(
        raigor
            .simulate(&[181, 103, 0, 0, 0, 0, 0, 23])
            .unwrap()
            .1
            .percent,
        23
    );
    assert!(raigor.detect_keyboard);
    assert!(keyboard_only([(0xffb5, 1), (1, 6)].into_iter()));
    for pair in [(1, 2), (1, 4), (1, 5), (13, 5)] {
        assert!(!keyboard_only([(1, 6), pair].into_iter()));
    }
    let d = route("373B:112D", 0)
        .simulate(&[130, 0, 0, 0, 0, 0, 0, 0, 99, 0])
        .unwrap()
        .1;
    assert!(d.asleep && d.percent < 0);
}

#[test]
fn composite_radio_selects_only_a_bidirectional_data_id_on_the_same_collection() {
    // Issue 23. The support form describes the common shape, not the
    // descriptor or a battery sample. All traffic below is synthetic.
    let f = route("35BB:A226", 0);
    assert!(f.valid());
    assert!(f.matches_layout(3, 0xff02, 2, [64, 64, 0]));
    assert!(!f.matches_layout(3, 0x0c, 1, [3, 0, 0]));
    let report = u8::try_from(f.descriptor.unwrap()[0]).unwrap();
    for order in [[0xed, 0xd0, 0xee], [0xee, 0xed, 0xd0], [0xd0, 0xee, 0xed]] {
        let entries = order.map(|_| super::super::discovery::Descriptor::default());
        let mut opens = 0;
        for attempt in 1..=3 {
            let mut requests = vec![];
            for (meta, id) in entries.iter().zip(order) {
                if ReportIds::excluded(Some(meta), ReportBinding::Duplex(report)) {
                    continue;
                }
                opens += 1;
                if ReportIds::check_live(
                    Some(meta),
                    ReportBinding::Duplex(report),
                    &[0x85, id, 0x81, 2, 0x91, 2],
                ) {
                    requests.push(id);
                }
            }
            assert_eq!(requests, [0xd0]);
            assert_eq!(opens, attempt + 2);
        }
    }
    for (level, charging) in [(1, false), (63, true), (100, false)] {
        let mut reply = [0u8; 64];
        reply[..8].copy_from_slice(&[0xd0, 0x35, 0xbb, 10, 0, 1, level, u8::from(charging)]);
        let reading = f
            .decode_echo(|query| {
                assert_eq!(query, [0xd0, 0x35, 0xbb, 1]);
                assert!(f.steps[0].pad_output);
                reply.to_vec()
            })
            .unwrap();
        assert_eq!(
            (reading.percent, reading.charging),
            (i32::from(level), charging)
        );
        assert_eq!(reading.via, crate::hid::WIRELESS);
        assert!(f.simulate(&reply[..7]).is_none());
        for (index, value) in [
            (0, 0xe0),
            (1, 0xff),
            (2, 0),
            (3, 7),
            (4, 1),
            (5, 0),
            (6, 0),
            (6, 101),
            (6, 255),
        ] {
            let mut wrong = reply;
            wrong[index] = value;
            assert!(f.simulate(&wrong).is_none());
        }
    }
}

#[test]
fn descriptor_ids_follow_global_state_and_reject_padding_or_truncated_items() {
    let meta = super::super::discovery::Descriptor::default();
    assert!(!ReportIds::check_live(
        Some(&meta),
        ReportBinding::Duplex(4),
        &[0x85]
    ));
    assert!(!ReportIds::excluded(Some(&meta), ReportBinding::Duplex(4)));
    assert!(ReportIds::check_live(
        Some(&meta),
        ReportBinding::Duplex(4),
        &[0x85, 4, 0x81, 2, 0x91, 2]
    ));
    assert!(ReportIds::excluded(Some(&meta), ReportBinding::Duplex(3)));
    // A cached match cannot authorize a changed descriptor or a failed read.
    assert!(!ReportIds::check_live(
        Some(&meta),
        ReportBinding::Duplex(4),
        &[0x85, 3, 0x81, 2, 0x91, 2]
    ));
    assert!(!ReportIds::check_live(
        Some(&meta),
        ReportBinding::Duplex(4),
        &[]
    ));
    let after_replug = super::super::discovery::Descriptor::default();
    assert!(!ReportIds::excluded(
        Some(&after_replug),
        ReportBinding::Duplex(3)
    ));
    assert!(ReportIds::check_live(
        Some(&after_replug),
        ReportBinding::Duplex(3),
        &[0x85, 3, 0x81, 2, 0x91, 2]
    ));
    let ids = ReportIds::parse(&[
        0x85, 63, 0x81, 2, 0xa4, 0x85, 255, 0x91, 2, 0x81, 2, 0xb4, 0x91, 0,
    ])
    .unwrap();
    for id in 0..=u8::MAX {
        assert_eq!(
            ids.contains(ReportBinding::Duplex(id)),
            matches!(id, 63 | 255)
        );
    }
    assert!(!input_output_descriptor(2, &[0x85, 2, 0x81, 1, 0x91, 2]));
    assert!(!input_output_descriptor(2, &[0x85, 2, 0x81, 2, 0x91, 3]));
    assert!(input_output_descriptor(0, &[0x81, 2, 0x91, 2]));
    for invalid in [
        &[][..],
        &[0x85, 0],
        &[0x85],
        &[0xa4, 0x85, 2],
        &[0xb4],
        &[0x81, 2, 0x91, 2, 0x85],
        &[0xfe],
    ] {
        assert!(ReportIds::parse(invalid).is_none());
    }
}

#[test]
fn headset_alternate_reports_must_have_their_own_signature() {
    let d0 = route("35BB:A008", 0);
    let e0 = route("35BB:A008", 1);
    assert_eq!(d0.descriptor, Some([208, 64, 64]));
    assert_eq!(e0.descriptor, Some([224, 64, 64]));
    assert!(e0.fallback);
    assert!(!input_output_descriptor(
        208,
        &[133, 208, 129, 0, 133, 224, 145, 0]
    ));
    assert!(input_output_descriptor(224, &[133, 224, 129, 0, 145, 0]));
    assert!(d0.simulate(&[208, 53, 187, 7, 0, 1, 80, 0]).is_none());
    assert!(e0.simulate(&[224, 53, 187, 10, 0, 1, 80, 0]).is_none());
    let d = e0.simulate(&[224, 53, 187, 7, 0, 1, 80, 0]).unwrap().1;
    assert_eq!(d.via, crate::hid::CABLE);
    assert!(!d.charging);
    let x = route("36F9:F016", 0);
    let mut r = vec![85, 16, 1, 0, 1, 0, 0, 184];
    r.resize(64, 0);
    assert_eq!(x.decode_samples(&[vec![], r.clone()]).unwrap().percent, 56);
    r[4] = 2;
    assert!(x.decode_samples(&[vec![], r]).is_none());
    let b = route("36F9:F016", 1);
    assert!(b.fallback);
    let d = b.simulate(&[85, 101, 100, 4]).unwrap().1;
    assert!(d.full && !d.charging);
    for state in [0, 1, 26] {
        assert!(b.simulate(&[85, 101, 77, state]).is_none());
    }
}

#[test]
fn telink_status_is_a_short_control_transfer_on_a_large_feature_collection() {
    for id in ["248A:FF41", "248A:FF43", "248A:FF4B"] {
        let f = route(id, 0);
        let step = &f.steps[0];
        assert_eq!(step.op, Op::Control);
        assert_eq!(step.control_size(1001), Some(21));
        assert_eq!(step.control_size(20), None);
        let mut r = fixture("Telink", &[]);
        assert!(step.vendor_matches(&r, 0x248a));
        assert!(!step.vendor_matches(&r, 0x258a));
        r[10] = 1;
        let d = f.simulate(&r).unwrap().1;
        assert!(!d.connected && d.percent < 0);
        r[10] = 0;
        r[12] = 0;
        let d = f.simulate(&r).unwrap().1;
        assert_eq!(d.via, crate::hid::CABLE);
        assert!(!d.charging);
        r[10] = 2;
        assert!(f.simulate(&r).is_none());
    }
    let legacy = route("3434:D030", 0);
    assert_eq!(legacy.steps[0].control_size(1001), Some(1001));
}

#[test]
fn feature_report_selection_is_disjoint_from_duplex_and_fails_closed() {
    use ReportBinding::{Duplex, SingleFeature};
    let cached = super::super::discovery::Descriptor::default();
    let desc = [
        0x85, 6, 0xb1, 2, 0xa4, 0x85, 9, 0xb1, 1, 0x81, 2, 0x91, 2, 0xb4, 0xb1, 2,
    ];
    assert!(ReportIds::check_live(
        Some(&cached),
        SingleFeature(6),
        &desc
    ));
    assert!(ReportIds::excluded(Some(&cached), SingleFeature(9)));
    assert!(ReportIds::excluded(Some(&cached), Duplex(6)));
    assert!(!ReportIds::excluded(Some(&cached), Duplex(9)));
    for bad in [
        &[][..],
        &[0x85, 6, 0xb1],
        &[0x85, 6, 0xb1, 1],
        &[0x85, 6, 0x81, 2, 0x91, 2],
        &[0x85, 6, 0xb1, 2, 0x85, 9, 0xb1, 2, 0x85, 6, 0xb1, 2],
    ] {
        assert!(!ReportIds::check_live(Some(&cached), SingleFeature(6), bad));
    }
    let fresh = super::super::discovery::Descriptor::default();
    assert!(ReportIds::check_live(
        Some(&fresh),
        SingleFeature(9),
        &[0x85, 9, 0xb1, 2]
    ));
    assert!(ReportIds::excluded(Some(&fresh), SingleFeature(6)));
}
