//! Separately authorized, read-only observation of battery utility traffic.
//! The session mutex must remain available for UI updates and revocation.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const NO_USB: &str = "请先在桌面授权抓取厂商通信。";
const BUSY: &str = "正在抓取厂商通信，请稍后重试。";
const CANCEL: &str = "USB 采集已取消。";
const BAD_ARGS: &str = "USB 采集参数无效。";
const SERIES: &str = "递增序号查询需在同一轮中连续抓到三组匹配的请求和回显。";
const PROOF: &str = "请先抓到至少两次相同查询及对应回包，再提交厂商查询。";
const WINDOWS: u8 = 6;

#[derive(Default)]
pub(super) struct Usb {
    used: u8,
    traces: Vec<Value>,
    progress: Option<Arc<custom::UsbProgress>>,
    error: Option<String>,
    running: Option<Arc<AtomicBool>>,
}
impl Drop for Usb {
    fn drop(&mut self) {
        if let Some(stop) = self.running.take() {
            stop.store(true, Ordering::Release)
        }
    }
}

impl Usb {
    pub(super) fn view(&self) -> Value {
        json!({"remaining":WINDOWS-self.used,"running":self.running.is_some(),"traces":self.traces,
            "progress":self.progress.as_ref().map(|p|p.view()),"error":self.error,
            "analysis":crate::assist::usb_analysis::analyze(&self.traces)})
    }

    fn start(&mut self) -> Result<Arc<AtomicBool>> {
        if self.running.is_some() {
            return Err(BUSY.into());
        }
        if self.used >= WINDOWS {
            return Err("本次 USB 采集次数已用完。".into());
        }
        self.used += 1;
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        Ok(stop)
    }

    fn finish(
        &mut self,
        stop: &Arc<AtomicBool>,
        note: &str,
        events: Result<Vec<Value>>,
    ) -> Result<Value> {
        if !self.running.as_ref().is_some_and(|s| Arc::ptr_eq(s, stop)) {
            return Err(CANCEL.into());
        }
        self.running = None;
        stop.store(true, Ordering::Release);
        self.progress = None;
        self.error = events.as_ref().err().cloned();
        let events = events?;
        let row = json!({"seq":self.used,"label":note,"events":events});
        self.traces.push(row.clone());
        Ok(
            json!({"hardwareRead":true,"usb":{"remaining":WINDOWS-self.used,"running":false,"analysis":crate::assist::usb_analysis::analyze(std::slice::from_ref(&row)),"traces":[row]}}),
        )
    }

    // A temporal match is necessary, never sufficient proof of a command's
    // meaning. Keep the existing desktop review of each exact command.
    fn corroborates(&self, part: &Value) -> bool {
        let q = &part["query"];
        if q.get("sequence").is_some() {
            return crate::assist::usb_analysis::sequence::supported(&self.traces, part);
        }
        let Ok(bytes) = serde_json::from_value::<Vec<u8>>(q["bytes"].clone()) else {
            return false;
        };
        let Ok(prefix) = serde_json::from_value::<Vec<u8>>(part["prefix"].clone()) else {
            return false;
        };
        let mask = match part.get("prefixMask") {
            None => vec![],
            Some(value) => match serde_json::from_value::<Vec<u8>>(value.clone()) {
                Ok(m) => m,
                Err(_) => return false,
            },
        };
        let Some(id) = part["reportId"].as_u64() else {
            return false;
        };
        let request = bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut hits = 0;
        for trace in &self.traces {
            let mut sent: Option<u64> = None;
            for event in trace["events"].as_array().into_iter().flatten() {
                let Some(ms) = event["ms"].as_u64() else {
                    continue;
                };
                if event["incoming"] == false {
                    sent = (event["kind"] == q["type"] && event["hex"] == request).then_some(ms);
                    continue;
                }
                let Some(delay) = sent.and_then(|start| ms.checked_sub(start)) else {
                    continue;
                };
                if delay > q["timeoutMs"].as_u64().unwrap_or(500) || event["kind"] != part["type"] {
                    continue;
                }
                let Ok(packet) = event["hex"]
                    .as_str()
                    .unwrap_or("")
                    .split_ascii_whitespace()
                    .map(|s| u8::from_str_radix(s, 16))
                    .collect::<std::result::Result<Vec<_>, _>>()
                else {
                    continue;
                };
                if packet.len() == part["length"].as_u64().unwrap_or(0) as usize
                    && packet.first().is_some_and(|b| u64::from(*b) == id)
                    && custom::prefix_matches(&packet[1..], &prefix, &mask)
                {
                    sent = None;
                    hits += 1;
                    if hits == 2 {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Task {
    pub(in crate::assist) fn has_usb(&self) -> bool {
        self.live.as_ref().is_some_and(|s| s.usb.is_some())
    }

    pub(in crate::assist) fn check_usb_proposal(&self, profile: &Value) -> Result<()> {
        let dynamic =
            profile_reports(&profile["source"]).any(|part| part["query"]["sequence"].is_object());
        if dynamic && !self.has_usb() {
            return Err(SERIES.into());
        }
        let Some(live) = &self.live else {
            return Ok(());
        };
        let Some(usb) = &live.usb else { return Ok(()) };
        if usb.running.is_some() {
            return Err(BUSY.into());
        }
        if !has_query(profile) {
            return Ok(());
        }
        let covered = live.query_slots(&self.draft.target, profile);
        for (index, part) in profile_reports(&profile["source"]).enumerate() {
            if part["query"].is_null() {
                continue;
            }
            if !covered.iter().any(|&(slot, _)| slot == index) || !usb.corroborates(part) {
                return Err(if dynamic { SERIES } else { PROOF }.into());
            }
        }
        Ok(())
    }
}

pub(in crate::assist) fn usb_capture(auth: Option<(&str, bool)>, args: Value) -> Result<Value> {
    let desktop = auth.is_none();
    if !desktop && (args.to_string().len() > MAX_TOOL_ARGS || !tool_args("usbCapture", &args)) {
        return Err(BAD_ARGS.into());
    }
    let note = label(&args)?;
    let note = if !desktop && !note.is_empty() {
        format!("AI · {note}")
    } else {
        note.to_owned()
    };
    let mut options = args.clone();
    if desktop && let Some(map) = options.as_object_mut() {
        map.remove("label");
    }
    if !tool_args("usbCapture", &options) {
        return Err(BAD_ARGS.into());
    }
    let action = args["action"].as_str().unwrap_or("capture");
    let ms = args["durationMs"]
        .as_u64()
        .map_or(custom::USB_MAX_MS, |n| n as u32);
    let (id, binding, stop, progress, started) = {
        let mut slot = guard()?;
        let t = active(&mut slot)?;
        if let Some((token, builtin)) = auth {
            if t.id != token {
                return Err(DENIED.into());
            }
            t.authorize_sink(builtin)?;
        }
        let live = t.live.as_mut().ok_or(NO_USB)?;
        let usb = live.usb.as_mut().ok_or(NO_USB)?;
        if matches!(action, "status" | "stop" | "analyze") {
            if action == "stop"
                && let Some(p) = &usb.progress
            {
                p.finish.store(true, Ordering::Release);
            }
            return Ok(json!({"hardwareRead":false,"usb":usb.view()}));
        }
        if t.created.elapsed() + Duration::from_millis(ms as u64 + 4500) >= TTL {
            return Err(CANCEL.into());
        }
        let stop = usb.start()?;
        let progress = Arc::new(custom::UsbProgress::new(args.get("durationMs").is_none()));
        usb.progress = Some(progress.clone());
        usb.error = None;
        (
            t.id.clone(),
            live.binding.clone(),
            stop,
            progress,
            usb.view(),
        )
    };
    let token = id.clone();
    let observe = move || {
        let events = binding.usb_capture(ms, stop.clone(), progress);
        let mut slot = guard()?;
        let t = active(&mut slot)?;
        if t.id != id {
            return Err(CANCEL.into());
        }
        let usb = t.live.as_mut().and_then(|s| s.usb.as_mut()).ok_or(CANCEL)?;
        let value = usb.finish(&stop, &note, events)?;
        if desktop { Ok(t.view()) } else { Ok(value) }
    };
    if action == "start" {
        if std::thread::Builder::new()
            .name("usb-observer".into())
            .spawn(move || {
                let _ = observe();
            })
            .is_err()
        {
            let mut slot = guard()?;
            let t = active(&mut slot)?;
            if t.id == token
                && let Some(usb) = t.live.as_mut().and_then(|s| s.usb.as_mut())
            {
                usb.running = None;
                usb.progress = None;
                usb.used -= 1;
            }
            return Err(CANCEL.into());
        }
        return Ok(json!({"hardwareRead":false,"usb":started}));
    }
    observe()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_scope_stops_in_flight_reads_and_counts_attempts() {
        let mut usb = Usb::default();
        let handle = usb.start().unwrap();
        assert!(usb.start().is_err());
        assert!(
            usb.finish(&Arc::new(AtomicBool::new(false)), "", Ok(vec![]))
                .is_err()
        );
        assert!(usb.finish(&handle, "", Err("failed".into())).is_err());
        assert!(handle.load(Ordering::Acquire));
        for i in 2..=WINDOWS {
            let token = usb.start().unwrap();
            let result = usb.finish(&token, "battery refresh", Ok(vec![])).unwrap();
            assert_eq!(result["usb"]["traces"][0]["seq"], i);
            assert_eq!(result["usb"]["remaining"], WINDOWS - i);
        }
        assert!(usb.start().is_err());
        let mut usb = Usb::default();
        let pending = usb.start().unwrap();
        drop(usb);
        assert!(pending.load(Ordering::Acquire));
    }
    #[test]
    fn repeated_queries_require_real_matching_reply_pairs() {
        let q = json!({"type":"input","reportId":7,"length":4,"prefix":[170],
            "query":{"type":"output","bytes":[7,15,0],"timeoutMs":80}});
        let out = json!({"ms":0,"kind":"output","incoming":false,"hex":"07 0F 00"});
        let reply = json!({"ms":10,"kind":"input","incoming":true,"hex":"07 AA 4E 00"});
        let mut usb = Usb::default();
        usb.traces.push(json!({"events":[out,reply,reply]}));
        assert!(!usb.corroborates(&q));
        for (key, bad) in [
            ("ms", json!(85)),
            ("hex", json!("07 00 4E 00")),
            ("kind", json!("feature")),
            ("hex", json!("07 AA 4E")),
        ] {
            let mut changed = reply.clone();
            changed[key] = bad;
            usb.traces.push(json!({"events":[out,changed]}));
            assert!(!usb.corroborates(&q));
        }
        usb.traces.push(json!({"events":[out,{"ms":1,"kind":"output","incoming":false,"hex":"07 0F 01"},reply]}));
        assert!(!usb.corroborates(&q));
        usb.traces.push(json!({"events":[out,reply]}));
        assert!(usb.corroborates(&q));
        let mut masked = q.clone();
        masked["prefix"] = json!([170, 64]);
        masked["prefixMask"] = json!([255, 240]);
        assert!(usb.corroborates(&masked));
        masked["prefix"][1] = json!(80);
        assert!(!usb.corroborates(&masked));
        let mut other = q.clone();
        other["query"]["bytes"][2] = json!(1);
        assert!(!usb.corroborates(&other));
    }
    #[test]
    fn no_tool_can_choose_a_bus_or_inject_a_command() {
        for tool in ["capture", "usbCapture"] {
            assert!(tool_args(
                tool,
                &json!({"label":"左=3/5 charge=1 V=3800mV mode=status:normal"})
            ));
            for label in [
                "A=2/1",
                "A=1 A=0",
                "label",
                "HID#=2%",
                "充电=1\n",
                "R=101%",
                "R=2/0",
            ] {
                assert!(!tool_args(tool, &json!({"label":label})));
            }
        }
        assert!(tool_args(
            "usbCapture",
            &json!({"action":"start","label":"52%"})
        ));
        for action in ["stop", "status", "analyze"] {
            assert!(!tool_args(
                "usbCapture",
                &json!({"action":action,"label":"52%"})
            ));
        }
        assert!(tool_args("usbCapture", &json!({})));
        for ms in [2000, 5000, 15000, 30000, 60000] {
            assert!(tool_args("usbCapture", &json!({"durationMs":ms})))
        }
        for action in ["start", "stop", "status", "analyze"] {
            assert!(tool_args("usbCapture", &json!({"action":action})));
        }
        for bad in [
            json!({"action":"stop","durationMs":3000}),
            json!({"action":"send"}),
            json!({"durationMs":60001}),
            json!({"confirmLark":true}),
            json!({"durationMs":0}),
            json!({"durationMs":"2000"}),
            json!({"bus":1}),
            json!({"reports":[1]}),
            json!({"label":"unknown"}),
            json!({"bytes":[17]}),
            json!({"confirm":true}),
        ] {
            assert!(!tool_args("usbCapture", &bad));
        }
    }
}
