//! Separately authorized, read-only observation of battery utility traffic.
//! The session mutex must remain available for UI updates and revocation.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const NO_USB: &str = "USBPcap 不可用，请检查 inspect.usbPcapStatus。";
pub(super) const BUSY: &str = "正在抓取厂商通信，请稍后重试。";
const CANCEL: &str = "USB 采集已取消。";
const BAD_ARGS: &str = "USB 采集参数无效。";
const FLOW: &str = "请采集完整会话并验证续读、递增序号及每条条件分支，每条分支至少出现两次。";
const CHAIN: &str = "动态参数需要至少三组不同取值的完整通信，并包含与模板一致的一轮。";
const SERIES: &str = "递增序号查询需在同一轮中连续抓到三组匹配的请求和回显。";
const CYCLES: &str = "请先抓到至少两轮顺序一致、回包完整的连续查询，单轮不超过 1400 毫秒。";
const PROOF: &str = "请先抓到至少两次相同查询及对应回包，再提交厂商查询。";
// Bound retained traffic, not the number of observations a task may run.
// Preserve the old worst-case wire budget (6 full traces of 128 events).
const MAX_RETAINED_EVENTS: usize = 768;
const MAX_RETAINED_TRACES: usize = 64;

#[derive(Default)]
pub(super) struct Usb {
    used: u64,
    watching: bool,
    pub(super) traces: Vec<Value>,
    progress: Option<Arc<custom::UsbProgress>>,
    error: Option<String>,
    pub(super) running: Option<Arc<AtomicBool>>,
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
        json!({"observations":self.used,"watching":self.watching,"running":self.running.is_some(),"traces":self.traces,
            "progress":self.progress.as_ref().map(|p|p.view()),"error":self.error,
            "analysis":crate::assist::usb_analysis::analyze(&self.traces)})
    }

    fn start(&mut self) -> Result<Arc<AtomicBool>> {
        if self.running.is_some() {
            return Err(BUSY.into());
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
        if self.error.is_some() {
            self.watching = false;
        }
        let events = events?;
        let row = json!({"seq":self.used,"label":note,"events":events});
        // Retain the most recent empty result for diagnostics without letting
        // repeated idle intervals push useful evidence out of the history.
        if self
            .traces
            .last()
            .is_some_and(|t| t["events"].as_array().is_some_and(Vec::is_empty))
        {
            self.traces.pop();
        }
        self.traces.push(row.clone());
        while self.traces.len() > 1
            && (self.traces.len() > MAX_RETAINED_TRACES
                || self
                    .traces
                    .iter()
                    .filter_map(|r| r["events"].as_array())
                    .map(Vec::len)
                    .sum::<usize>()
                    > MAX_RETAINED_EVENTS)
        {
            self.traces.remove(0);
        }
        Ok(
            json!({"hardwareRead":true,"usb":{"observations":self.used,"running":false,"analysis":crate::assist::usb_analysis::analyze(std::slice::from_ref(&row)),"traces":[row]}}),
        )
    }

    // A temporal match is necessary, never sufficient proof of a command's
    // meaning. Keep the existing desktop review of each exact command.
    fn corroborates(&self, parts: &[&Value]) -> bool {
        crate::assist::usb_analysis::sequence::supported(&self.traces, parts)
    }
}

impl Task {
    fn observation(&mut self, desktop: bool) -> Option<&mut Live> {
        if desktop && self.local_usb.is_some() {
            self.local_usb.as_mut()
        } else {
            self.live.as_mut()
        }
    }

    pub(in crate::assist) fn has_usb(&self) -> bool {
        self.live.as_ref().is_some_and(|s| s.usb.is_some())
    }

    pub(in crate::assist) fn check_usb_proposal(&self, profile: &Value) -> Result<()> {
        let dynamic =
            profile_reports(&profile["source"]).any(|part| part["query"]["sequence"].is_object());
        let chain =
            profile_reports(&profile["source"]).any(|r| r["query"]["parameters"].is_array());
        let flow = profile_reports(&profile["source"]).any(|r| {
            let q = &r["query"];
            q["branch"].is_object() || q["stream"].is_object() || q["sessionPolls"].is_number()
        }) || (dynamic && (chain || profile["source"]["reports"].is_array()));
        if (flow
            || chain
            || profile_reports(&profile["source"]).any(|r| r["query"]["initialize"] == true))
            && !self.has_usb()
        {
            return Err(NO_USB.into());
        }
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
        let plan = profile_reports(&profile["source"]).collect::<Vec<_>>();
        for (index, part) in plan.iter().enumerate() {
            if part["query"].is_null() {
                continue;
            }
            if !covered.iter().any(|&(slot, _)| slot == index) {
                return Err(super::SCOPE.into());
            }
            if flow || chain {
                continue;
            }
            if plan[..index].iter().any(|p| p["query"] == part["query"]) {
                continue;
            }
            let group = plan
                .iter()
                .copied()
                .filter(|p| p["query"] == part["query"])
                .collect::<Vec<_>>();
            if !usb.corroborates(&group) {
                return Err(if dynamic { SERIES } else { PROOF }.into());
            }
        }
        let cycle = crate::assist::usb_analysis::cycles::Plan::new(&plan);
        if chain && !cycle.supported_parameters(&usb.traces) {
            return Err(CHAIN.into());
        }
        if flow && !cycle.supported_flow(&usb.traces) {
            return Err(FLOW.into());
        }
        if cycle.len() > 1 && !cycle.repeated(&usb.traces) {
            return Err(CYCLES.into());
        }
        Ok(())
    }
}

pub(in crate::assist) fn usb_capture(auth: Option<&str>, args: Value) -> Result<Value> {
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
        if let Some(token) = auth {
            if t.id != token || t.lab_only() {
                return Err(DENIED.into());
            }
            t.authorize_sink()?;
        }
        let id = t.id.clone();
        let live = t.observation(desktop).ok_or(NO_USB)?;
        let usb = live.usb.as_mut().ok_or(NO_USB)?;
        if matches!(action, "status" | "stop" | "analyze") {
            if action == "stop"
                && let Some(p) = &usb.progress
            {
                usb.watching = false;
                p.finish.store(true, Ordering::Release);
            }
            return Ok(json!({"hardwareRead":false,"usb":usb.view()}));
        }
        let stop = usb.start()?;
        usb.watching = action == "watch";
        let progress = Arc::new(custom::UsbProgress::new(
            !usb.watching && args.get("durationMs").is_none(),
        ));
        usb.progress = Some(progress.clone());
        usb.error = None;
        (id, live.binding.clone(), stop, progress, usb.view())
    };
    let token = id.clone();
    let observe = move || {
        let mut stop = stop;
        let mut progress = progress;
        loop {
            let events = binding.usb_capture(ms, stop.clone(), progress);
            let mut slot = guard()?;
            let t = active(&mut slot)?;
            if t.id != id {
                return Err(CANCEL.into());
            }
            let usb = t
                .observation(desktop)
                .and_then(|s| s.usb.as_mut())
                .ok_or(CANCEL)?;
            let value = usb.finish(&stop, &note, events)?;
            if !usb.watching {
                return if desktop {
                    Ok(t.desktop_view())
                } else {
                    Ok(value)
                };
            }
            // Replace the worker token under the same lock. A concurrent stop
            // finishes the current batch, while revocation drops the binding.
            stop = usb.start()?;
            progress = Arc::new(custom::UsbProgress::new(false));
            usb.progress = Some(progress.clone());
            drop(slot);
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_millis(50));
            if stop.load(Ordering::Acquire) {
                return Err(CANCEL.into());
            }
        }
    };
    if matches!(action, "start" | "watch") {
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
                && let Some(usb) = t.observation(desktop).and_then(|s| s.usb.as_mut())
            {
                usb.running = None;
                usb.progress = None;
                usb.watching = false;
                usb.used -= 1;
            }
            return Err(CANCEL.into());
        }
        return Ok(json!({"hardwareRead":false,"usb":started}));
    }
    observe()
}

#[cfg(test)]
mod unknown;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_scope_allows_repeated_capture_and_stops_on_revoke() {
        let mut usb = Usb::default();
        let handle = usb.start().unwrap();
        assert!(usb.start().is_err());
        assert!(
            usb.finish(&Arc::new(AtomicBool::new(false)), "", Ok(vec![]))
                .is_err()
        );
        assert!(usb.finish(&handle, "", Err("failed".into())).is_err());
        assert!(handle.load(Ordering::Acquire));
        for i in 2..=300 {
            let token = usb.start().unwrap();
            let result = usb.finish(&token, "battery refresh", Ok(vec![])).unwrap();
            assert_eq!(result["usb"]["traces"][0]["seq"], i);
            assert!(result["usb"].get("remaining").is_none());
        }
        assert_eq!(usb.traces.len(), 1);
        for _ in 0..10 {
            let token = usb.start().unwrap();
            usb.finish(&token, "", Ok(vec![json!({}); 128])).unwrap();
        }
        assert_eq!(usb.traces.len(), 6);
        assert_eq!(usb.traces[0]["seq"], 305);
        assert_eq!(usb.traces.last().unwrap()["seq"], 310);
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
        assert!(!usb.corroborates(&[&q]));
        for (key, bad) in [
            ("ms", json!(85)),
            ("hex", json!("07 00 4E 00")),
            ("kind", json!("feature")),
            ("hex", json!("07 AA 4E")),
        ] {
            let mut changed = reply.clone();
            changed[key] = bad;
            usb.traces.push(json!({"events":[out,changed]}));
            assert!(!usb.corroborates(&[&q]));
        }
        usb.traces.push(json!({"events":[out,{"ms":1,"kind":"output","incoming":false,"hex":"07 0F 01"},reply]}));
        assert!(!usb.corroborates(&[&q]));
        usb.traces.push(json!({"events":[out,reply]}));
        assert!(usb.corroborates(&[&q]));
        let mut masked = q.clone();
        masked["prefix"] = json!([170, 64]);
        masked["prefixMask"] = json!([255, 240]);
        assert!(usb.corroborates(&[&masked]));
        masked["prefix"][1] = json!(80);
        assert!(!usb.corroborates(&[&masked]));
        let mut other = q.clone();
        other["query"]["bytes"][2] = json!(1);
        assert!(!usb.corroborates(&[&other]));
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
