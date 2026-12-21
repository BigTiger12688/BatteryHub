//! Synthetic host/device observations only. The lab owns no USB binding and
//! does not load a driver, change a draft, persist a trace or submit a rule.
use super::observed::Report;
use super::*;

pub(in crate::assist) struct CycleLab {
    seed: [u8; 24],
    pid: u16,
}

impl Task {
    pub(in crate::assist) fn cycle_lab(&mut self, args: &Value) -> Result<Value> {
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
            self.cycle_lab = Some(CycleLab { seed, pid });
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
            "featureIds":[171+s[2]%60],"featureLength":4
        }]})
    }

    fn trace(&self, seq: usize, (level, bars, a, b): (u8, u8, bool, bool), rounds: usize) -> Value {
        let s = &self.seed;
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
        Ok(
            json!({"synthetic":true,"hardwareRead":false,"cases":cases,"matched":matched,
            "passed":matched==cases && result["queriesPerCycle"]==3 && result["incomplete"]==0,
            "complete":result["total"],"incompleteReasons":result["incompleteReasons"]}),
        )
    }
}
