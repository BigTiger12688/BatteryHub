//! Synthetic host/device observations only. The lab owns no USB binding and
//! does not load a driver, change a draft, persist a trace or submit a rule.
use super::observed::Report;
use super::*;

pub(in crate::assist) struct CycleLab {
    seed: [u8; 24],
    pid: u16,
    dynamic: bool,
    session: bool,
}

impl Task {
    pub(in crate::assist) fn cycle_lab(&mut self, args: &Value) -> Result<Value> {
        let session = self.draft.notes.trim() == "/sessionLab" || args["mode"] == "session";
        let dynamic =
            !session && (self.draft.notes.trim() == "/dynamicLab" || args["mode"] == "dynamic");
        if self.cycle_lab.as_ref().is_some_and(|lab| {
            (lab.session != session || lab.dynamic != dynamic) && args.get("profile").is_none()
        }) {
            self.cycle_lab = None;
        }
        if self.cycle_lab.is_none() {
            if args.get("profile").is_some() {
                return Err("请先获取模拟样本。".into());
            }
            let mut seed = [0; 24];
            getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
            // Exclude the task's real product even on development hardware.
            let pid = if self.draft.target["pid"] == 0xabcd {
                0xabce
            } else {
                0xabcd
            };
            self.cycle_lab = Some(CycleLab {
                seed,
                pid,
                dynamic,
                session,
            });
        }
        let lab = self.cycle_lab.as_ref().unwrap();
        match args.get("profile") {
            None => Ok(lab.challenge()),
            Some(profile) => lab.score(profile),
        }
    }
}

impl CycleLab {
    fn target(&self) -> Value {
        let s = &self.seed;
        json!({"vid":4660,"pid":self.pid,"reports":[{
            "vid":4660,"pid":self.pid,"usagePage":65296,"usage":5,"type":"input",
            "reportId":1+s[0]%90,"length":12,"outputIds":[101+s[1]%60],"outputLength":4,
            "featureIds":[171+s[2]%60],"featureLength":if self.session {6}else{4}
        }]})
    }

    fn trace(&self, seq: usize, (level, bars, a, b): (u8, u8, bool, bool), rounds: usize) -> Value {
        let s = &self.seed;
        if self.session {
            return self.session_trace(seq, (level, bars, a, b), rounds == 1);
        }
        if self.dynamic {
            return self.dynamic_trace(seq, (level, bars, a, b), rounds);
        }
        let mut order = [0usize, 1, 2];
        order.swap(0, (s[3] % 3) as usize);
        order.swap(1, 1 + (s[4] % 2) as usize);
        let mut events = vec![];
        for round in 0..rounds {
            for (i, role) in order.into_iter().enumerate() {
                let ms = round * 2500 + i * 90;
                let feature = role == usize::from(s[5] % 3);
                let kind = if feature { "feature" } else { "output" };
                let id = if feature {
                    171 + s[2] % 60
                } else {
                    101 + s[1] % 60
                };
                let command = [id, s[6], s[7].wrapping_add(role as u8), s[8 + role]];
                let mut reply = [0xee; 12];
                reply[0] = 1 + s[0] % 90;
                reply[1] = s[11].wrapping_add(role as u8);
                let at = 2 + usize::from(s[12 + role] % 9);
                reply[at] = match role {
                    0 => level,
                    1 => bars,
                    _ => {
                        let i = s[15] % 8;
                        let j = (i + 1 + s[16] % 7) % 8;
                        (u8::from(a ^ (s[17] & 1 != 0)) << i)
                            | (u8::from(b ^ (s[17] & 2 != 0)) << j)
                    }
                };
                // An unrelated moving byte and two commands sharing a report ID.
                reply[11] = s[18]
                    .wrapping_add((round * 6 + i * 2) as u8)
                    .wrapping_add(seq as u8);
                let hex = |data: &[u8]| {
                    data.iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                events.push(json!({"ms":ms,"incoming":false,"kind":kind,"hex":hex(&command)}));
                // Unsolicited telemetry shares the final response ID and length.
                // It trails the real reply in training and leads it in grading.
                let interference = |at: usize| {
                    let mut noise = [0x55; 12];
                    noise[0] = reply[0];
                    noise[1] = s[11].wrapping_add(3);
                    noise[11] = reply[11].wrapping_add(1);
                    json!({"ms":at,"incoming":true,"kind":"input","hex":hex(&noise)})
                };
                if i == 2 && rounds == 1 {
                    events.push(interference(ms + 5));
                }
                events.push(json!({"ms":ms+10+s[19+role] as usize%45,"incoming":true,"kind":"input","hex":hex(&reply)}));
                if i == 2 && round == 1 {
                    events.push(interference(ms + 65));
                }
            }
        }
        let label = format!(
            "p1={level}% p2={bars}/5 p1.charge={} p2.charge={}",
            u8::from(a),
            u8::from(b)
        );
        json!({"seq":seq,"events":events,"label":label})
    }

    // Independent wire generator. It does not use the driver's rendering,
    // checksum, fragment assembly or matching functions.
    fn dynamic_trace(
        &self,
        seq: usize,
        (level, bars, a, b): (u8, u8, bool, bool),
        rounds: usize,
    ) -> Value {
        let s = &self.seed;
        let id = 1 + s[0] % 90;
        let mut events = vec![];
        let mut push = |ms: usize, kind: &str, bytes: &[u8]| {
            let hex = bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            events.push(json!({"ms":ms,"incoming":kind=="input","kind":kind,"hex":hex}));
        };
        for round in 0..rounds {
            let ms = round * 2200;
            let nonce = s[6].wrapping_add(((seq * 2 + round) as u8).wrapping_mul(53));
            let mut ack = [0xdd; 12];
            ack[0] = id;
            ack[1] = s[7];
            ack[2 + s[8] as usize % 10] = nonce;
            push(ms, "output", &[101 + s[1] % 60, s[3], s[4], 0]);
            push(ms + 12, "input", &ack);
            let op = 1 + s[5] % 124;
            let sum = op.wrapping_add(nonce);
            let check = if s[9] & 1 == 0 {
                sum
            } else {
                sum.wrapping_neg()
            };
            push(ms + 36, "feature", &[171 + s[2] % 60, op, nonce, check]);
            let mut head = [0xee; 12];
            let mut tail = [0xaa; 12];
            for (k, part) in [&mut head, &mut tail].into_iter().enumerate() {
                part[0] = id;
                part[1] = s[10].wrapping_add(k as u8);
                part[2] = nonce;
            }
            let word = u16::from(level) * 100;
            let [first, second] = if s[11] & 1 == 0 {
                word.to_le_bytes()
            } else {
                word.to_be_bytes()
            };
            head[11] = first;
            tail[3] = second;
            head[3 + s[12] as usize % 8] = bars;
            let x = s[13] % 8;
            let y = (x + 1 + s[14] % 7) % 8;
            tail[4 + s[15] as usize % 8] =
                (u8::from(a ^ (s[16] & 1 != 0)) << x) | (u8::from(b ^ (s[16] & 2 != 0)) << y);
            // Stale data has a valid prefix but the previous poll's echo.
            if rounds == 1 || round == 1 {
                let mut old = head;
                old[2] = nonce.wrapping_sub(53);
                old[11] ^= 255;
                push(ms + 43, "input", &old);
            }
            if (round + seq + s[17] as usize) % 2 == 1 {
                std::mem::swap(&mut head, &mut tail)
            }
            push(ms + 52, "input", &head);
            push(ms + 64, "input", &tail);
        }
        let label = format!(
            "p1={level}% p2={bars}/5 p1.charge={} p2.charge={}",
            u8::from(a),
            u8::from(b)
        );
        json!({"seq":seq,"events":events,"label":label})
    }

    fn challenge(&self) -> Value {
        let controls = [
            (71, 4, false, false),
            (71, 4, true, false),
            (42, 4, true, false),
            (42, 2, true, false),
            (42, 2, true, true),
        ];
        let traces = controls
            .into_iter()
            .enumerate()
            .map(|(i, c)| self.trace(i + 1, c, 2))
            .collect::<Vec<_>>();
        let analysis = crate::assist::usb_analysis::analyze(&traces);
        // Compact synthetic tuples use original event indices. Never import
        // values from a live task or forward USB objects through this path.
        let samples = traces
            .iter()
            .map(|t| {
                let rows = t["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|event| {
                        let octets = event["hex"]
                            .as_str()
                            .unwrap()
                            .split_ascii_whitespace()
                            .map(|s| u8::from_str_radix(s, 16).unwrap())
                            .collect::<Vec<_>>();
                        json!([event["ms"], event["kind"], event["incoming"], octets])
                    })
                    .collect::<Vec<_>>();
                json!({"seq":t["seq"],"label":t["label"],"rows":rows})
            })
            .collect::<Vec<_>>();
        json!({"synthetic":true,"hardwareRead":false,"descriptor":self.target(),
            "mode":if self.session {"session"} else if self.dynamic {"dynamic"} else {"fixed"},
            "instructions":"Synthetic only. rows = [ms,kind,incoming,decimal octets including ID]. Infer a profile with kind other and parts p1 then p2. Match their original units and independent charging states. Submit only to cycleLab with profile. Do not call propose, test or live tools.",
            "samples":samples,"analysis":analysis})
    }

    fn score(&self, p: &Value) -> Result<Value> {
        let p = custom::command("validate", json!({"profile":p}))?;
        let src = &p["source"];
        if !fits(&self.target(), src)
            || p["kind"] != "other"
            || !src["batteries"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v[0]["name"] == "p1" && v[1]["name"] == "p2")
        {
            return Err("设备部件与本次比对不一致".into());
        }
        let controls = [
            (0, 1, true, true),
            (100, 0, false, true),
            (12 + self.seed[22] % 75, 5, true, false),
            (31, 1 + self.seed[23] % 4, false, false),
        ];
        let cases = controls.len();
        let hidden = controls
            .into_iter()
            .enumerate()
            .map(|(i, c)| self.trace(20 + i, c, 1))
            .collect::<Vec<_>>();
        if self.session {
            let mut matched = 0;
            let mut complete = 0;
            let mut failures = std::collections::BTreeMap::new();
            for t in &hidden {
                let mut r = Report::default();
                r.usb(&p, std::slice::from_ref(t))?;
                let result = r.finish("synthetic");
                for (key, v) in result["incompleteReasons"].as_object().unwrap() {
                    *failures.entry(key.clone()).or_insert(0) += v.as_u64().unwrap();
                }
                let rows = result["results"].as_array().unwrap();
                complete += rows.len();
                if rows.len() == 4
                    && rows.iter().enumerate().all(|(i, row)| {
                        row["resumed"] == (i != 0)
                            && row["checks"]["matched"] == 4
                            && row["checks"]["conflicts"] == json!([])
                    })
                {
                    matched += 1;
                }
            }
            let q = &src["reports"][1]["query"];
            let shape = q["sequence"].is_object()
                && q["branch"].is_object()
                && q["stream"].is_object()
                && q["parameters"].is_array();
            return Ok(
                json!({"synthetic":true,"hardwareRead":false,"cases":cases,"matched":matched,"complete":complete,
                "passed":shape && matched==cases && failures.is_empty(),"incompleteReasons":failures}),
            );
        }
        let mut report = Report::default();
        report.usb(&p, &hidden)?;
        let result = report.finish("synthetic");
        let matched = result["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| {
                row["decoded"] == true
                    && row["checks"]["matched"] == 4
                    && row["checks"]["conflicts"] == json!([])
            })
            .count();
        let expected = if self.dynamic { 2 } else { 3 };
        let shape = !self.dynamic
            || (src["query"]["initialize"] == true
                && src["reports"][0]["query"]["join"] == true
                && src["reports"][0]["query"]["parameters"].is_array());
        Ok(
            json!({"synthetic":true,"hardwareRead":false,"cases":cases,"matched":matched,
            "passed":shape && matched==cases && result["queriesPerCycle"]==expected && result["incomplete"]==0,
            "complete":result["total"],"incompleteReasons":result["incompleteReasons"]}),
        )
    }
}

impl CycleLab {
    // The synthetic endpoint generates wire bytes independently of request()
    // and Fragments. Each trace is a separate connection.
    fn session_trace(
        &self,
        seq: usize,
        (level, bars, a, b): (u8, u8, bool, bool),
        hidden: bool,
    ) -> Value {
        let s = &self.seed;
        let id = 1 + s[0] % 90;
        let out = 101 + s[1] % 60;
        let feature = 171 + s[2] % 60;
        let token = s[3].wrapping_add((seq as u8).wrapping_mul(37));
        let mut events = vec![];
        let mut emit = |ms: usize, kind: &str, bytes: &[u8]| {
            let hex = bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            events.push(json!({"ms":ms,"incoming":kind=="input","kind":kind,"hex":hex}));
        };
        let mut ack = [0x5a; 12];
        ack[0] = id;
        ack[1] = s[4];
        ack[2 + s[5] as usize % 10] = token;
        emit(0, "output", &[out, s[6], 0, 0]);
        emit(12, "input", &ack);
        let base = s[7] & 1;
        for round in 0..4 {
            let ms = round * 3000 + 42;
            let choice = (round + seq + usize::from(s[8])).is_multiple_of(2);
            let serial = 254u8.wrapping_add(round as u8);
            emit(ms, "output", &[out, s[6].wrapping_add(1), 0, 0]);
            let mut status = [0x88; 12];
            status[0] = id;
            status[1] = s[4].wrapping_add(1);
            status[2 + s[9] as usize % 10] = u8::from(choice) << (s[10] % 8);
            emit(ms + 8, "input", &status);
            let op = s[11].wrapping_add(u8::from(choice));
            let sum = op
                .wrapping_add(token)
                .wrapping_add(serial)
                .wrapping_add(s[16]);
            let mut cmd = [feature, op, token, serial, s[16], sum];
            if s[17] & 1 == 1 {
                cmd.swap(1, 4);
            }
            if s[12] & 1 == 1 {
                cmd.swap(2, 3)
            }
            emit(ms + 20, "feature", &cmd);
            let mut payload = vec![level, bars, u8::from(a), u8::from(b)];
            payload.rotate_left(s[13] as usize % 4);
            // Vary both logical size and transfer size. HID padding must
            // never become part of the battery value.
            if (round + seq).is_multiple_of(2) {
                payload.push(0xfe)
            }
            let count = 1 + (seq + round + s[14] as usize) % 4;
            let make = |index: usize| {
                let mut reply = [0xcc; 12];
                reply[..4].copy_from_slice(&[id, s[4].wrapping_add(2), serial, token]);
                reply[4] = index as u8 + base;
                reply[5] = if s[15] & 1 == 0 {
                    count as u8
                } else {
                    u8::from(index + 1 == count) << 7
                };
                let start = index * payload.len() / count;
                let end = (index + 1) * payload.len() / count;
                reply[6] = (end - start) as u8;
                reply[7..7 + end - start].copy_from_slice(&payload[start..end]);
                reply
            };
            if hidden || round > 0 {
                let mut stale = make(0);
                stale[2] = serial.wrapping_sub(1);
                stale[7] ^= 255;
                emit(ms + 28, "input", &stale);
            }
            for n in 0..count {
                let index = if (round + usize::from(hidden)).is_multiple_of(2) {
                    n
                } else {
                    count - n - 1
                };
                emit(ms + 34 + n * 6, "input", &make(index));
            }
        }
        let label = format!(
            "p1={level}% p2={bars}/5 p1.charge={} p2.charge={}",
            u8::from(a),
            u8::from(b)
        );
        json!({"seq":seq,"events":events,"label":label})
    }
}
