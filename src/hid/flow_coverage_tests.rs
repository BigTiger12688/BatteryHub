//! Offline HID replays for the device inventory. No device is opened.
use super::*;

#[test]
fn catalog_entries_round_trip_in_the_production_index() {
    let mut seen = std::collections::BTreeSet::new();
    let mut failures = Vec::new();
    for row in include_str!("../../docs/audits/device-coverage-20261229/profiles.tsv")
        .lines()
        .skip(1)
    {
        let id = row.split('\t').next().unwrap();
        assert!(seen.insert(id), "repeated interface {id}");
        let Some(c) = engine::BASE.configs.load(id) else {
            failures.push(id);
            continue;
        };
        assert!(c.valid(), "invalid {id}");
        let (vid, pid) = super::super::models::pair(id).unwrap();
        assert!(super::super::matched(vid, pid), "unreachable {id}");
        assert!(
            !super::super::safety::blocked_product((vid, pid)),
            "blocked {id}"
        );
        for (index, f) in c.flows.iter().enumerate() {
            assert!(f.valid(), "invalid {id} flow {index}");
        }
    }
    assert!(
        failures.is_empty(),
        "missing profiles in production index: {failures:?}"
    );
}

fn family(protocol: &str) -> impl Iterator<Item = (&'static str, &'static str, Flow)> {
    let mut rows = include_str!("../../docs/audits/device-coverage-20261229/profiles.tsv")
        .lines()
        .skip(1)
        .filter_map(move |row| {
            let mut cols = row.split('\t');
            let id = cols.next()?;
            let anchor = cols.next()?;
            (cols.next()? == protocol).then(|| {
                let f = engine::BASE.configs.load(id).unwrap().flows[0].clone();
                assert!(f.valid(), "{id}");
                (id, anchor, f)
            })
        })
        .peekable();
    assert!(rows.peek().is_some(), "missing {protocol} fixtures");
    rows
}

fn sealed(mut r: [u8; 17]) -> [u8; 17] {
    r[16] = r[..16].iter().fold(85u8, |x, y| x.wrapping_sub(*y));
    r
}

#[test]
fn status_only_routes_keep_their_exact_command_and_layout() {
    for protocol in [
        "Status 08 2E",
        "Headset D0 E0",
        "CompX wired pair",
        "Status AA 12",
        "NearLink A0 02",
        "NearLink feature 83",
    ] {
        for (id, anchor, first) in family(protocol) {
            assert_eq!(first.key, format!("hid:{anchor}"));
            for f in &engine::BASE.configs.load(id).unwrap().flows {
                let sizes = match protocol {
                    "NearLink feature 83" => [0, 0, 65],
                    "CompX wired pair" => [17, 17, 0],
                    "Status AA 12" => [65, 65, 0],
                    "NearLink A0 02" => [64, f.sizes[1][1], 0],
                    _ => [64, 64, 0],
                };
                assert!(
                    f.matches_layout(1, f.page.unwrap(), f.usages[0], sizes),
                    "{id}"
                );
                assert!(!f.matches_layout(1, 1, 2, sizes));
                let tag = if f.wired { 224 } else { 208 };
                let (prefix, r, level, charging): (&[u8], Vec<u8>, usize, bool) = match protocol {
                    "Status 08 2E" => (&[8, 46], vec![8, 46, 0, 0, 74, 1, 1], 4, true),
                    "Headset D0 E0" => (
                        &[tag, 53, 187, 1],
                        vec![tag, 53, 187, if f.wired { 7 } else { 10 }, 0, 1, 74, 1],
                        6,
                        true,
                    ),
                    "CompX wired pair" => (
                        &[8, 4],
                        sealed([8, 4, 0, 0, 0, 2, 74, 1, 15, 60, 0, 0, 0, 0, 0, 0, 0]).to_vec(),
                        6,
                        true,
                    ),
                    "Status AA 12" => (&[0, 170, 18], vec![85, 18, 3, 0, 1, 74, 0], 5, true),
                    "NearLink A0 02" => {
                        let mut r = vec![161, 2];
                        r.resize(20, 0);
                        r.extend([2, 37, 74]);
                        (&[160, 2], r, 22, false)
                    }
                    "NearLink feature 83" => (
                        &[0, 0, 0, 2, 2, 0, 131],
                        vec![0, 161, 0, 0, 2, 0, 131, 1, 74, 0],
                        8,
                        true,
                    ),
                    _ => unreachable!(),
                };
                let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
                assert!(q.starts_with(prefix), "{id}");
                assert_eq!((d.percent, d.charging), (74, charging), "{id}");
                assert!(f.simulate(&q).is_none(), "{id}");
                assert!(f.simulate(&r[..level]).is_none(), "{id}");
                let mut bad = r.clone();
                bad[level] = 101;
                assert!(f.simulate(&bad).is_none(), "{id}");
                if protocol == "Status 08 2E" {
                    assert_eq!(q.len(), 64);
                    assert_eq!(q[63], 54);
                    assert!(f.simulate(&[8, 46, 0, 0, 67, 0, 0]).is_none());
                    assert_eq!(f.simulate(&[8, 14, 0, 1, 61, 0, 0]).unwrap().1.percent, 61);
                }
                if protocol == "Headset D0 E0" {
                    bad = r;
                    bad[0] ^= 48;
                    assert!(f.simulate(&bad).is_none());
                }
            }
        }
    }
}

#[test]
fn nearlink_selects_a_single_transport_and_sends_to_the_right_side() {
    for (id, _, f) in family("BitMouse 72") {
        let d = f
            .decode_echo(|q| {
                assert_eq!(q[5], u8::from(!f.wired));
                assert_eq!(q[1], q[2..].iter().sum::<u8>());
                vec![8, 114, 0, 0, 0, q[6], 0, if q[6] == 7 { 68 } else { 1 }]
            })
            .unwrap();
        assert!(d.percent == 68 && d.charging);
        assert!(f.simulate(&[8, 114, 255, 0, 0, 7, 0, 55]).is_none());
        let flows = &engine::BASE.configs.load(id).unwrap().flows;
        assert_eq!(
            flows
                .iter()
                .filter(|x| x.matches_layout(1, 0xff05, 1, [64, 64, 0]))
                .count(),
            1
        );
        let alternate = flows
            .iter()
            .filter(|x| x.matches_layout(1, 0xff02, 2, [17, 17, 0]))
            .collect::<Vec<_>>();
        assert_eq!(alternate.len(), usize::from(id == "373B:12AF"));
        if let Some(other) = alternate.first() {
            assert_eq!(other.key, f.key);
            let r = sealed([8, 4, 0, 0, 0, 2, 84, 0, 15, 50, 0, 0, 0, 0, 0, 0, 0]);
            assert_eq!(other.simulate(&r).unwrap().1.percent, 84);
        }
    }
}

#[test]
fn keyboard_and_mouse_sequences_reject_stale_replies() {
    for p in ["Evision sequence", "Evision 20"] {
        for (id, _, f) in family(p) {
            let fmin = p == "Evision 20";
            let variant = if fmin || f.kind == "keyboard" { 6 } else { 2 };
            let reply = |q: &[u8], delta, state| {
                vec![4, q[1] ^ delta, q[2], 26, variant, 0, 0, 0, 58, state]
            };
            for state in [0, 1, 2] {
                let d = f
                    .decode_echo(|q| {
                        assert_eq!(q[4], variant);
                        if fmin {
                            assert_eq!(&q[1..3], &[32, 0]);
                        }
                        reply(q, 0, state)
                    })
                    .unwrap_or_else(|| panic!("{id}"));
                assert_eq!(
                    (d.percent, d.charging),
                    (58, state == 2 || state == 1 && !fmin),
                    "{id}"
                );
            }
            assert!(f.decode_echo(|q| reply(q, 1, 1)).is_none(), "{id}");
            assert!(f.decode_echo(|q| reply(q, 0, 3)).is_none(), "{id}");
        }
    }
}

#[test]
fn charging_voltage_is_not_a_full_battery_signal() {
    for (_, _, f) in family("Feature 0C 20") {
        let mut r = [0; 33];
        r[..7].copy_from_slice(&[12, 1, 32, 0, 1, 0, 24]);
        r[18] = 81;
        assert_eq!(f.simulate(&r).unwrap().1.percent, 81);
        r[18] = 100;
        r[19] = 1;
        let charging = f.simulate(&r).unwrap().1;
        assert!(charging.charging && !charging.full && charging.percent == -1);
        r[19] = 2;
        let full = f.simulate(&r).unwrap().1;
        assert!(full.full && full.percent == 100);
    }
}

#[test]
fn duplex_status_requires_the_right_collection_command_checksum_and_fields() {
    let valid = sealed([8, 4, 0, 0, 0, 2, 76, 1, 15, 4, 0, 0, 0, 0, 0, 0, 0]);
    for (id, anchor, f) in family("CompX 08 04") {
        assert_eq!(f.descriptor, Some([8, 17, 17]));
        assert!(f.matches_layout(1, 0xff02, 2, [17, 17, 0]), "{id}");
        for (page, usage, sizes) in [
            (1, 2, [17, 17, 0]),
            (0xff02, 1, [17, 17, 0]),
            (0xff02, 2, [17, 0, 17]),
            (0xff02, 2, [64, 64, 0]),
        ] {
            assert!(!f.matches_layout(1, page, usage, sizes), "{id}");
        }
        assert_eq!(f.steps.len(), 1);
        assert_eq!(f.steps[0].op, Op::Output);
        let (q, d) = f.simulate(&valid).unwrap();
        assert_eq!(q, [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73]);
        assert_eq!((d.percent, d.millivolts, d.charging), (76, 3844, true));
        assert_eq!(d.key, format!("mouse:{anchor}"));
        assert!(f.simulate(&q).is_none());
        assert!(f.simulate(&valid[..16]).is_none());
        for (at, n) in [(0, 9), (1, 3), (2, 1), (5, 0), (6, 0), (6, 101), (7, 2)] {
            let mut r = valid;
            r[at] = n;
            assert!(f.simulate(&sealed(r)).is_none(), "{id}: {at}");
        }
        let mut corrupt = valid;
        corrupt[6] ^= 1;
        assert!(f.simulate(&corrupt).is_none());
        if id == "3554:F515" {
            assert!(f.alias("Wireless Mouse").is_none());
            assert_eq!(f.alias("g03 v2"), Some("AUSDOM G03 V2"));
            assert_eq!(f.alias("EWEADN Z7"), Some("EWEADN Z7"));
        }
    }
}

#[test]
fn link_check_precedes_power_and_an_offline_link_skips_power() {
    let power = [8, 4, 0, 0, 0, 2, 95, 0, 15, 240, 0, 0, 0, 0, 0, 0, 233];
    for (id, _, f) in family("CompX link + power") {
        assert!(f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
        assert!(!f.matches_layout(1, 0xff04, 2, [17, 17, 0]));
        for link in [0, 1] {
            let mut queries = Vec::new();
            let d = f
                .execute(|_, q, _, accept| {
                    queries.push(q[1]);
                    let r = match q[1] {
                        3 => sealed([8, 3, 0, 0, 0, 1, link, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
                        4 => power,
                        _ => panic!("unexpected request for {id}"),
                    };
                    assert!(!accept(q));
                    accept(&r).then(|| r.to_vec())
                })
                .unwrap();
            if link == 0 {
                assert_eq!(queries, [3]);
                assert!(!d.connected && !d.charging && d.percent == -1);
            } else {
                assert_eq!(queries, [3, 4]);
                assert_eq!((d.percent, d.millivolts, d.charging), (95, 4080, false));
            }
        }
        assert!(f.decode_echo(|q| q.to_vec()).is_none());
    }
}

#[test]
fn compact_status_frames_enforce_report_boundaries_and_power_flags() {
    // Report id is part of the reply unless the selected collection strips it.
    type Sample<'a> = (&'a str, &'a [u8], &'a [u8], usize, i32, bool);
    let cases: &[Sample<'_>] = &[
        (
            "Status 08 02",
            &[8, 2, 0, 0, 0, 245],
            &[8, 2, 0, 0, 4, 0, 1, 0xc2, 0, 46],
            7,
            66,
            true,
        ),
        (
            "Keyboard 09 87",
            &[9, 135, 0, 0, 1, 0, 2],
            &[9, 135, 0, 0, 1, 0, 2, 0, 74, 16],
            8,
            74,
            true,
        ),
        (
            "Keyboard 06 1F",
            &[6, 31, 0, 0, 2, 33],
            &[6, 31, 0, 0, 0, 0, 0, 85, 74, 1],
            8,
            74,
            true,
        ),
        (
            "Mouse 51 06",
            &[81, 6],
            &[81, 6, 1, 0, 138, 36, 0, 0, 0, 0, 8, 74, 1],
            11,
            74,
            true,
        ),
        (
            "Headset 02 0B",
            &[2, 11, 1],
            &[2, 11, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0],
            4,
            70,
            false,
        ),
        ("Passive 11 01", &[], &[17, 0, 0, 1, 73], 4, 73, false),
        (
            "Passive BD",
            &[],
            &[189, 1, 0, 110, 100, 100, 0, 2, 72],
            8,
            72,
            true,
        ),
        (
            "Feature 00 83",
            &[0, 0, 0, 2, 2, 0, 131],
            &[0, 161, 0, 2, 2, 0, 131, 1, 74],
            8,
            74,
            true,
        ),
    ];
    for &(tag, q, r, index, percent, charging) in cases {
        for (id, _, f) in family(tag) {
            let (req, dev) = f.simulate(r).unwrap_or_else(|| panic!("{id} reply"));
            if tag == "Mouse 51 06" {
                assert_eq!(req.len(), 21);
                assert!(req.starts_with(q) && req[2..].iter().all(|&b| b == 0));
            } else {
                assert_eq!(req, q, "{id}");
            }
            assert_eq!((dev.percent, dev.charging), (percent, charging), "{id}");
            assert!(f.simulate(&req).is_none(), "{id} echo");
            if q.is_empty() {
                assert!(f.listen && f.steps[0].op == Op::Input);
            }
            assert!(f.simulate(&r[..index]).is_none(), "{id} short");
            let mut bad = r.to_vec();
            bad[index] = 101;
            assert!(f.simulate(&bad).is_none(), "{id} range");
            bad = r.to_vec();
            bad[0] ^= 0x40;
            assert!(f.simulate(&bad).is_none(), "{id} command");
        }
    }
}

#[test]
fn headset_states_distinguish_echo_sleep_charge_and_full() {
    for (id, _, _) in family("Headset 55 65") {
        for f in &engine::BASE.configs.load(id).unwrap().flows {
            let prefixed = f.sizes[1][1] == 65;
            let reply = |level, state| {
                let mut r = vec![85, 101, level, state];
                if prefixed {
                    r.insert(0, 0)
                }
                f.simulate(&r)
            };
            let (q, b) = reply(81, 2).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((b.percent, b.charging, b.full), (81, false, false));
            assert_eq!(
                q,
                if prefixed {
                    vec![0, 85, 101, 1]
                } else {
                    vec![85, 101, 1]
                }
            );
            assert!(reply(1, 0).is_none() && reply(80, 26).is_none());
            assert!(reply(101, 2).is_none() && reply(0, 3).is_none());
            assert!(reply(59, 3).unwrap().1.charging);
            let full = reply(0, 4).unwrap().1;
            assert!(full.full && full.percent == 100);
            if id == "10D6:4801" {
                assert!(f.alias("XIBERIA K03S").is_some());
                assert!(f.alias("Wireless Headset").is_none());
            }
        }
    }
}

#[test]
fn integrity_fields_are_checked_before_decoding_charge() {
    for (tag, mut r, at, value) in [
        (
            "Keyboard 55 05",
            vec![170, 5, 0, 227, 1, 32, 0, 0, 194],
            8,
            66,
        ),
        ("Mouse DMS1", vec![1, 0, 142, 1, 0, 1, 66], 6, 66),
        ("Status 02 12", vec![2, 18, 1, 0, 72], 4, 72),
    ] {
        r.resize(64, 0);
        if tag == "Mouse DMS1" {
            r[63] = 206;
        }
        if tag == "Status 02 12" {
            r[62..].copy_from_slice(&[12, 235]);
        }
        for (id, _, f) in family(tag) {
            let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(d.percent, value);
            assert_eq!(d.charging, tag != "Status 02 12");
            assert!(f.simulate(&q).is_none());
            let mut invalid = r.clone();
            invalid[at] ^= 1;
            assert!(f.simulate(&invalid).is_none());
        }
    }
}

#[test]
fn multiple_packets_and_nonlinear_readings_require_their_own_reply() {
    for (id, _, f) in family("Headset C8") {
        for (kind, header, at) in [(3, [16, 14, 0], 27), (59, [8, 0, 14], 25)] {
            let mut r = vec![200, 57, 0, 0, 63, 0, 74, 0, 218, 218, 218, 218];
            r.resize(43, 0);
            r[17] = 200;
            r[18] = kind;
            r[21..24].copy_from_slice(&header);
            r[at] = 68;
            let a = &f.steps[0].request;
            let b = &f.steps[1].request;
            assert_eq!(b[23], a[6..].iter().fold(0, |a, b| a ^ b));
            let decode = |data| f.decode_samples(&[vec![], data]);
            assert_eq!(
                decode(r.clone()).unwrap_or_else(|| panic!("{id}")).percent,
                68
            );
            r[at + 1] = 1;
            assert!(decode(r).is_none());
        }
    }
    for (id, _, f) in family("Gamepad 80 F9") {
        for (status, p, c) in [(0x60, 33, true), (0x10, 67, false), (0xd0, 100, false)] {
            let mut r = [0; 20];
            r[0..5].copy_from_slice(&[129, 249, 0, 0, 15]);
            r[13] = status;
            let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((d.percent, d.charging), (p, c));
            assert!(f.simulate(&q).is_none());
            r[13] = 0xff;
            assert!(f.simulate(&r).is_none());
        }
    }
    for (id, _, f) in family("Audio pipe 06 07") {
        let (q, d) = f
            .simulate(&[214, 12, 0, 0, 72])
            .unwrap_or_else(|| panic!("{id}"));
        assert!(q.starts_with(&[6, 7, 128, 5, 90, 3, 0, 214, 12]));
        assert_eq!((d.percent, d.charging), (72, f.wired));
        assert!(f.simulate(&[214, 12, 0, 0, 101]).is_none());
    }
}

#[test]
fn disconnected_receiver_does_not_get_a_second_request() {
    for (id, _, f) in family("Link 0B D0") {
        for linked in [0, 1] {
            let mut sent = vec![];
            let d = f
                .execute(|_, q, _, accept| {
                    sent.push(q[1]);
                    let mut r = vec![10, q[1], 2, 0, linked];
                    r.resize(17, 0);
                    r.extend([1, 63, 0]);
                    accept(&r).then_some(r)
                })
                .unwrap_or_else(|| panic!("{id}"));
            assert_eq!(d.connected, linked == 1);
            if linked == 1 {
                assert_eq!(sent, [208, 129]);
                assert!(d.percent == 63 && d.charging);
            } else {
                assert_eq!(sent, [208]);
                assert_eq!(d.percent, -1);
            }
        }
    }
}

#[test]
fn command_and_response_are_not_interchangeable() {
    // Request, positive reply, incompatible reply. Lengths include a report id where present.
    type Sample<'a> = (&'a str, &'a [u8], &'a [u8], &'a [u8], i32, bool);
    let cases: &[Sample<'_>] = &[
        (
            "Mouse C0 0A",
            &[0, 192, 10],
            &[0, 192, 10, 4, 0, 1, 70, 1, 0, 226, 2, 67],
            &[0, 192, 10, 3, 0, 1, 70, 1, 0, 226, 2, 67],
            67,
            true,
        ),
        (
            "Passive 09",
            &[],
            &[9, 64, 0, 0, 0, 0, 0, 0, 0],
            &[9, 101, 0, 0, 0, 0, 0, 0, 0],
            64,
            false,
        ),
        (
            "Keyboard get 06",
            &[6],
            &[0, 0, 0, 0, 0, 0, 0, 71],
            &[6, 0, 0, 0, 0, 0, 0, 128],
            71,
            false,
        ),
        (
            "Controller 02 15",
            &[2, 21],
            &[2, 21, 76, 0, 33],
            &[2, 21, 0, 0, 0],
            76,
            true,
        ),
        (
            "Controller 02 AD",
            &[2, 173],
            &[2, 173, 200, 8, 11],
            &[2, 173, 0, 0, 0],
            80,
            true,
        ),
        (
            "Feature 83 receiver",
            &[0, 0, 0, 2, 2, 0, 131],
            &[0, 161, 0, 0, 2, 0, 131, 1, 75],
            &[0, 163, 0, 0, 2, 0, 131, 1, 75],
            75,
            true,
        ),
        (
            "Status B0",
            &[0, 176],
            &[176, 1, 82, 2, 1, 0, 0],
            &[177, 1, 82, 2, 1, 0, 0],
            82,
            true,
        ),
        (
            "Audio 0C 06",
            &[12, 2, 3, 1, 0, 6],
            &[12, 2, 3, 1, 0, 6, 74, 15, 0],
            &[12, 2, 3, 1, 0, 72, 1],
            74,
            false,
        ),
    ];
    for &(tag, request, good, bad, percent, charging) in cases {
        for (id, _, f) in family(tag) {
            let (q, d) = f.simulate(good).unwrap_or_else(|| panic!("{id} reply"));
            assert_eq!(q, request, "{id}");
            assert_eq!((d.percent, d.charging), (percent, charging), "{id}");
            assert!(f.simulate(bad).is_none(), "{id} wrong status");
            assert!(f.simulate(&[]).is_none(), "{id} empty");
            assert!(f.simulate(&q).is_none(), "{id} echo");
            if tag == "Keyboard get 06" {
                assert_eq!(f.steps[0].op, Op::Get);
            }
        }
    }
}

#[test]
fn input_and_feature_collections_cannot_be_swapped() {
    for (id, _, f) in family("Feature 08 04") {
        let mut r = sealed([9, 4, 0, 0, 0, 0, 7, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(f.steps[0].send_on, Some([0xff02, 2, 1, 17, 1024]));
        assert!(f.matches_layout(1, 0xff01, 0, [17, 0, 0]));
        assert!(!f.matches_layout(1, 0xff02, 2, [0, 0, 17]));
        let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert!(q.starts_with(&[8, 4]));
        assert!(d.percent == 70 && d.charging);
        r[6] = 6;
        assert!(f.simulate(&r).is_none());
    }
    for (id, _, f) in family("Mouse B3 06") {
        let mut r = [0; 21];
        r[0] = 180;
        r[1] = 6;
        r[20] = 0x80 | 71;
        let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(q, [179, 6]);
        assert_eq!((d.percent, d.charging), (71, true));
        r[0] = 179;
        assert!(f.simulate(&r).is_none());
    }
    for (id, _, f) in family("Passive 12") {
        let mut r = [0; 65];
        r[1] = 18;
        r[2] = 0x80 | 16;
        let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert!(q.is_empty() && f.listen && f.steps[0].op == Op::Input);
        assert!(d.charging && d.percent == 75);
        r[2] = 22;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn structured_reports_require_consistent_lengths_and_checksums() {
    for (id, _, f) in family("Record C4") {
        let mut r = vec![0xc4, 15, 0, 0, 4, 0x41, 0, 20, 0, 0x42, 0, 63, 0];
        let checksum = r.iter().fold(0u16, |a, &b| a.wrapping_sub(u16::from(b)));
        r.extend(checksum.to_le_bytes());
        let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(q, [0xc4, 9, 0, 0, 4, 0x42, 0, 0xed, 0xfe]);
        assert_eq!(d.percent, 63);
        r[11] = 55;
        assert!(f.simulate(&r).is_none());
    }
    for (id, _, f) in family("Status 4D 01") {
        let mut r = vec![
            0x4d, 1, 255, 14, 0, 9, 0, 0, 55, 56, 0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 67, 0,
        ];
        r.push(r[2..].iter().fold(0, |a, b| a ^ b));
        let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert!(q.starts_with(&[77, 1, 1, 0, 0, 9]));
        assert_eq!((d.percent, d.charging), (67, true));
        r[3] = 40;
        assert!(f.simulate(&r).is_none());
    }
    for (id, _, f) in family("Property bus") {
        assert!(f.matches_layout(3, 0xff42, 1, [64, 64, 0]), "{id}");
        assert!(!f.matches_layout(1, 0xff01, 1, [64, 64, 0]));
        let decode = |v: u32| {
            f.decode_samples(&[
                vec![2, 0, 0, 0],
                v.to_le_bytes().to_vec(),
                vec![0; 4],
                vec![1, 0, 0, 0],
            ])
        };
        let d = decode(835).unwrap_or_else(|| panic!("{id}"));
        assert_eq!((d.percent, d.charging), (84, true));
    }
}

#[test]
fn status_from_shared_receivers_rejects_echoes_sibling_targets_and_bad_levels() {
    for (protocol, page, usage, shape, request, data, level, charging) in [
        (
            "Mouse F0 30",
            0xff01,
            16,
            [64, 64, 0],
            &[240, 48, 1][..],
            vec![(0, 240), (1, 48), (2, 1), (8, 67), (9, 1)],
            8,
            true,
        ),
        (
            "Status 8B",
            0xff02,
            1,
            [65, 65, 0],
            &[0, 139, 0, 0, 0, 0, 0, 0, 116],
            vec![(0, 139), (1, 67)],
            1,
            false,
        ),
        (
            "Status 55 65 flags",
            0xff90,
            1,
            [64, 64, 0],
            &[85, 101, 1],
            vec![(0, 85), (1, 101), (2, 67), (3, 3)],
            2,
            true,
        ),
        (
            "Feature 03 22",
            0xff00,
            1,
            [0, 0, 64],
            &[3, 34, 80, 0, 2, 79, 129],
            vec![(0, 3), (1, 80), (3, 11), (4, 2), (5, 1), (6, 195)],
            6,
            true,
        ),
    ] {
        for (id, _, f) in family(protocol) {
            assert!(f.matches_layout(1, page, usage, shape), "{id}");
            assert!(!f.matches_layout(1, 1, usage, shape), "{id}");
            let mut r = [0; 64];
            for &(pos, b) in &data {
                r[pos] = b
            }
            let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert!(q.starts_with(request), "{id}");
            assert_eq!((d.percent, d.charging), (67, charging), "{id}");
            let mut echo = [0; 64];
            echo[..request.len()].copy_from_slice(request);
            assert!(f.simulate(&echo).is_none(), "{id}");
            assert!(f.simulate(&r[..level]).is_none());
            let mut other = r;
            match protocol {
                "Mouse F0 30" => other[2] = 2,
                "Status 8B" => other[0] = 138,
                "Status 55 65 flags" => other[3] = 4,
                _ => other[5] = 0,
            }
            assert!(f.simulate(&other).is_none(), "{id}");
            for bad in [0, 101, 255] {
                r[level] = bad;
                assert!(f.simulate(&r).is_none(), "{id}");
            }
        }
    }
}

#[test]
fn gated_receivers_stop_on_bad_status_or_offline_and_keep_charge_flags() {
    for (id, _, f) in family("Two-step 08 03") {
        for (link, flag) in [(0, 0), (1, 0), (1, 1), (1, 2)] {
            let mut calls = Vec::new();
            let d = f
                .execute(|_, q, _, accept| {
                    calls.push(q[1]);
                    let mut r = [0; 17];
                    r[..2].copy_from_slice(&q[..2]);
                    match q[1] {
                        3 => r[5..7].copy_from_slice(&[1, link]),
                        4 => r[5..8].copy_from_slice(&[2, 41, flag]),
                        _ => panic!("{id}"),
                    }
                    let sealed = sealed(r);
                    assert!(accept(&sealed));
                    r[16] = sealed[16] ^ 1;
                    assert!(!accept(&r));
                    assert!(!accept(q));
                    Some(sealed.to_vec())
                })
                .unwrap();
            if link == 0 {
                assert_eq!(calls, [3]);
                assert!(!d.connected && d.percent == -1);
            } else {
                assert_eq!(calls, [3, 4]);
                assert_eq!((d.percent, d.charging), (41, flag != 0));
            }
        }
    }
}

#[test]
fn unsolicited_notifications_and_numbered_frames_keep_byte_boundaries() {
    type Report<'a> = (&'a str, &'a [u8], &'a [u8], usize, u8, bool);
    let cases: &[Report<'_>] = &[
        (
            "Keyboard 4D 01",
            &[77, 1, 3, 0, 4, 9, 0, 1, 15],
            &[77, 1, 3, 2, 4, 9, 0, 1, 1, 64],
            9,
            101,
            true,
        ),
        ("Headset 55 70", &[85, 112], &[85, 112, 64], 2, 0, false),
        (
            "Keyboard AA 55",
            &[0, 170, 85, 204, 51, 14],
            &[170, 85, 204, 51, 253, 64],
            4,
            0,
            false,
        ),
        (
            "Passive AB 47",
            &[],
            &[171, 71, 77, 134, 3, 1, 1, 64],
            6,
            0,
            false,
        ),
        (
            "Passive AB 47",
            &[],
            &[171, 71, 77, 134, 4, 1, 64],
            5,
            0,
            false,
        ),
        (
            "Passive 83 07",
            &[],
            &[131, 7, 227, 16, 193, 1, 0, 1, 64],
            7,
            2,
            false,
        ),
        (
            "Status B3 06",
            &[179, 6],
            &[182, 226, 0, 1, 1, 64],
            3,
            0,
            true,
        ),
        (
            "Feature 09 87",
            &[9, 135, 0, 0, 1, 0, 2],
            &[9, 135, 0, 0, 1, 0, 2, 0, 64, 0],
            6,
            1,
            false,
        ),
        (
            "Status 03 12",
            &[3, 18, 7],
            &[3, 18, 7, 0, 0, 64, 0, 0, 0, 0, 2],
            5,
            0,
            true,
        ),
        (
            "Keyboard 04 1A",
            &[4, 0, 0, 26, 4],
            &[4, 0, 0, 26, 0, 0, 0, 0, 64, 3],
            3,
            25,
            true,
        ),
    ];
    for &(tag, request, reply, slot, bad, charging) in cases {
        for (id, _, f) in family(tag) {
            let mut r = [0; 64];
            r[..reply.len()].copy_from_slice(reply);
            let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((d.percent, d.charging), (64, charging), "{id}");
            assert!(q.starts_with(request));
            if request.is_empty() {
                assert!(q.is_empty() && f.listen && f.steps[0].op == Op::Input);
            }
            assert!(f.simulate(&q).is_none());
            r[slot] = bad;
            assert!(f.simulate(&r).is_none(), "{id}");
        }
    }
    for (_, _, f) in family("Mouse 01 81") {
        for variant in [true, false] {
            let mut r = [0u8; 64];
            r[0] = 1;
            r[3] = 1;
            if variant {
                r[6..8].copy_from_slice(&[21, 25]);
                r[10] = 1;
                r[11] = 42;
            } else {
                r[5] = 3;
                r[6] = 42;
            }
            r[63] = r[..63].iter().fold(161u8, |acc, v| acc.wrapping_sub(*v));
            let (q, d) = f.simulate(&r).unwrap();
            assert!(q.starts_with(&[0, 1, 0, 129, 1]));
            assert_eq!((d.percent, d.charging), (42, true));
            r[63] ^= 1;
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn charge_state_queries_keep_the_transport_identity_and_stop_on_disconnect() {
    for (id, group, f) in family("Feature 05 01") {
        assert_eq!(f.key, format!("hid:{group}"));
        assert_eq!(f.wired, id != group);
        assert!(f.steps[0].send_once);
        for mode in 1..=4 {
            let mut count = 0;
            let d = f
                .execute(|_, q, _, accept| {
                    assert!(q.starts_with(&[5, 1, 22]));
                    count += 1;
                    let r = if count == 1 {
                        vec![5, 17, 22, 1, 0, 0]
                    } else {
                        vec![5, 1, 22, 3, mode, 59]
                    };
                    accept(&r).then_some(r)
                })
                .unwrap();
            assert_eq!(count, 2);
            assert_eq!((d.percent, d.charging), (59, mode % 2 == 0));
        }
        assert!(f.simulate(&[5, 1, 22, 0, 1, 59]).is_none());
    }
    for (tag, link, online, status) in [
        ("Link 0B D0", 208, 1, 129),
        ("Link 04 AA", 170, 255, 160),
        ("Feature 06 12", 19, 1, 18),
        ("Headset EB FE", 9, 1, 3),
    ] {
        for (id, group, f) in family(tag) {
            assert_eq!(f.key, format!("hid:{group}"));
            for connected in [false, true] {
                if f.wired && !connected {
                    continue;
                }
                let mut queries = vec![];
                let d = f.execute(|_, q, _, accept| {
                    let cmd = if tag == "Headset EB FE" { q[15] } else { q[1] };
                    queries.push(cmd);
                    let state = if connected { online } else { 0 };
                    let mut r = vec![0; 64];
                    match tag {
                        "Link 0B D0" => {
                            r[0] = 10;
                            r[1] = cmd;
                            if cmd == link {
                                r[4] = state
                            } else {
                                r[18] = 56
                            }
                        }
                        "Link 04 AA" => {
                            r[0] = 4;
                            r[3] = if cmd == link { 170 } else { 154 };
                            r[8] = if cmd == link { state } else { 56 }
                        }
                        "Feature 06 12" => {
                            r.truncate(16);
                            r[0] = 6;
                            r[1] = cmd;
                            r[8] = match cmd {
                                19 => state,
                                18 => 56,
                                17 => 1,
                                _ => panic!(),
                            }
                        }
                        _ => {
                            r[..17].copy_from_slice(&q[..17]);
                            r[7] -= 1;
                            r[9] = 6;
                            r[17] = if cmd == link { state } else { 56 }
                        }
                    }
                    accept(&r).then_some(r)
                });
                if !connected {
                    assert_eq!(queries, [link], "{id}");
                    assert!(d.is_none_or(|v| !v.connected && v.percent == -1), "{id}");
                } else {
                    assert_eq!(queries[usize::from(!f.wired)], status, "{id}");
                    assert_eq!(d.unwrap_or_else(|| panic!("{id}")).percent, 56);
                }
            }
        }
    }
}

#[test]
fn dock_cable_and_sleep_reports_keep_separate_evidence() {
    for protocol in ["AJ 0B 13", "Status 0B 13"] {
        for (id, group, _) in family(protocol) {
            for f in &engine::BASE.configs.load(id).unwrap().flows {
                assert_eq!(f.key, format!("hid:{group}"));
                assert!(f.matches_layout(1, 0xffa0, 2, [64, f.sizes[1][1], 0]));
                assert!(!f.matches_layout(1, 0xffa0, 2, [128, 128, 0]));
                for (awake, linked) in [(false, false), (true, false), (true, true)] {
                    let mut commands = vec![];
                    let d = f
                        .execute(|_, q, _, accept| {
                            commands.push(q[1]);
                            assert_eq!(q[0], 11);
                            let mut r = [0; 64];
                            r[0] = 10;
                            r[1] = q[1];
                            if q[1] == 20 {
                                r[2] = 3;
                                r[4] = awake as u8;
                            } else {
                                r[2] = 55;
                                r[17] = 1;
                                r[18] = 72;
                                r[20] = linked as u8;
                            }
                            assert!(!accept(q));
                            assert!(accept(&r), "{id}");
                            let mut invalid = r;
                            invalid[3] = 1;
                            assert!(!accept(&invalid));
                            invalid = r;
                            invalid[2] = 0;
                            assert!(!accept(&invalid));
                            Some(r.to_vec())
                        })
                        .unwrap();
                    if f.wired {
                        assert_eq!(commands, [19]);
                        assert_eq!((d.percent, d.charging), (72, true));
                    } else if !linked {
                        assert_eq!(commands.len(), 1 + usize::from(awake));
                        assert!(d.asleep && d.percent == -1 && !d.charging);
                    } else {
                        assert_eq!(commands, [20, 19]);
                        assert_eq!((d.percent, d.charging), (72, protocol == "AJ 0B 13"));
                    }
                }
            }
        }
    }
}

#[test]
fn feature_status_distinguishes_keyboard_mouse_cached_values_and_echo() {
    for (id, _, f) in family("Receiver F7") {
        assert!(f.matches_layout(2, 0xffff, 2, [0, 0, 65]), "{id}");
        assert!(!f.matches_layout(1, 0xffff, 2, [0, 0, 65]));
        assert!(!f.matches_layout(2, 0xffff, 2, [0, 0, 64]));
        assert!(
            f.decode_echo(|q| {
                let mut v = q.to_vec();
                v.resize(65, 0);
                v
            })
            .is_none()
        );
        for slot in 1..=3 {
            let mut r = [0; 65];
            r[7] = slot;
            r[2] = 39;
            r[3] = 75;
            let (q, d) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(q, [0, 247]);
            let offset = if slot == 2 { 3 } else { 2 };
            assert_eq!(d.percent, i32::from(r[offset]));
            let mut attempts = 0;
            let via_sum = f
                .execute(|_, q, _, accept| {
                    attempts += 1;
                    if attempts == 1 {
                        return None;
                    }
                    assert_eq!(q, [0, 247, 0, 0, 0, 0, 0, 0, 8]);
                    accept(&r).then(|| r.to_vec())
                })
                .unwrap();
            assert_eq!(via_sum.percent, d.percent);
            assert_eq!(attempts, 2);
            let mut asleep = r;
            asleep[offset + 2] = 1;
            let (q, d) = f.simulate(&asleep).unwrap();
            assert_eq!(q, [0, 247]);
            assert!(d.asleep && d.percent == -1);
            for (byte, value) in [
                (offset, 0),
                (offset, 101),
                (offset + 2, 2),
                (1, 247),
                (7, 0),
                (7, 4),
                (9, 1),
            ] {
                let mut bad = r;
                bad[byte] = value;
                assert!(f.simulate(&bad).is_none(), "{id}: {byte}");
            }
            assert!(f.simulate(&r[..64]).is_none());
        }
    }
}

#[test]
fn mouse_wireless_and_cable_disagree_about_the_link_byte() {
    for (id, anchor, f) in family("Mouse 0B 13") {
        assert!(f.matches_layout(1, 0xffa0, 2, [64, 64, 0]));
        assert!(!f.matches_layout(1, 0xff02, 2, [17, 17, 0]));
        assert_eq!(f.key, format!("hid:{anchor}"));
        let mut r = [0; 64];
        r[..3].copy_from_slice(&[11, 19, 4]);
        r[18] = 63;
        r[20] = 1;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [11, 19]);
        assert_eq!((d.percent, d.charging), (63, false));
        for (offset, value) in [(2, 0), (3, 255), (18, 0), (18, 101)] {
            let mut bad = r;
            bad[offset] = value;
            assert!(f.simulate(&bad).is_none(), "{id} {offset}");
        }
        r[20] = 0;
        r[17] = 1;
        let (_, d) = f.simulate(&r).unwrap();
        assert_eq!(
            (d.percent, d.charging, d.asleep),
            if f.wired {
                (63, true, false)
            } else {
                (-1, false, true)
            }
        );
    }
}

#[test]
fn headset_framing_keeps_status_charge_and_integrity_separate() {
    for (_, _, f) in family("Headset 12 07") {
        let r = [0, 18, 7, 0, 0, 0, 54];
        for response in [&r[..], &r[1..]] {
            let (q, d) = f.simulate(response).unwrap();
            assert_eq!(q, [0, 18, 7]);
            assert_eq!(d.percent, 54);
        }
        assert!(f.simulate(&[0, 255, 170, 0, 0, 0, 54]).is_none());
        assert!(f.simulate(&[0, 18, 8, 0, 0, 0, 54]).is_none());
    }
    for (_, _, f) in family("Headset CC 12") {
        assert!(f.matches_layout(3, 0xff00, 1, [64, 64, 0]));
        assert!(!f.matches_layout(2, 0xff00, 1, [64, 64, 0]));
        let mut commands = vec![];
        let d = f
            .execute(|_, q, _, accept| {
                commands.push(q.to_vec());
                let mut r = vec![204, 18, q[2], 0, 0, 0, 0, 0];
                if q[2] == 7 {
                    r[6] = 69
                } else {
                    r[5] = 1
                }
                accept(&r).then_some(r)
            })
            .unwrap();
        assert_eq!(commands, [vec![204, 18, 7], vec![204, 18, 8]]);
        assert_eq!((d.percent, d.charging), (69, true));
        assert!(f.simulate(&[204, 18, 7, 0, 0, 255, 170, 0]).is_none());
        assert!(f.simulate(&[204, 18, 7, 1, 0, 0, 65, 0]).is_none());
    }
    for (id, _, f) in family("Headset 02 21") {
        assert!(f.matches_layout(0, 0xff14, 1, [64, 64, 0]));
        assert_eq!(f.steps.len(), 1);
        for domain in [0, 128] {
            for direction in [1, 2] {
                let d = f
                    .decode_echo(|q| {
                        assert_eq!(q.len(), 64);
                        assert_eq!(q[10], 33);
                        let mut r = q.to_vec();
                        r[8] = domain;
                        r[11] = direction;
                        r[12] = 1;
                        r[13] = 78;
                        r[62] = r[1..62].iter().fold(0, |x, y| x ^ y);
                        r
                    })
                    .unwrap_or_else(|| panic!("{id}"));
                assert_eq!(d.percent, 78);
            }
        }
        assert!(
            f.decode_echo(|q| {
                let mut r = q.to_vec();
                r[11] = 1;
                r[12] = 1;
                r[13] = 78;
                r
            })
            .is_none()
        );
    }
}

#[test]
fn keyboard_feature_receivers_use_only_the_declared_mailbox() {
    for (id, _, _) in family("Keyboard Feature 87") {
        let cfg = engine::BASE.configs.load(id).unwrap();
        let mut ids = std::collections::HashSet::new();
        for f in &cfg.flows {
            let report = f.steps[0].request[0];
            assert!(ids.insert(report));
            let binding = f.report_binding().unwrap();
            assert_eq!(binding, ReportBinding::SingleFeature(report));
            let page = f.page.unwrap_or(0xff02);
            assert!(f.matches_layout(0, page, 1, [8, 0, 520]));
            assert!(!f.matches_layout(0, page, 1, [8, 0, 519]));
            assert!(!f.matches_layout(0, 1, 1, [8, 0, 520]));
            assert!(!f.matches_layout(0, page, 1, [0, 0, 520]));
            let mut r = [0; 520];
            r[..7].copy_from_slice(&[report, 135, 0, 0, 1, 0, 2]);
            assert!(f.simulate(&r).is_none(), "{id}");
            r[8] = 76;
            r[9] = 0x10;
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q, &r[..7]);
            assert_eq!((d.percent, d.charging), (76, true));
            r[9] = 1;
            assert!(!f.simulate(&r).unwrap().1.charging);
            r[0] ^= 1;
            assert!(f.simulate(&r).is_none());
            assert!(!ReportIds::check_live(
                None,
                binding,
                &[0x85, r[0], 0xb1, 2]
            ));
            let mut broken = f.clone();
            broken.steps[0].request[0] ^= 1;
            assert!(!broken.valid());
        }
    }
    for (id, _, f) in family("Keyboard 13 4A") {
        let mut r = [0; 20];
        r[..7].copy_from_slice(&[19, 74, 1, 0, 2, 64, 0x10]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(&q[..5], &[19, 74, 1, 0, 0]);
        assert_eq!(q[19], 94);
        assert_eq!((d.percent, d.charging), (64, true), "{id}");
        assert!(f.simulate(&q).is_none());
        r[4] = 0;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn keyboard_framing_and_nearlink_reports_reject_mismatched_devices() {
    for (id, _, f) in family("Keyboard 02 96") {
        let r = [0, 2, 150, 36, 37, 1];
        for response in [&r[1..], &r[..]] {
            let (q, d) = f.simulate(response).unwrap();
            assert_eq!(q, [0, 2, 150, 36]);
            assert_eq!((d.percent, d.charging), (37, true), "{id}");
        }
        assert!(f.simulate(&[2, 150, 35, 37, 1]).is_none());
        assert!(f.simulate(&[2, 150, 36, 0, 1]).is_none());
    }
    for (id, _, f) in family("Keyboard AA 30") {
        let mut response = vec![170, 48, 0, 0, 0, 2, 0, 0, 51, 2];
        let d = f.decode_samples(&[vec![], response.clone()]).unwrap();
        assert_eq!((d.percent, d.charging), (51, true), "{id}");
        assert_eq!(f.steps[0].request, [0, 170, 16, 0, 0, 0, 1]);
        assert_eq!(f.steps[1].request, [0, 170, 48, 0, 0, 0, 2]);
        response[2] = 255;
        assert!(f.decode_samples(&[vec![], response]).is_none());
    }
    for (id, _, _) in family("Mouse 1A") {
        for f in &engine::BASE.configs.load(id).unwrap().flows {
            let mut r = [0; 64];
            r[0] = f.steps[0].request[0];
            r[3] = 26;
            r[8] = 92;
            assert_eq!(f.report_binding(), Some(ReportBinding::Duplex(r[0])));
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q, [r[0], 0, 0, 26]);
            assert_eq!((d.percent, d.charging), (92, false));
            r[0] ^= 1;
            assert!(f.simulate(&r).is_none());
        }
    }
    for protocol in ["Keyboard Output 09 87", "Keyboard 09 66"] {
        for (id, _, _) in family(protocol) {
            for f in &engine::BASE.configs.load(id).unwrap().flows {
                assert_eq!(f.report_binding(), Some(ReportBinding::Duplex(9)));
                if f.stream.is_some() {
                    assert_eq!(f.steps.len(), 5);
                    assert!(f.matches_layout(1, 0xff60, 0x61, [20, 20, 0]));
                    assert!(!f.matches_layout(1, 0xff60, 0x61, [64, 64, 0]));
                    continue;
                }
                assert!(f.matches_layout(1, 0xff60, 0x61, [64, 64, 0]));
                assert!(!f.matches_layout(1, 0xff60, 0x61, [20, 20, 0]));
                assert!(!f.matches_layout(1, 0xff02, 2, [8, 0, 520]));
                let mut r = [0; 64];
                r[..9].copy_from_slice(&[9, 135, 0, 0, 1, 0, 2, 82, 16]);
                for (_, _, feature) in family("Keyboard 09 87") {
                    assert!(!feature.matches_layout(1, 0xff60, 0x61, [64, 64, 0]));
                    assert!(feature.simulate(&r).is_none());
                }
                assert!(f.simulate(&[9, 135, 0, 0, 1, 0, 2, 0, 82, 16]).is_none());
                let (q, d) = f.simulate(&r).unwrap();
                assert_eq!((d.percent, d.charging), (82, true));
                assert_eq!(q.iter().copied().fold(0u8, u8::wrapping_add), 255);
                assert!(f.simulate(&q).is_none());
                r[7] = 101;
                assert!(f.simulate(&r).is_none());
            }
        }
    }
}

#[test]
fn passive_gamepads_only_use_their_own_input_reports() {
    for tag in ["SInput status", "Joy-Con status", "Luna level"] {
        for (id, _, f) in family(tag) {
            assert!(f.listen && f.steps.len() == 1 && f.steps[0].op == Op::Input);
            let mut r = [0u8; 64];
            match tag {
                "SInput status" => {
                    r[..3].copy_from_slice(&[1, 2, 63]);
                    let (q, d) = f.simulate(&r).unwrap();
                    assert!(q.is_empty() && d.charging && d.percent == 63);
                    r[1] = 4;
                    assert!(!f.simulate(&r).unwrap().1.charging);
                    r[2] = 255;
                    assert!(f.simulate(&r).is_none(), "{id}");
                    r[1] = 3;
                    let d = f.simulate(&r).unwrap().1;
                    assert!(d.full && d.percent == 100);
                    r[1] = 1;
                    r[2] = 80;
                    assert!(f.simulate(&r).is_none());
                }
                "Joy-Con status" => {
                    r[0] = 0x30;
                    r[2] = 0x50;
                    let (_, d) = f.simulate(&r).unwrap();
                    assert!(d.percent == 50 && d.charging);
                    r[2] = 0xa0;
                    assert!(f.simulate(&r).is_none());
                }
                _ => {
                    assert_eq!(f.bluetooth, Some(true));
                    r[0] = 4;
                    for (raw, want) in [(128, 50), (190, 75), (255, 100)] {
                        r[1] = raw;
                        assert_eq!(f.simulate(&r[..2]).unwrap().1.percent, want);
                    }
                }
            }
            r[0] = 2;
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn gamepad_commands_reject_idle_receivers_and_short_replies() {
    for (tag, cmd) in [("Gamepad 0F F2", 0xf2), ("Gamepad 0F 0B", 11)] {
        for (id, anchor, f) in family(tag) {
            assert_eq!(f.key, format!("hid:{anchor}"));
            assert!(f.matches_layout(1, 0xfff0, 0x40, [64, 64, 0]));
            assert!(!f.matches_layout(1, 1, 5, [64, 64, 0]));
            let mut r = [0; 64];
            r[0] = 0x12;
            assert!(f.simulate(&r).is_none(), "{id}");
            r[1] = 128;
            r[35] = 1;
            r[36] = 58;
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q, [15, cmd]);
            assert!(d.charging && d.percent == 58);
            assert!(f.simulate(&r[..36]).is_none());
            r[36] = 101;
            assert!(f.simulate(&r).is_none());
        }
    }
    for (_, _, f) in family("Shield battery and power") {
        assert_eq!(f.steps[0].request, [4, 7]);
        assert_eq!(f.steps[1].request, [4, 58]);
        let mut r = vec![0; 33];
        r[..3].copy_from_slice(&[3, 7, 0]);
        r[14] = 62;
        let mut ch = vec![0; 33];
        ch[..6].copy_from_slice(&[3, 58, 0, 1, 2, 2]);
        let d = f.decode_samples(&[r.clone(), ch.clone()]).unwrap();
        assert!(d.charging && d.percent == 62);
        assert!(f.simulate(&ch).is_none());
        assert_eq!(f.decode_samples(&[r]).unwrap().percent, 62);
    }
}

#[test]
fn only_valid_passive_keyboard_reports_supply_power() {
    for (_, _, f) in family("Usage beacon 0A") {
        assert!(f.listen && f.steps[0].op == Op::Input);
        for r in [
            [10, 0, 0, 0, 0, 0, 0],
            [10, 0xe9, 0, 0, 0, 0, 0],
            [10, 0xe9, 0, 55, 3, 0, 0],
            [10, 0, 3, 0, 0, 0, 0],
            [10, 0, 0, 0, 0, 0xe5, 3],
        ] {
            assert!(f.simulate(&r).is_none());
        }
        for pos in [1, 3, 5] {
            let mut r = [10, 0, 0, 0, 0, 0, 0];
            r[pos] = 55;
            r[pos + 1] = 3;
            assert_eq!(f.simulate(&r).unwrap().1.percent, 55);
            r[pos] += 128;
            assert!(f.simulate(&r).unwrap().1.charging);
            r[pos] = 228;
            assert!(f.simulate(&r).unwrap().1.full);
        }
    }
    for (_, _, f) in family("Keyboard BD") {
        assert!(f.listen && f.steps[0].op == Op::Input);
        let mut r = [0xbd, 1, 0, 0, 0, 0, 0, 2, 67];
        let (q, d) = f.simulate(&r).unwrap();
        assert!(q.is_empty() && d.charging && d.percent == 67);
        r[7] = 0;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn pair_only_compatible_keyboard_transactions() {
    for (id, _, _) in family("Keyboard session 04 1A") {
        let cfg = engine::BASE.configs.load(id).unwrap();
        for f in &cfg.flows {
            assert!(f.cleanup && f.adaptive);
            assert_eq!(
                f.steps.iter().map(|s| s.request[3]).collect::<Vec<_>>(),
                [1, 26, 2]
            );
            let mut samples = [vec![], vec![4, 0, 0, 26, 0, 0, 0, 0, 54, 1], vec![]];
            let d = f.decode_samples(&samples).unwrap();
            assert!(d.charging && d.percent == 54);
            samples[1][3] = 1;
            assert!(f.decode_samples(&samples).is_none());
        }
    }
    for (_, _, f) in family("Keyboard AA 55 link") {
        let mut r = [0, 170, 85, 204, 51, 14, 69, 1, 0];
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, &r[..6]);
        assert!(!d.charging && d.percent == 69);
        r[7] = 0;
        assert!(f.simulate(&r).is_none());
        r[7] = 1;
        r[8] = 1;
        assert!(f.simulate(&r[1..]).unwrap().1.charging);
    }
    for (_, _, f) in family("Keyboard simple AA 30") {
        let r = [0, 170, 48, 0, 0, 0, 0, 0, 85, 64, 1];
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 170, 48, 0, 0, 24]);
        assert!(d.charging && d.percent == 64);
        assert!(f.simulate(&r[..10]).is_none());
    }
    for (id, _, _) in family("T9 Feature 87") {
        for f in &engine::BASE.configs.load(id).unwrap().flows {
            assert!(!f.matches_layout(1, 0xff00, 2, [8, 0, 520]));
            let rid = f.descriptor.unwrap()[0] as u8;
            let mut r = [rid, 135, 0, 0, 1, 0, 2, 0, 69, 16];
            let (q, d) = f.simulate(&r).unwrap();
            assert_eq!(q[..7], r[..7]);
            assert!(d.charging && d.percent == 69);
            r[9] = 0x80;
            assert!(f.simulate(&r).is_none());
            r[9] = 0;
            r[0] = 7;
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn mouse_status_paths_reject_echoes_unpaired_receivers_and_invalid_levels() {
    for (id, _, f) in family("Mouse 02 11") {
        let (q, d) = f.simulate(&[2, 3, 55, 0]).unwrap();
        assert_eq!(q, [2, 17, if f.wired { 1 } else { 2 }]);
        assert_eq!(d.percent, 55, "{id}");
        for r in [[2, 3, 0, 0], [2, 3, 101, 0], [2, 2, 0, 0], [2, 17, 1, 0]] {
            assert!(f.simulate(&r).is_none());
        }
        let ch = f.simulate(&[2, 2, 1, 0]);
        if f.wired {
            let d = ch.unwrap().1;
            assert!(d.charging && d.percent < 0);
        } else {
            assert!(ch.is_none());
        }
    }
    for (_, _, f) in family("Mouse 03 40") {
        assert!(f.listen && f.stable_input);
        let model = f.steps[0].accept[1][2] as u8;
        let d = f.simulate(&[3, model, 64, 1, 7]).unwrap().1;
        assert_eq!(d.percent, if model == 0x85 { 70 } else { 7 });
        assert!(f.simulate(&[3, 0, 64, 1, 7]).is_none());
        assert!(f.simulate(&[3, model, 64, 1, 200]).is_none());
    }
    for (_, _, f) in family("Mouse 00 10") {
        let mut r = [0; 16];
        r[1] = 16;
        r[13] = 1;
        r[14] = 68;
        r[15] = 1;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 16]);
        assert!(d.charging && d.percent == 68);
        r[15] = 0;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Mouse feature 09 0C") {
        let mut r = [9, 12, 9, 1, 1, 0, 1, 0, 75];
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, r[..8]);
        assert_eq!(d.percent, 75);
        r[2] = 7;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn receiver_and_cable_do_not_share_incompatible_requests() {
    for (_, _, f) in family("Keyboard 5 percent") {
        let cmd = if f.wired { 146 } else { 210 };
        let (q, d) = f.simulate(&[0, cmd, 20]).unwrap();
        assert_eq!(q, [0, cmd]);
        assert_eq!(d.percent, 95);
        assert!(f.simulate(&[cmd, 0x8d]).unwrap().1.charging);
        assert!(f.simulate(&[cmd, 0x95]).unwrap().1.full);
        assert!(f.simulate(&[cmd, 0]).is_none());
        assert!(f.simulate(&[cmd, 22]).is_none());
        assert!(f.simulate(&[cmd ^ 0x40, 16]).is_none());
    }
    for (_, _, f) in family("Audio 06 12") {
        let (q, d) = f.simulate(&[6, 18, 0, 65]).unwrap();
        assert_eq!(q, [6, 18]);
        assert_eq!(d.percent, 65);
        assert!(!f.simulate(&[6, 18, 1, 255]).unwrap().1.connected);
        assert!(f.simulate(&[6, 18, 0, 102]).is_none());
    }
    for (_, _, f) in family("Scyrox 08 04") {
        let mut r = sealed([8, 4, 0, 0, 0, 2, 95, 0, 15, 240, 0, 0, 0, 0, 0, 0, 0]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q[16], 73);
        assert_eq!(d.percent, 95);
        r[6] = 96;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Split feature 08 04") {
        assert_eq!(f.steps[0].send_on, Some([0xff02, 2, 1, 17, 17]));
        let mut r = sealed([9, 4, 0, 0, 0, 2, 95, 1, 15, 240, 0, 0, 0, 0, 0, 0, 0]);
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q[0], 8);
        assert!(d.charging && d.percent == 95);
        r[0] = 8;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Wireless property slot") {
        assert_eq!(f.steps[1].request, [0, 2, 8, 2, 15]);
        let reply = [
            vec![2, 0, 0, 0],
            vec![0xab, 2, 0, 0],
            vec![0; 4],
            vec![1, 0, 0, 0],
        ];
        let d = f.decode_samples(&reply).unwrap();
        assert!(d.percent == 68 && d.charging);
        assert!(f.bus.is_some());
        assert!(!f.matches_layout(1, 0xff42, 2, [65, 65, 0]));
    }
}

#[test]
fn audio_sessions_check_the_command_before_accepting_its_payload() {
    for (_, _, f) in family("Audio PA") {
        let mut r = vec![0; 16];
        r[0] = 2;
        r[12..].copy_from_slice(&[33, 1, 1, 61]);
        let mut ch = r.clone();
        ch[12] = 42;
        ch[15] = 1;
        let d = f.decode_samples(&[r.clone(), ch.clone()]).unwrap();
        assert!(d.charging && d.percent == 61);
        assert!(f.simulate(&ch).is_none());
        r[15] = 255;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Audio 02 60") {
        let d = f
            .decode_echo(|q| {
                let mut r = vec![0; 64];
                r[0] = 2;
                r[2] = q[2];
                r[8..14].copy_from_slice(&[
                    128,
                    128,
                    q[10],
                    1,
                    1,
                    if q[10] == 33 { 77 } else { 1 },
                ]);
                r[62] = r[1..62].iter().fold(0, |sum, x| sum ^ x);
                r
            })
            .unwrap();
        assert!(d.charging && d.percent == 77);
        assert!(f.matches_layout(5, 0xff14, 1, [64, 64, 9]));
        assert!(!f.matches_layout(5, 0xff14, 1, [64, 64, 0]));
    }
    for tag in ["SGSI read", "GSI read"] {
        for (_, _, f) in family(tag) {
            let ask = &f.steps[1].request;
            if tag == "SGSI read" {
                assert_eq!(&f.steps[0].request[23..], b"SInf");
                assert_eq!(&ask[23..], b"SGSI");
            } else {
                assert_eq!(&ask[14..], b"GSI");
            }
            let d = f.decode_samples(&[vec![], vec![67, 1]]).unwrap();
            assert_eq!(d.percent, 67);
            assert_eq!(d.charging, tag == "SGSI read");
            assert!(f.decode_samples(&[vec![], vec![255]]).is_none());
        }
    }
}

#[test]
fn command_sequence_and_checksums_reject_stale_power_replies() {
    for (id, _, f) in family("Keyboard QHW 0904") {
        let mut calls = 0;
        for state in [0, 1] {
            let d = f
                .execute(|_, q, _, accept| {
                    calls += 1;
                    assert!(!accept(q));
                    assert_eq!(&q[..7], &[77, 1, 3, 0, 4, 9, 0]);
                    assert_ne!(q[7], 0);
                    assert_eq!(q[8], q[2..8].iter().fold(0, |s, b| s ^ b));
                    let mut r = vec![77, 1, 3, 2, 4, 9, 0, q[7], state, 67, 0];
                    assert!(!accept(&r));
                    r[10] = r[2..10].iter().fold(0, |s, b| s ^ b);
                    r[7] ^= 1;
                    r[10] ^= 1;
                    assert!(!accept(&r));
                    r[7] ^= 1;
                    r[10] ^= 1;
                    assert!(accept(&r), "{id}");
                    Some(r)
                })
                .unwrap();
            assert_eq!((d.percent, d.charging), (67, state == 1));
        }
        assert_eq!(calls, 2);
    }
}

#[test]
fn read_only_status_frames_keep_channel_and_link_information() {
    for (id, anchor, f) in family("Mouse GET_INFO 10") {
        assert_eq!(f.key, format!("hid:{anchor}"));
        assert_eq!(f.wired, id != anchor);
        assert!(f.matches_layout(2, 1, 0, [33, 33, 0]));
        assert!(!f.matches_layout(2, 1, 2, [33, 33, 0]));
        let mut r = [0; 33];
        r[1] = 16;
        r[14] = 67;
        assert!(f.simulate(&r).is_none());
        r[15] = 1;
        let (q, b) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(q, [0, 16]);
        assert_eq!((b.percent, b.charging), (67, false));
        r[13] = 1;
        assert!(f.simulate(&r[1..]).unwrap().1.charging);
        r[14] = 255;
        assert!(f.simulate(&r).is_none());
        assert!(f.simulate(&[192, 0, 61, 0, 0, 0]).is_none());
        assert_eq!(f.simulate(&[192, 1, 61, 0, 0, 0]).unwrap().1.percent, 61);
    }
    for (id, _, f) in family("Status 04 1A") {
        let mut r = [0; 64];
        r[0] = 4;
        r[3] = 26;
        r[8] = 43;
        r[9] = 1;
        let (q, b) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(q, [4, 32, 0, 26, 6]);
        assert!(b.charging && b.percent == 43);
        r[7] = 254;
        assert!(f.simulate(&r).is_none());
        r[7] = 0;
        r[8] = 0;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Feature 11 F9") {
        let mut r = [255; 65];
        r[..2].copy_from_slice(&[17, 249]);
        assert!(f.simulate(&r).is_none());
        r[11] = 255 - 86;
        r[12] = 254;
        let (q, b) = f.simulate(&r).unwrap();
        assert_eq!(q, [17, 249]);
        assert!(b.charging && b.percent == 86);
        r[1] = 248;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn headset_dongles_ignore_a_heartbeat_or_the_wrong_subcommand() {
    for (id, _, _) in family("Status 55 65 V9") {
        for f in &engine::BASE.configs.load(id).unwrap().flows {
            let mut r = vec![85, 101, 72, 3];
            if f.sizes[1][1] == 65 {
                r.insert(0, 0)
            }
            let (q, b) = f.simulate(&r).unwrap_or_else(|| panic!("{id}"));
            assert!(b.charging && b.percent == 72);
            assert_eq!(q[0], r[0]);
            assert!(f.simulate(&[85, 101, 74, 26]).is_none());
            assert!(f.simulate(&[85, 101, 0, 4]).is_none());
            let (_, b) = f.simulate(&[85, 101, 100, 4]).unwrap();
            assert!(b.full && b.percent == 100);
        }
    }
    for (_, _, f) in family("VoIP 24 01") {
        assert!(!f.matches_layout(1, 0xff07, 0x222, [8, 0, 60]));
        assert!(f.matches_layout(1, 0xff07, 0x222, [8, 0, 61]));
        assert!(f.simulate(&[39, 1, 1, 0, 0, 0, 0, 66]).is_none());
        let (q, b) = f.simulate(&[39, 1, 0, 0, 0, 0, 0, 66]).unwrap();
        assert_eq!(q, [36, 1]);
        assert_eq!(b.percent, 66);
    }
}

#[test]
fn keyboard_block_reads_never_reuse_bytes_beyond_their_checksums() {
    for (id, _, _) in family("Keyboard GLW 05") {
        for f in &engine::BASE.configs.load(id).unwrap().flows {
            let mut r = [0; 64];
            r[0] = 170;
            r[1] = 5;
            r[4] = f.steps[0].request[5];
            r[5] = *f.steps[0].request.get(6).unwrap_or(&0);
            r[40] = 63;
            assert!(f.simulate(&r).is_none(), "{id}");
            r[3] = r[4..].iter().copied().fold(0, u8::wrapping_add);
            assert_eq!(
                f.simulate(&r).unwrap_or_else(|| panic!("{id}")).1.percent,
                63
            );
            r[40] ^= 1;
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn descriptor_variants_reach_the_right_route_even_when_layouts_are_identical() {
    for protocol in [
        "T9 Feature 87",
        "Keyboard Feature 87",
        "Receiver F7 mouse",
        "Mouse 1A",
    ] {
        for (id, _, _) in family(protocol) {
            let c = engine::BASE.configs.load(id).unwrap();
            for expected in &c.flows {
                let Some([rid, _, _]) = expected.descriptor else {
                    continue;
                };
                let mut raw = vec![];
                if rid != 0 {
                    raw.extend([0x85, rid as u8]);
                }
                if expected.steps[0].op == Op::Feature {
                    raw.extend([0xb1, 2])
                } else {
                    raw.extend([0x81, 2, 0x91, 2])
                }
                let ids = ReportIds::parse(&raw).unwrap();
                let same = |v: &&Flow| {
                    v.page == expected.page
                        && v.usages == expected.usages
                        && v.sizes == expected.sizes
                };
                let first = c.flows.iter().find(same).unwrap();
                let chosen = std::iter::once(first)
                    .chain(alternatives(&c.flows, first))
                    .filter(same)
                    .filter(|v| ids.contains(v.report_binding().unwrap()))
                    .collect::<Vec<_>>();
                assert_eq!(chosen, [expected], "{id} report {rid}");
            }
        }
    }
}

#[test]
fn status_uses_the_address_and_fields_for_each_transport() {
    for (id, _, f) in family("Mouse BA status") {
        let (q, d) = f.simulate(&[0xba, 1, 2, 43]).unwrap();
        assert_eq!(q, [0xba, if f.wired { 255 } else { 165 }, 170]);
        assert!(d.charging && d.percent == 43);
        let (_, d) = f.simulate(&[0xbb, 0, 0, 0, 0, 1, 67]).unwrap();
        assert!(!d.charging && d.percent == 67);
        for r in [
            &[0xba, 1, 1, 0][..],
            &[0xba, 1, 3, 89],
            &[0xba, 1, 1, 101],
            &[0xbb, 0, 0, 0, 0, 1],
            &[0xbb, 0, 0, 0, 0, 1, 255],
        ] {
            assert!(f.simulate(r).is_none(), "{id}");
        }
        if id == "24AE:4400" {
            assert_eq!(f.key, "rapoo:1200");
            assert!(!f.matches_layout(1, 0xff00, 2, [33, 33, 0]));
            let c = engine::BASE.configs.load(id).unwrap();
            for len in [32, 33] {
                assert_eq!(
                    c.flows
                        .iter()
                        .filter(|f| f.matches_layout(1, 0xff00, 14, [len, len, 0]))
                        .count(),
                    1
                );
            }
        }
    }
    for (id, _, f) in family("Keyboard AA LT") {
        assert_eq!(f.require_name.as_deref(), Some("LT95V2-USB"));
        assert!(f.matches_layout(2, 0xff60, 97, [65, 65, 0]));
        assert!(!f.matches_layout(2, 0xff60, 97, [33, 33, 0]));
        let mut r = [0; 65];
        r[1..3].copy_from_slice(&[85, 16]);
        r[26] = 48;
        r[27] = 1;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 0xaa, 16, 48, 0, 0, 0, 1], "{id}");
        assert!(d.charging && d.percent == 48);
        r[1] = 170;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Status input 04") {
        assert!(f.listen && f.steps[0].op == Op::Input);
        let (q, d) = f.simulate(&[4, 1, 1, 2, 80, 0]).unwrap();
        assert!(q.is_empty() && !d.charging && d.percent == 80);
        assert!(f.simulate(&[4, 1, 1, 2, 41, 1]).unwrap().1.charging);
        assert!(f.simulate(&[4, 1, 1, 2, 100, 2]).unwrap().1.full);
        for r in [
            [4, 0, 1, 2, 80, 0],
            [4, 1, 0, 2, 80, 0],
            [4, 1, 1, 2, 0, 0],
            [4, 1, 1, 2, 90, 3],
        ] {
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn mouse_slot_never_reports_the_keyboard_level_or_a_feature_echo() {
    for (id, _, _) in family("Receiver F7 mouse") {
        let c = engine::BASE.configs.load(id).unwrap();
        for f in &c.flows {
            let report = f.descriptor.unwrap()[0] as u8;
            let mut r = [0; 65];
            r[..8].copy_from_slice(&[report, 1, 95, 43, 0, 0, 1, 3]);
            let (q, b) = f.simulate(&r).unwrap();
            assert_eq!(q, [report, 247, 0, 0, 0, 0, 0, 0, 8]);
            assert_eq!(b.percent, 43);
            r[7] = 1;
            assert!(f.simulate(&r).is_none());
            r[7] = 2;
            r[5] = 1;
            assert!(f.simulate(&r).is_none());
            r[5] = 0;
            r[1] = 247;
            assert!(f.simulate(&r).is_none());
            r[1] = 1;
            r[0] = 3 - report;
            assert!(f.simulate(&r).is_none());
        }
    }
}

#[test]
fn exact_products_keep_the_existing_family_channels() {
    let old = engine::BASE.configs.load("3434:*").unwrap();
    let exact = engine::BASE.configs.load("3434:0233").unwrap();
    assert!(!old.endpoints.is_empty());
    assert!(exact.endpoints.starts_with(&old.endpoints));
    assert!(
        exact
            .endpoints
            .last()
            .unwrap()
            .matches(2, (12, 1), (7, 0, 0))
    );
    let c = engine::BASE.configs.load("5253:1140").unwrap();
    let fallback = alternatives(&c.flows, &c.flows[0]).next().unwrap();
    let mut r = [255; 65];
    r[..4].copy_from_slice(&[18, 249, 172, 173]);
    r[11] = 255 - 67;
    assert_eq!(fallback.simulate(&r).unwrap().1.percent, 67);
    assert!(c.flows[0].simulate(&r).is_none());
}

#[test]
fn headset_voltage_uses_the_reported_power_state_and_ignores_stale_frames() {
    for (id, _, f) in family("Headset FF 12") {
        let mut r = [0; 64];
        r[..5].copy_from_slice(&[255, 27, 5, 254, 18]);
        r[8] = 1;
        r[9] = 3;
        r[10] = 5;
        r[11..13].copy_from_slice(&3744u16.to_le_bytes());
        let (q, b) = f.simulate(&r).unwrap();
        assert_eq!(q, [255, 8, 0, 253, 4, 18, 241, 3, 82, 1]);
        assert_eq!(b.millivolts, 3744, "{id}");
        assert_eq!(
            (b.charging, b.percent),
            if f.wired { (true, 25) } else { (false, 50) }
        );
        r[9] = 10;
        r[10] = 1;
        r[11..13].copy_from_slice(&3870u16.to_le_bytes());
        let b = f.simulate(&r).unwrap().1;
        assert_eq!((b.charging, b.percent, b.millivolts), (true, 25, 3870));
        for (at, value) in [(1, 1), (1, 0), (3, 253), (8, 0), (12, 0), (12, 255)] {
            let mut stale = r;
            stale[at] = value;
            assert!(f.simulate(&stale).is_none());
        }
    }
    for (_, _, f) in family("Headset FF 0C") {
        let mut r = [0; 64];
        r[..5].copy_from_slice(&[255, 18, 5, 254, 12]);
        r[9] = 3;
        r[11..13].copy_from_slice(&3904u16.to_le_bytes());
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [255, 7, 0, 253, 4, 12, 241, 2, 1]);
        assert_eq!((d.percent, d.millivolts, d.charging), (75, 3904, false));
        r[9] = 5;
        assert!(f.simulate(&r).unwrap().1.charging);
        r[9] = 10;
        assert!(f.simulate(&r).is_none());
        r[9] = 3;
        r[12] = 0;
        assert!(f.simulate(&r).is_none());
    }
}

#[test]
fn vendor_replies_do_not_use_a_sibling_channel_or_an_unlinked_level() {
    for (_, _, f) in family("Mouse 05 ADC") {
        let (q, d) = f.simulate(&[5, 0, 250, 72, 192, 3, 1]).unwrap();
        assert_eq!(q, [5, 36, 250, 72]);
        assert_eq!((d.percent, d.millivolts, d.charging), (70, 3960, true));
        assert!(f.simulate(&[5, 0, 250, 72, 0, 0, 0]).is_none());
        assert!(f.simulate(&[5, 0, 251, 72, 192, 3, 1]).is_none());
    }
    for (_, _, f) in family("Mouse wired 03 08") {
        let (q, d) = f.simulate(&[3, 8, 20, 67, 1]).unwrap();
        assert_eq!(q, [3, 8, 250, 20]);
        assert!(f.wired && d.percent == 67 && d.charging);
        assert!(f.simulate(&[3, 8, 250, 20, 1]).is_none());
    }
    for (_, _, f) in family("Feature push 82") {
        let mut r = [0; 11];
        r[1] = 130;
        r[9] = 0x80 | 73;
        r[10] = 1;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 130]);
        assert!(d.percent == 73 && d.charging);
        r[10] = 0;
        assert!(f.simulate(&r).is_none());
        r[10] = 1;
        r[9] = 255;
        assert!(f.simulate(&r).is_none());
    }
    for (id, _, _) in family("Keyboard device info 55") {
        let c = engine::BASE.configs.load(id).unwrap();
        for f in &c.flows {
            let mut r = vec![0; 33];
            r[..3].copy_from_slice(&[85, 16, 24]);
            r[25] = 66;
            r[26] = 1;
            let d = f
                .decode_samples(&[r.clone(), vec![85, 16, 24, 24, 0]])
                .unwrap();
            assert_eq!((d.percent, d.charging), (66, true));
            r[3] = 24;
            assert!(f.decode_samples(&[r]).is_none());
            if f.steps.len() == 2 {
                assert_eq!(&f.steps[0].leave[..8], &[0, 170, 16, 8, 48, 0, 0, 1])
            }
        }
    }
    for (_, _, f) in family("Headset 50 41") {
        let mut a = vec![0; 64];
        a[13..17].copy_from_slice(&[33, 1, 2, 71]);
        let mut b = a.clone();
        b[13] = 42;
        b[16] = 1;
        let d = f.decode_samples(&[a, b.clone()]).unwrap();
        assert!(d.percent == 71 && d.charging);
        assert!(f.decode_samples(&[b]).is_none());
        assert_eq!(f.steps[0].enter.last(), Some(&1));
        assert_eq!(f.steps[0].leave.last(), Some(&0));
    }
    for (_, _, f) in family("Audio stream D6 0C") {
        let r = [5, 93, 5, 0, 214, 12, 0, 0, 59];
        assert_eq!(f.simulate(&r).unwrap().1.percent, 59);
        let mut ack = r;
        ack[1] = 91;
        assert!(f.simulate(&ack).is_none());
    }
}

#[test]
fn headset_link_query_precedes_charging_and_level() {
    for (id, _, f) in family("Headset BB link") {
        assert!(f.matches_layout(4, 0xff43, 514, [64, 31, 0]));
        assert!(!f.matches_layout(4, 0xff43, 513, [64, 31, 0]));
        for disconnected in [true, false] {
            let mut commands = vec![];
            let d = f
                .execute(|_, q, _, accept| {
                    commands.push(q[2]);
                    let r = vec![
                        33,
                        187,
                        q[2],
                        match q[2] {
                            3 => disconnected as u8,
                            12 => 1,
                            11 => 49,
                            _ => panic!("unexpected command {id}"),
                        },
                    ];
                    accept(&r).then_some(r)
                })
                .unwrap();
            if disconnected {
                assert_eq!(commands, [3]);
                assert!(!d.connected && d.percent < 0);
            } else {
                assert_eq!(commands, [3, 12, 11]);
                assert!(d.connected && d.percent == 49 && d.charging);
            }
        }
        assert!(f.decode_echo(|q| q.to_vec()).is_none());
    }
    for (_, _, f) in family("Headset AA 20") {
        let (q, d) = f.simulate(&[170, 1, 0, 127, 1]).unwrap();
        assert_eq!(q, [0, 32]);
        assert!(d.charging && d.percent == 50);
        for a in [[85, 1, 0, 127, 1], [170, 0, 0, 127, 1], [170, 1, 0, 0, 1]] {
            assert!(f.simulate(&a).is_none());
        }
    }
}

#[test]
fn alternate_cable_routes_keep_their_receiver_identity() {
    for (_, key, f) in family("Keyboard MX 1A") {
        let (q, d) = f.simulate(&[4, 32, 0, 26, 6, 0, 0, 0, 89, 2]).unwrap();
        assert_eq!(q, [4, 32, 0, 26, 6]);
        assert_eq!(f.key, engine::BASE.configs.load(key).unwrap().flows[0].key);
        assert!(d.charging && d.percent == 89);
        assert!(f.simulate(&[4, 32, 0, 255, 6, 0, 0, 0, 89, 2]).is_none());
    }
    for (_, key, f) in family("Mouse MD 12 07") {
        let mut r = [0; 65];
        r[1..3].copy_from_slice(&[18, 7]);
        r[5] = 48;
        r[10] = 1;
        let (q, d) = f.simulate(&r).unwrap();
        assert_eq!(q, [0, 18, 7]);
        assert_eq!(f.key, engine::BASE.configs.load(key).unwrap().flows[0].key);
        assert!(d.charging && d.percent == 48);
        r[5] = 0;
        assert!(f.simulate(&r).is_none());
    }
    for (_, _, f) in family("Controller B0 12") {
        let (q, d) = f.simulate(&[176, 18, 4, 0, 0, 63, 0, 0, 0, 0, 1]).unwrap();
        assert!(f.matches_layout(4, 0xff03, 1, [64, 64, 0]));
        assert!(!f.matches_layout(3, 0xff03, 1, [64, 64, 0]));
        assert_eq!(q, [176, 18, 4]);
        assert!(d.charging && d.percent == 63);
        assert!(f.simulate(&[176, 18, 4, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }
}

#[test]
fn properties_distinguish_slot_cable_refusal_and_spurious_full() {
    for route in [
        "HID property slot 1",
        "HID property direct",
        "HID property direct v2",
    ] {
        let direct = route != "HID property slot 1";
        let large = route.ends_with("v2");
        let slot = u8::from(!direct);
        let off = if large { 5 } else { 3 };
        let reply = |value: u16| {
            let mut frame = vec![0; 64];
            frame[0] = slot;
            frame[off - 2] = 2;
            frame[off..off + 2].copy_from_slice(&value.to_le_bytes());
            frame
        };
        for (id, _, f) in family(route) {
            assert!(f.matches_layout(2, 0xff42, 1, [65, 65, 0]));
            assert!(!f.matches_layout(2, 0xff42, 2, [65, 65, 0]));
            assert!(!f.matches_layout(2, 0xff42, 1, [65, 513, 0]));
            assert_eq!(f.matches_layout(2, 0xff42, 1, [1025, 1025, 0]), large);
            let aa = id == "1B1C:1B94";
            assert_eq!(f.steps.len(), if aa { 1 } else { 2 });
            let command = if large {
                vec![0, 0, 1, 0, 2, 15]
            } else {
                vec![0, slot + 8, 2, 15]
            };
            assert_eq!(f.steps[0].request, command);
            let d = f.decode_samples(&[reply(673), reply(1)]).unwrap();
            assert_eq!(d.percent, 67, "{id}");
            assert_eq!(d.charging, !aa);
            let d = f.decode_samples(&[reply(740), reply(3)]).unwrap();
            assert!(!d.full && !d.charging && d.percent == 74);
            for v in [0, 1, 3, 1001, 65535] {
                assert!(f.simulate(&reply(v)).is_none(), "{id}, {v}");
            }
            let mut refused = reply(780);
            refused[off - 1] = 5;
            assert!(f.simulate(&refused).is_none());
            let mut wrong = reply(420);
            wrong[0] ^= 1;
            assert!(f.simulate(&wrong).is_none());
            let low = f.decode_samples(&[reply(1000), reply(1)]);
            assert_eq!(low.is_none(), direct && !large, "{id}");
            let d = f.decode_samples(&[reply(1000), reply(3)]).unwrap();
            assert_eq!(d.percent, 100);
            assert_eq!(d.full, !aa);
            if !large {
                let mut alternate = reply(431);
                alternate[0] |= 8;
                alternate.insert(0, 0);
                assert_eq!(f.simulate(&alternate).unwrap().1.percent, 43);
            } else {
                let d = f
                    .decode_samples(&[vec![0, 0, 0, 2, 0, 232, 3, 0], vec![0, 0, 0, 2, 0, 1, 0, 0]])
                    .unwrap();
                assert!(d.charging && !d.full && d.percent == 100);
            }
        }
    }
}

#[test]
fn submitted_collections_keep_distinct_outcomes_even_with_the_same_id() {
    use super::super::{RequestInterface, request_match};
    let mut outcomes = std::collections::BTreeMap::<_, std::collections::BTreeSet<_>>::new();
    for row in include_str!("../../docs/audits/device-coverage-20261229/request-layouts.tsv")
        .lines()
        .skip(1)
    {
        let parts: Vec<_> = row.split('\t').collect();
        let [id, issue, expected, raw] = parts[..] else {
            panic!("invalid layout fixture")
        };
        let (vid, pid) = super::super::models::pair(id).unwrap();
        let tuples: Vec<(i32, u16, u16, u16, u16, u16)> = serde_json::from_str(raw).unwrap();
        let mut layouts = tuples
            .into_iter()
            .map(|(iface, page, usage, i, o, f)| RequestInterface {
                iface,
                page,
                usage,
                sizes: (i, o, f),
            })
            .collect::<Vec<_>>();
        for _ in 0..2 {
            let (actual, _) = request_match(vid, pid, &layouts);
            assert_eq!(actual, expected, "{id} request #{issue}");
            outcomes.entry(id).or_default().insert(actual);
            layouts.reverse();
        }
    }
    let shared = &outcomes["248A:5B4A"];
    assert!(shared.contains("layout-match") && shared.contains("layout-mismatch"));
}
