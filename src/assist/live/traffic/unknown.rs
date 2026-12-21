//! Synthetic transport boundary. No open device, built-in driver, HID writes
//! or saved draft. The client sees the public inspect result, never the seed.
use super::*;
use crate::assist::dispatch_tool;

fn device() -> (Task, impl Fn(&mut Task, u8, bool, bool)) {
    let mut r = [0u8; 10];
    getrandom::fill(&mut r).unwrap();
    let length = usize::from(r[0] % 19) + 10;
    let id = r[1].max(1);
    let cmd = r[2].max(1);
    let offset = 2 + usize::from(r[3]) % (length - 4);
    let flag = if offset == 2 { 3 } else { 2 };
    let mask = 1u8 << (r[4] % 8);
    let inverted = r[5] & 1 != 0;
    let target = json!({"vid":4660,"pid":43981,"name":"Unlisted","reports":[
        {"vid":4660,"pid":43981,"usagePage":65297,"usage":6,"type":"input","length":length,"reportId":id,
         "outputIds":[cmd],"outputLength":4}
    ]});
    let mut task = Task::new(Draft {
        target,
        ..Default::default()
    })
    .unwrap();
    task.live = Some(Live {
        binding: custom::CaptureBinding::offline_fixture(),
        selected: vec![0],
        captures: vec![],
        usb: Some(Usb::default()),
        device_tools: false,
    });
    (task, move |task, pct, charging, broken| {
        let usb = task.live.as_mut().unwrap().usb.as_mut().unwrap();
        let token = usb.start().unwrap();
        let mut events = vec![];
        for j in 0..3 {
            let mut bytes = vec![0; length];
            bytes[0] = id;
            bytes[1] = r[6];
            bytes[offset] = if broken { pct + 1 } else { pct };
            bytes[flag] = if charging ^ inverted { mask } else { 0 };
            bytes[length - 1] = r[7].wrapping_add(j);
            let hex = bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            events.push(
                json!({"ms":u32::from(j)*800,"incoming":false,"kind":"output",
                "hex":format!("{cmd:02X} {:02X} {:02X} 00",r[8],r[9])}),
            );
            events.push(json!({"ms":u32::from(j)*800+15,"incoming":true,"kind":"input","hex":hex}));
        }
        let note = format!("p1={pct}% p1.charge={}", u8::from(charging));
        usb.finish(&token, &note, Ok(events)).unwrap();
    })
}

fn infer(public: &Value) -> Value {
    assert!(public["ruleExample"].is_null());
    let usb = &public["live"]["usb"];
    let group = &usb["analysis"]["groups"][0];
    let field = |label: &str| {
        let field = group["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == label)
            .unwrap();
        assert_eq!(field["matches"], 1);
        &field["positions"][0]
    };
    let level = field("p1");
    let flag = field("p1.charge");
    let wire = |i: usize| {
        usb["traces"][0]["events"][i]["hex"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect::<Vec<_>>()
    };
    let mut src = public["reports"][0].clone();
    src.as_object_mut()
        .unwrap()
        .retain(|k, _| !k.starts_with("output"));
    src["query"] = json!({"type":"output","bytes":wire(0)});
    src["prefix"] = json!([wire(1)[1]]);
    src["batteries"] = json!([{"name":"Pack","offset":level["offset"],"mask":level["mask"],"min":0,
        "max":level["max"],"charge":flag}]);
    json!({"name":"Unlisted","kind":"other","intervalSec":30,"source":src})
}

#[test]
fn local_observations_are_private_until_exact_desktop_handoff() {
    {
        let (mut task, capture) = device();
        capture(&mut task, 74, false, false);
        task.local_usb = task.live.take();
        assert!(task.observation(false).is_none());
        assert!(task.authorize_sink().is_err());
        assert!(!task.has_usb());
        for view in [
            task.inspect(),
            task.view(),
            dispatch_tool(&mut task, "status", json!({})).unwrap(),
        ] {
            assert!(view.get("live").is_none() && view.get("localUsb").is_none());
        }
        let display = task.desktop_view();
        let usb = &display["localUsb"]["usb"];
        assert_eq!(usb["observations"], 1);
        assert_eq!(usb["analysis"]["latest"]["status"], "paired");
        let mut grant = json!({"confirm":true,"recipient":"client","reports":[0],"usb":true,"shareLocal":true,"sequences":[]});
        assert!(task.grant_capture(&grant).is_err());
        grant["sequences"] = json!([1]);
        let old = task.id.clone();
        grant["reports"] = json!([1]);
        assert!(task.grant_capture(&grant).is_err());
        grant["reports"] = json!([0]);
        grant["recipient"] = json!("builtin");
        assert!(task.grant_capture(&grant).is_err());
        grant["recipient"] = json!("client");
        task.grant_capture(&grant).unwrap();
        assert_ne!(old, task.id);
        assert!(task.authorize_sink().is_ok());
        assert_eq!(&task.inspect()["live"]["usb"], usb);
        task.revoke_capture().unwrap();
        assert!(task.local_usb.is_none() && task.live.is_none());
    }
}

#[test]
fn infer_from_session_only_then_check_fresh_controls_and_negative_control() {
    for _ in 0..12 {
        let (mut task, capture) = device();
        capture(&mut task, 74, false, false);
        capture(&mut task, 74, true, false);
        capture(&mut task, 58, true, false);
        let public = dispatch_tool(&mut task, "inspect", json!({})).unwrap();
        let profile = infer(&public);
        let profile = dispatch_tool(&mut task, "validate", json!({"profile":profile})).unwrap();
        let args = json!({"profile":profile,"observed":"usb"});
        capture(&mut task, 0, false, false);
        let result = dispatch_tool(&mut task, "replay", args.clone()).unwrap();
        assert_eq!(result["total"], 12);
        assert_eq!(result["desktopControls"][0]["distinctLevels"], 3);
        assert_eq!(result["rowsWithMatches"], 12);
        assert_eq!(result["rowsWithConflicts"], 0);
        assert_eq!(result["rowsUnchecked"], 0);
        assert_eq!(result["results"][7]["percent"], 0);
        task.propose(&json!({"profile":profile,"evidence":"Synthetic controls only"}))
            .unwrap();
        let file = dispatch_tool(&mut task, "exportProfile", json!({})).unwrap();
        assert_eq!(
            custom::command("validate", json!({"json":file["json"]})).unwrap(),
            profile
        );
        let pending = dispatch_tool(&mut task, "test", json!({})).unwrap();
        assert_eq!(pending["requiresConfirmation"], true);
        assert!(task.test.is_null());
        assert!(task.client_trial().unwrap().is_none());
        task.live.as_mut().unwrap().device_tools = true;
        for _ in 0..30 {
            let trial = task.client_trial().unwrap().unwrap();
            assert!(task.allows_query(&trial));
            assert!(!task.confirmed(&trial));
        }
        task.live
            .as_mut()
            .unwrap()
            .usb
            .as_mut()
            .unwrap()
            .traces
            .clear();
        assert!(task.client_trial().is_err());
        capture(&mut task, 82, true, true);
        let changed = dispatch_tool(&mut task, "replay", args.clone()).unwrap();
        assert_eq!(changed["rowsWithConflicts"], 3);
        task.live = None;
        assert!(dispatch_tool(&mut task, "replay", args).is_err());
    }
}

#[test]
fn passive_replay_orders_reports_and_never_borrows_missing_or_ungranted_slots() {
    let (mut task, _) = device();
    let a = json!({"type":"input","vid":4660,"pid":43981,"usagePage":65297,"usage":6,"reportId":9,"length":4});
    let b = json!({"type":"feature","reportId":12,"length":3});
    let mut src = a.clone();
    src["reports"] = json!([b]);
    src["batteries"] = json!([{"name":"Aux","offset":1,"min":0,"max":100,"mask":255,"charge":{"report":1,"offset":1,"mask":4}}]);
    let mut descriptor = a.clone();
    for k in ["type", "reportId", "length"] {
        descriptor[k] = b[k].clone()
    }
    task.draft.target["reports"] = json!([descriptor, a]);
    let args = json!({"observed":"capture","profile":{"kind":"other","name":"Aux","intervalSec":30,"source":src}});
    assert!(dispatch_tool(&mut task, "replay", args.clone()).is_err());
    let live = task.live.as_mut().unwrap();
    live.selected = vec![0, 1];
    let rows = &mut live.captures;
    rows.push(json!({"seq":1,"source":"read","reports":[0,1],"hex":["0C 04 01","09 1E 00 00"],"label":"30% charge=1"}));
    rows.push(json!({"seq":2,"source":"read","reports":[0],"hex":["0C 04 01"]}));
    rows.push(json!({"seq":3,"source":"read","reports":[1],"hex":["09 23 00 00"]}));
    rows.push(json!({"seq":4,"source":"read","reports":[1,0],"hex":["09 25 00 00","0C 00 01"],"label":"AI · 37%"}));
    let v = dispatch_tool(&mut task, "replay", args).unwrap();
    assert_eq!(v["total"], 2);
    assert_eq!(v["incomplete"], 2);
    assert_eq!(v["results"][0]["checks"]["matched"], 2);
    assert_eq!(v["desktopControls"][0]["distinctLevels"], 1);
    assert_eq!(v["results"][1]["percent"], 37);
    assert!(task.test.is_null());
}

use crate::assist::cycle_client::solve_lab;

#[test]
fn unlisted_interleaved_feature_and_output_roundtrip() {
    for _ in 0..24 {
        let (mut t, _) = device();
        let lab = dispatch_tool(&mut t, "cycleLab", json!({})).unwrap();
        let profile = solve_lab(&lab);
        let score = dispatch_tool(&mut t, "cycleLab", json!({"profile":profile})).unwrap();
        assert_eq!(score["passed"], true, "{score}");
        assert_eq!(score["hardwareRead"], false);
        assert!(t.draft.profile.is_null() && t.test.is_null());
        assert!(t.validated(&json!({"profile":profile})).is_err());
        let mut inverted = profile.clone();
        let flag = &mut inverted["source"]["batteries"][0]["charge"]["inverted"];
        *flag = json!(!flag.as_bool().unwrap());
        let score = dispatch_tool(&mut t, "cycleLab", json!({"profile":inverted})).unwrap();
        assert_eq!(score["complete"], 4);
        assert_eq!(score["matched"], 0);
        assert_eq!(score["passed"], false);
        let mut wrong = profile.clone();
        wrong["source"]["reports"].as_array_mut().unwrap().reverse();
        let result = dispatch_tool(&mut t, "cycleLab", json!({"profile":wrong})).unwrap();
        assert_eq!(result["passed"], false);
        assert_eq!(result["incompleteReasons"]["interrupted"], 4);
        // Route the public synthetic observations through actual grant-bound
        // replay and proposal checks. Neither path can transmit a command.
        t.draft.target = lab["descriptor"].clone();
        let records = recordings(&lab);
        let usb = t.live.as_mut().unwrap().usb.as_mut().unwrap();
        usb.used = records.len() as u64;
        usb.traces = records;
        let result = dispatch_tool(
            &mut t,
            "replay",
            json!({"observed":"usb","profile":profile}),
        )
        .unwrap();
        assert_eq!(result["total"], 10);
        assert_eq!(result["queriesPerCycle"], 3);
        assert_eq!(result["rowsWithConflicts"], 0);
        assert_eq!(result["rowsUnchecked"], 0);
        assert_eq!(result["results"][0]["requests"], json!([0, 2, 4]));
        assert_eq!(t.check_usb_proposal(&wrong).unwrap_err(), CYCLES);
        t.propose(&json!({"profile":profile,"evidence":"Synthetic controls only"}))
            .unwrap();
        let pending = dispatch_tool(&mut t, "test", json!({})).unwrap();
        assert_eq!(pending["requiresConfirmation"], true);
        assert!(t.test.is_null());
    }
}

fn recordings(lab: &Value) -> Vec<Value> {
    let mut records = vec![];
    for trace in lab["samples"].as_array().unwrap() {
        let events = trace["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let hex = row[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| format!("{:02X}", v.as_u64().unwrap()))
                    .collect::<Vec<_>>()
                    .join(" ");
                json!({"ms":row[0],"kind":row[1],"incoming":row[2],"hex":hex})
            })
            .collect::<Vec<_>>();
        records.push(json!({"events":events,"seq":trace["seq"],"label":trace["label"]}));
    }
    records
}

#[test]
fn unknown_handshake_and_fragmented_replies_require_live_evidence() {
    for _ in 0..24 {
        let (mut t, _) = device();
        let lab = dispatch_tool(&mut t, "cycleLab", json!({"mode":"dynamic"})).unwrap();
        assert_eq!(lab["hardwareRead"], false);
        let profile = crate::assist::cycle_client::solve_dynamic(&lab);
        let score = dispatch_tool(&mut t, "cycleLab", json!({"profile":profile})).unwrap();
        assert_eq!(score["passed"], true, "{score}");
        assert!(t.draft.profile.is_null() && t.test.is_null());
        let mut wrong = profile.clone();
        for slot in wrong["source"]["reports"].as_array_mut().unwrap() {
            slot["query"].as_object_mut().unwrap().remove("parameters");
            slot["query"].as_object_mut().unwrap().remove("checksum");
        }
        let score = dispatch_tool(&mut t, "cycleLab", json!({"profile":wrong})).unwrap();
        assert_eq!(score["passed"], false);
        t.draft.target = lab["descriptor"].clone();
        let records = recordings(&lab);
        let set = |t: &mut Task, rows: Vec<Value>| {
            let usb = t.live.as_mut().unwrap().usb.as_mut().unwrap();
            usb.used = rows.len() as u64;
            usb.traces = rows;
        };
        set(&mut t, vec![records[0].clone(); 3]);
        assert_eq!(t.check_usb_proposal(&profile).unwrap_err(), CHAIN);
        set(&mut t, records.clone());
        let args = json!({"observed":"usb","profile":profile});
        let replay = dispatch_tool(&mut t, "replay", args.clone()).unwrap();
        assert_eq!(replay["total"], 10);
        assert_eq!(replay["rowsWithConflicts"], 0);
        assert_eq!(replay["rowsWithMatches"], 10);
        t.propose(&json!({"profile":profile,"evidence":"offline simulation"}))
            .unwrap();
        assert_eq!(
            dispatch_tool(&mut t, "test", json!({})).unwrap()["requiresConfirmation"],
            true
        );
        let mut broken = records;
        for trace in &mut broken {
            for event in trace["events"].as_array_mut().unwrap() {
                if event["kind"] == "feature" {
                    let hex = event["hex"].as_str().unwrap();
                    let check = u8::from_str_radix(&hex[9..], 16).unwrap() ^ 1;
                    event["hex"] = json!(format!("{}{:02X}", &hex[..9], check));
                }
            }
        }
        set(&mut t, broken);
        let replay = dispatch_tool(&mut t, "replay", args).unwrap();
        assert_eq!(replay["incompleteReasons"]["parameterMismatch"], 10);
        assert_eq!(t.check_usb_proposal(&profile).unwrap_err(), CHAIN);
    }
}

#[test]
fn unknown_session_requires_intact_evidence_for_resume_and_both_branches() {
    for _ in 0..24 {
        let (mut t, _) = device();
        let lab = dispatch_tool(&mut t, "cycleLab", json!({"mode":"session"})).unwrap();
        let p = crate::assist::cycle_client::solve_session(&lab);
        let score = dispatch_tool(&mut t, "cycleLab", json!({"profile":p})).unwrap();
        assert_eq!(score["passed"], true, "{score}");
        assert_eq!(score["complete"], 16);
        assert!(t.draft.profile.is_null() && t.test.is_null());
        let mut wrong = p.clone();
        let b = &mut wrong["source"]["reports"][1]["query"]["branch"];
        b["equals"] = json!(b["equals"].as_u64().unwrap() ^ b["mask"].as_u64().unwrap());
        assert_eq!(
            dispatch_tool(&mut t, "cycleLab", json!({"profile":wrong})).unwrap()["passed"],
            false
        );
        t.draft.target = lab["descriptor"].clone();
        let mut records = recordings(&lab);
        let set = |t: &mut Task, r: Vec<Value>| {
            let usb = t.live.as_mut().unwrap().usb.as_mut().unwrap();
            usb.used = r.len() as u64;
            usb.traces = r;
        };
        set(&mut t, records.clone());
        let args = json!({"observed":"usb","profile":p});
        let replay = dispatch_tool(&mut t, "replay", args.clone()).unwrap();
        assert_eq!(replay["total"], 20);
        assert_eq!(replay["rowsWithMatches"], 20);
        assert_eq!(replay["rowsWithConflicts"], 0);
        t.check_usb_proposal(&p).unwrap();
        assert!(t.check_usb_proposal(&wrong).is_err());
        // Break the first reply train, then ensure later rounds cannot
        // borrow the ACK from this incomplete session.
        for record in &mut records {
            record["events"].as_array_mut().unwrap().remove(5);
        }
        set(&mut t, records);
        assert!(t.check_usb_proposal(&p).is_err());
        let bad = dispatch_tool(&mut t, "replay", args).unwrap();
        assert_eq!(bad["total"], 0);
    }
}

#[test]
fn snapshot_rotation_does_not_end_authorization_or_reuse_sequence_numbers() {
    let (mut task, _) = device();
    let r = &task.draft.target["reports"][0];
    let mut frame = vec![0; r["length"].as_u64().unwrap() as usize];
    frame[0] = r["reportId"].as_u64().unwrap() as u8;
    let live = task.live.as_mut().unwrap();
    for _ in 0..300 {
        live.append(
            &task.draft.target,
            &[0],
            std::slice::from_ref(&frame),
            "",
            "read",
        )
        .unwrap();
    }
    assert_eq!(live.captures.len(), SNAPSHOT_HISTORY);
    assert_eq!(live.captures.last().unwrap()["seq"], 300);
    assert!(live.requested(&json!({})).is_ok());
}
