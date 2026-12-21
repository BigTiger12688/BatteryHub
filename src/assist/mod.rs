//! One local, user-scoped onboarding job. Neither transport can approve a rule.
mod bridge;
#[cfg(test)]
pub(crate) mod cycle_client;
mod live;
pub(crate) use live::{check_capture_label, check_destination};
mod practice;
mod reference;
mod tools;
pub(crate) mod usb_analysis;
mod workbench;
pub use bridge::cli;
pub(crate) use tools::recognition_guide;
pub use tools::{tool_args, tools};
pub(crate) use workbench::hide_ranking_values;
#[cfg(test)]
use workbench::unique;

use crate::{hid::custom, monitor::data_dir};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    sync::Mutex,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
// Eight 256-byte replies can exceed 8 KiB even before adding a query profile.
pub(crate) const MAX_TOOL_ARGS: usize = 64 * 1024;
pub(crate) use tools::scope_task_tools;
#[cfg(test)]
#[path = "../../tests/support/challenge.rs"]
mod challenge;
#[cfg(test)]
pub(crate) use challenge::practice_infer;
const MAX_NOTES: usize = 12_000;
const NOTES_LIMIT: &str = "设备备注不能超过 12,000 个字符，请精简后重试。";
const TTL: Duration = Duration::from_secs(1800);
static SESSION: Mutex<Option<Task>> = Mutex::new(None);

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Draft {
    target: Value,
    sample: Value,
    references: Vec<Value>,
    components: Vec<String>,
    component_kind: Option<String>,
    profile: Value,
    evidence: String,
    notes: String,
    updated: i64,
}
#[derive(Clone, Copy)]
struct Reference<'a> {
    percent: u64,
    component: &'a str,
    components: &'a [String],
    kind: Option<&'a str>,
}
struct Task {
    // Deliberately outside Draft: no serialized field can turn a saved real task into a practice task.
    practice: Option<practice::Practice>,
    live: Option<live::Live>,
    cycle_lab: Option<live::CycleLab>,
    id: String,
    created: Instant,
    draft: Draft,
    test: Value,
    previous: Value,
    log: Vec<String>,
    external: bool,
    guide: &'static str,
    remaining: u8,
    reply: String,
    watching: Option<reference::Window>,
}
fn timestamp() -> i64 {
    chrono::Utc::now().timestamp()
}
fn id() -> Result<String> {
    let mut buf = [0; 24];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}
fn load() -> Option<Draft> {
    load_from(&data_dir())
}
fn load_from(dir: &std::path::Path) -> Option<Draft> {
    let file = dir.join("pending-device.json");
    if fs::metadata(&file).ok()?.len() > 512 * 1024 {
        return None;
    }
    let draft: Draft = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    ((0..=604800).contains(&(timestamp() - draft.updated))).then_some(draft)
}
fn forget() {
    let _ = fs::remove_file(data_dir().join("pending-device.json"));
}
fn reports(target: &Value) -> &[Value] {
    target["reports"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
// Additional reports inherit the primary device and collection. Each reply and
// each outgoing ID must be described by that collection, never a sibling HID.
fn profile_reports(source: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(source).chain(source["reports"].as_array().into_iter().flatten())
}

fn has_query(profile: &Value) -> bool {
    profile_reports(&profile["source"]).any(|report| !report["query"].is_null())
}

fn fits_query(report: &Value, query: &Value) -> bool {
    if query.is_null() {
        return true;
    }
    let (ids, length) = match query["type"].as_str() {
        Some("output") => ("outputIds", "outputLength"),
        Some("feature") => ("featureIds", "featureLength"),
        _ => return false,
    };
    let Some(bytes) = query["bytes"].as_array() else {
        return false;
    };
    (2..=256).contains(&bytes.len())
        && report[length].as_u64() == Some(bytes.len() as u64)
        && report[ids]
            .as_array()
            .is_some_and(|allowed| allowed.contains(&bytes[0]))
}

fn fits(target: &Value, src: &Value) -> bool {
    ["vid", "pid"]
        .iter()
        .all(|k| target[k].as_u64().is_some() && target[k] == src[k])
        && profile_reports(src).all(|part| {
            reports(target).iter().any(|r| {
                ["vid", "pid", "usagePage", "usage"]
                    .iter()
                    .all(|k| r[k] == src[k])
                    && ["type", "length", "reportId"]
                        .iter()
                        .all(|k| r[k] == part[k])
                    && fits_query(r, &part["query"])
            })
        })
}
fn example(target: &Value, preferred: Option<&str>) -> Value {
    let Some(r) = reports(target).first() else {
        return Value::Null;
    };
    field_profile(
        target,
        &json!({
          "vid":target["vid"],"pid":target["pid"],"usagePage":r["usagePage"],"usage":r["usage"],
          "type":r["type"],"length":r["length"],"reportId":r["reportId"],"prefix":[],"offset":1,
          "mask":255,"min":0,"max":100
        }),
        preferred,
    )
}
fn kind(name: &str) -> &'static str {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if has(&[
        "headset",
        "earbud",
        "headphone",
        "earphone",
        "耳机",
        "耳機",
        "耳麦",
        "耳麥",
    ]) {
        return "headset";
    }
    if has(&["microphone", "麦克风", "麥克風", "话筒", "話筒"])
        || name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == "mic")
    {
        return "microphone";
    }
    let hints: &[(&str, &[&str])] = &[
        ("keyboard", &["keyboard", "键盘", "鍵盤"]),
        ("mouse", &["mouse", "鼠标", "滑鼠"]),
        ("gamepad", &["gamepad", "controller", "手柄"]),
        (
            "speaker",
            &[
                "speaker",
                "音箱",
                "音响",
                "音響",
                "扬声器",
                "揚聲器",
                "喇叭",
            ],
        ),
        ("phone", &["phone", "手机", "手機"]),
    ];
    for (kind, hints) in hints {
        if has(hints) {
            return kind;
        }
    }
    "other"
}
fn field_profile(target: &Value, src: &Value, preferred: Option<&str>) -> Value {
    let name = target["name"].as_str().unwrap_or("USB HID");
    let selected = preferred.unwrap_or_else(|| kind(name));
    json!({"name":name.chars().take(64).collect::<String>(),"kind":selected,"intervalSec":60,"source":src})
}
impl Task {
    fn new(draft: Draft) -> Result<Self> {
        Ok(Self {
            practice: None,
            live: None,
            cycle_lab: None,
            id: id()?,
            created: Instant::now(),
            draft,
            test: Value::Null,
            previous: Value::Null,
            log: vec![],
            external: false,
            guide: recognition_guide("en"),
            remaining: 24,
            reply: String::new(),
            watching: None,
        })
    }
    fn set_notes(&mut self, data: &Value) -> Result<()> {
        let text = data["text"].as_str().ok_or("设备备注格式错误")?;
        if text.chars().count() > MAX_NOTES {
            return Err(NOTES_LIMIT.into());
        }
        self.draft.notes = text.to_owned();
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        if self.practice.is_some() {
            return Ok(());
        }
        self.save_to(&data_dir())
    }
    fn save_to(&mut self, dir: &std::path::Path) -> Result<()> {
        self.draft.updated = timestamp();
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!("pending-{}.tmp", std::process::id()));
        let bytes = serde_json::to_vec(&self.draft).map_err(|e| e.to_string())?;
        if bytes.len() > 512 * 1024 {
            return Err("设备记录过大，无法暂存".into());
        }
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(&bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        drop(f);
        fs::rename(tmp, dir.join("pending-device.json")).map_err(|e| e.to_string())
    }
    fn log(&mut self, s: impl Into<String>) {
        if self.log.len() >= 10 {
            self.log.remove(0);
        }
        self.log.push(s.into())
    }
    fn request(&self) -> Value {
        json!({"vid":self.draft.target["vid"],"pid":self.draft.target["pid"]})
    }
    fn check_device(&self) -> Result<()> {
        let info = custom::command("inspect", self.request())?;
        if info["status"] == "ambiguous"
            || info["reports"] != self.draft.target["reports"]
            || info["name"] != self.draft.target["name"]
        {
            return Err("设备接口已变化或存在同型号设备，请重新选择。".into());
        }
        Ok(())
    }
    // Recommend a source of evidence, never infer commands or grant access.
    // A descriptor advertising outputs does not prove a query is required.
    fn suggested_source(&self) -> &'static str {
        let sample = &self.draft.sample;
        let active_channel = reports(&self.draft.target).iter().any(|r| {
            ["outputIds", "featureIds"]
                .iter()
                .any(|key| r[*key].as_array().is_some_and(|ids| !ids.is_empty()))
        });
        if !self.draft.profile.is_null() {
            "review"
        } else if self.draft.target["canSample"] == false
            || (active_channel
                && (sample["truncated"] == true
                    || sample["fields"].as_array().is_none_or(Vec::is_empty)))
        {
            "observeVendor"
        } else {
            "compareReports"
        }
    }

    fn view(&self) -> Value {
        let reason = if self.practice.is_none() && !reports(&self.draft.target).is_empty() {
            custom::usb_status()
        } else {
            "unsupported"
        };
        self.with_live(self.with_exercise(json!({"usb":{"available":reason=="ready","reason":reason},"reportOptions":reports(&self.draft.target), "active":self.created.elapsed()<TTL,"remaining":self.remaining,
            "name":self.draft.target["name"],"vid":self.draft.target["vid"],"pid":self.draft.target["pid"],
            "reports":reports(&self.draft.target).len(),"canSample":self.draft.target["canSample"] != false, "suggestedSource":self.suggested_source(),
            "samples":self.draft.sample["fields"].as_array().map_or(0,Vec::len),
            "references":self.draft.references.iter().filter(|r|r["component"].as_str().unwrap_or("").is_empty()).map(|r|&r["percent"]).collect::<Vec<_>>(),
            "referenceProgress":self.reference_progress(),"componentReferences":self.component_references(),"components":self.draft.components,"componentKind":self.draft.component_kind,
            "notes":self.draft.notes,"tested":self.test,"profile":self.draft.profile,
            "requiresConfirmation":has_query(&self.draft.profile) && self.test.is_null(),
            "evidence":self.draft.evidence,"log":self.log,"external":self.external,"answer":self.reply,
            "watching":self.watching.is_some()})))
    }
    fn lab_only(&self) -> bool {
        self.practice.is_none()
            && matches!(
                self.draft.notes.trim(),
                "/cycleLab" | "/dynamicLab" | "/sessionLab"
            )
    }
    fn inspect(&self) -> Value {
        if self.lab_only() {
            return json!({"cycleLab":true,"notes":self.draft.notes.trim(),"guide":self.guide});
        }
        let mut d = self.draft.target.clone();
        d["ruleExample"] = if self.draft.components.is_empty() && !self.has_usb() {
            example(&d, self.draft.component_kind.as_deref())
        } else {
            Value::Null
        };
        d["suggestedSource"] = json!(self.suggested_source());
        d["guide"] = json!(self.guide);
        d["components"] = json!(self.draft.components);
        d["componentKind"] = json!(self.draft.component_kind);
        d["sample"] = self.draft.sample.clone();
        d["notes"] = json!(self.draft.notes);
        d["candidate"] = self.draft.profile.clone();
        d["evidence"] = json!(self.draft.evidence);
        d["tested"] = self.test.clone();
        hide_ranking_values(&mut d["tested"]);
        d["requiresConfirmation"] = json!(has_query(&self.draft.profile) && self.test.is_null());
        self.with_live(self.with_exercise(d))
    }
    fn sample(&mut self, reference: Option<Reference<'_>>) -> Result<Value> {
        if self.draft.target["canSample"] == false {
            return Err("此接口不支持直接采样，请授权观察厂商通信。".into());
        }
        let mut request = self.request();
        if let Some(r) = reference {
            request["percent"] = json!(r.percent);
        }
        let sample = custom::command("observe", request)?;
        let fields = sample["fields"].as_array().ok_or("没有可比对的报告")?;
        if let Some(r) = reference {
            self.add_reference(r, &sample)?;
        } else {
            self.log(format!(
                "本机找到 {} 个候选字段，尚未确认电量",
                fields.len()
            ));
        }
        self.previous = std::mem::replace(&mut self.draft.sample, sample.clone());
        Ok(sample)
    }
    fn compare(&self) -> Value {
        let refs = &self.draft.references;
        json!({"referenceCount":refs.len(),"components":self.draft.components,"profile":self.matched()})
    }
    fn validated(&self, args: &Value) -> Result<Value> {
        let p = if let Some(index) = args["index"].as_u64() {
            let field = self.draft.sample["fields"]
                .get(index as usize)
                .ok_or("候选字段不存在")?;
            field_profile(
                &self.draft.target,
                &field["source"],
                self.draft.component_kind.as_deref(),
            )
        } else {
            args["profile"].clone()
        };
        let profile = custom::command("validate", json!({"profile":p}))?;
        if self.practice.is_some() && has_query(&profile) {
            return Err(practice::ISOLATED.into());
        }
        if !fits(&self.draft.target, &profile["source"]) {
            return Err("该规则超出本次授权的设备或接口".into());
        }
        if self
            .draft
            .component_kind
            .as_ref()
            .is_some_and(|k| profile["kind"] != *k)
        {
            return Err("设备类型无效".into());
        }
        // A named comparison is scoped to all requested components. A stale
        // single-field proposal cannot silently replace the other batteries.
        if !self.draft.components.is_empty()
            && !profile["source"]["batteries"].as_array().is_some_and(|v| {
                v.len() == self.draft.components.len()
                    && self
                        .draft
                        .components
                        .iter()
                        .zip(v)
                        .all(|(name, part)| part["name"] == *name)
            })
        {
            return Err("设备部件与本次比对不一致".into());
        }
        Ok(profile)
    }
    fn propose(&mut self, args: &Value) -> Result<Value> {
        if self.practice.as_ref().is_some_and(|p| !p.ready()) {
            return Err("请先采集全部实验场景，再提交配置。".into());
        }
        let evidence = args["evidence"].as_str().unwrap_or("").trim();
        if !(4..=800).contains(&evidence.chars().count()) {
            return Err("请给出具体的协议或比对依据".into());
        }
        let p = self.validated(args)?;
        if self.draft.profile == p {
            // A repeated submission must not erase a desktop trial or renew it.
            return Ok(p);
        }
        self.check_usb_proposal(&p)?;
        self.draft.profile = p.clone();
        self.draft.evidence = evidence.into();
        self.test = Value::Null;
        if let Some(p) = &mut self.practice {
            p.exercise = Value::Null;
            self.reply.clear();
        } else {
            self.log("已校验候选规则，等待实机试读");
        }
        Ok(p)
    }
    // Only a desktop action that displays this exact candidate can authorize
    // one live transaction. There is no reusable grant in a draft or task.
    fn allows_query(&self, data: &Value) -> bool {
        !has_query(&self.draft.profile)
            || (data["confirmQuery"] == true && data["profile"] == self.draft.profile)
    }

    fn confirmed(&self, data: &Value) -> bool {
        self.allows_query(data)
            && !self.test.is_null()
            && data["confirm"] == true
            && data["profile"] == self.draft.profile
            && data["percent"] == self.test["percent"]
            && (!self.draft.profile["source"]["batteries"].is_array()
                || (self.test["batteries"].is_array()
                    && data["batteries"] == self.test["batteries"]))
    }
    fn query_test_status(&self) -> Value {
        if self.test.is_null() {
            return json!({"requiresConfirmation":true,"hardwareRead":false,
                "next":"Review the exact query and run a one-time test in BatteryHub. No command has been sent."});
        }
        let mut prior = self.test.clone();
        hide_ranking_values(&mut prior);
        prior["cached"] = json!(true);
        prior["hardwareRead"] = json!(false);
        prior
    }

    fn read(&mut self, approve: bool, desktop: &Value) -> Result<Value> {
        if self.draft.profile.is_null() {
            return Err("还没有候选规则".into());
        }
        if approve && self.test.is_null() {
            return Err("请先试读并核对电量".into());
        }
        if !self.allows_query(desktop) {
            return Err("请在桌面核对并确认当前厂商查询指令".into());
        }
        let mut d = self.request();
        d["profile"] = self.draft.profile.clone();
        if has_query(&self.draft.profile) {
            d["confirmQuery"] = json!(true);
        }
        d["confirm"] = json!(approve);
        self.test = Value::Null;
        let value = if approve {
            custom::command("approve", d)?
        } else if has_query(&self.draft.profile) {
            self.test_query(d, desktop)?
        } else {
            custom::command("test", d)?
        };
        self.test = value.clone();
        self.log("已收到有效回复，请核对实际电量");
        Ok(value)
    }
}

fn guard() -> Result<std::sync::MutexGuard<'static, Option<Task>>> {
    SESSION.lock().map_err(|_| "设备任务不可用".into())
}
fn active(slot: &mut Option<Task>) -> Result<&mut Task> {
    slot.as_mut()
        .filter(|s| s.created.elapsed() < TTL)
        .ok_or_else(|| "任务已过期或已取消，请在 BatteryHub 重新授权。".into())
}
pub(super) fn external_alive(token: &str) -> bool {
    SESSION.lock().is_ok_and(|s| {
        s.as_ref()
            .is_some_and(|t| t.external && t.id == token && t.created.elapsed() < TTL)
    })
}
pub fn invoke(token: &str, name: &str, args: Value) -> Result<Value> {
    if name == "usbCapture" {
        return live::usb_capture(Some((token, false)), args);
    }
    let mut slot = guard()?;
    let t = active(&mut slot)?;
    if t.id != token {
        return Err("任务编号无效".into());
    }
    t.authorize_sink(false)?;
    dispatch_tool(t, name, args)
}

pub(crate) fn invoke_builtin(token: &str, name: &str, args: Value) -> Result<Value> {
    if name == "usbCapture" {
        return live::usb_capture(Some((token, true)), args);
    }
    let mut slot = guard()?;
    let t = active(&mut slot)?;
    if t.id != token {
        return Err("任务编号无效".into());
    }
    t.authorize_sink(true)?;
    dispatch_tool(t, name, args)
}

#[cfg(test)]
pub(crate) fn lab_tools(notes: &str) -> (Value, impl FnMut(&str, Value) -> Result<Value>) {
    let mut task = Task::new(Draft {
        target: json!({"name":"private-path"}),
        notes: notes.into(),
        ..Default::default()
    })
    .unwrap();
    let open = dispatch_tool(&mut task, "open", json!({})).unwrap();
    assert_eq!(open["tools"].as_array().unwrap().len(), 2);
    assert!(open["device"].get("name").is_none());
    for op in ["sample", "status", "test", "capture", "propose"] {
        assert!(dispatch_tool(&mut task, op, json!({})).is_err());
    }
    (task.inspect(), move |name, args| {
        dispatch_tool(&mut task, name, args)
    })
}

#[cfg(test)]
pub(crate) fn practice_tools(locale: &str) -> (Value, impl FnMut(&str, Value) -> Result<Value>) {
    let mut task = practice::task(locale).unwrap();
    (task.inspect(), move |name, args| {
        dispatch_tool(&mut task, name, args)
    })
}

fn dispatch_tool(t: &mut Task, name: &str, args: Value) -> Result<Value> {
    if args.to_string().len() > MAX_TOOL_ARGS
        || !(tool_args(name, &args) || (name == "open" && args == json!({})))
    {
        return Err("工具参数超出范围".into());
    }
    if t.lab_only() && !matches!(name, "open" | "inspect" | "cycleLab") {
        return Err("当前任务仅允许模拟测试。".into());
    }
    if t.practice.is_some() && name != "open" && !practice::TOOLS.contains(&name) {
        return Err(practice::ISOLATED.into());
    }
    if name == "sample" {
        // Never fall through to live HID, even for an empty or invalid batch.
        if let Some(challenge) = &mut t.practice {
            return challenge.sample(&args);
        }
        if args.get("actions").is_some() {
            return Err("工具参数超出范围".into());
        }
    }
    match name {
        "open" => {
            let mut list = tools();
            if let Some(all) = list.as_array_mut() {
                scope_task_tools(all, t.practice.is_some(), t.can_capture(), t.has_usb());
                if t.lab_only() {
                    all.retain(|tool| {
                        matches!(
                            tool["function"]["name"].as_str(),
                            Some("inspect" | "cycleLab")
                        )
                    });
                }
            }
            return Ok(json!({"device":t.inspect(),"tools":list}));
        }
        "inspect" => return Ok(t.inspect()),
        "cycleLab" => return t.cycle_lab(&args),
        "capture" => {
            let mut args = args;
            if let Some(note) = args["label"].as_str() {
                args["label"] = json!(format!("AI · {note}"));
            }
            return t.capture(&args);
        }
        "status" => {
            let mut status = t.view();
            status.as_object_mut().unwrap().remove("reportOptions");
            status.as_object_mut().unwrap().remove("usb");
            hide_ranking_values(&mut status["tested"]);
            return Ok(status);
        }
        "compare" => return Ok(t.compare()),
        "candidates" => return Ok(t.candidates()),
        "diff" => return Ok(t.diff()),
        "audit" => return Ok(t.audit()),
        "schema" if t.practice.is_some() => return Ok(practice::schema(t.guide)),
        "schema" => return Ok(tools::schema(t.guide)),
        "template" => return t.template(&args),
        "compose" => return t.compose(&args),
        "replay" => return t.replay(&args),
        "validate" => return t.validated(&args),
        "test" if t.practice.is_some() => return t.grade(),
        "test" if has_query(&t.draft.profile) => return Ok(t.query_test_status()),
        "sample" | "propose" | "test" => {}
        _ => return Err("工具未开放".into()),
    }
    if t.remaining == 0 {
        return Err("本次工具次数已用完，请重新授权。".into());
    }
    t.remaining -= 1;
    let result = match name {
        "sample" | "test" => {
            if t.remaining < 16 {
                return Err("本次试读次数已达上限".into());
            }
            t.check_device()?;
            if name == "sample" {
                t.sample(None)
            } else {
                t.read(false, &Value::Null).map(|mut reading| {
                    hide_ranking_values(&mut reading);
                    reading
                })
            }
        }
        _ => t.propose(&args),
    };
    if let Err(e) = &result {
        t.log(e.clone());
    }
    t.save()?;
    result
}

impl Task {
    fn compare_reference(
        &mut self,
        pct: u64,
        component: &str,
        components: &[String],
        kind: Option<&str>,
    ) -> Result<()> {
        if !(1..=100).contains(&pct) {
            return Err("参考电量需在 1 到 100 之间".into());
        }
        // A failed comparison must never leave the last reading approvable.
        self.test = Value::Null;
        self.check_device()?;
        self.sample(Some(Reference {
            percent: pct,
            component,
            components,
            kind,
        }))?;
        if !components.is_empty() {
            self.watching = None;
        }
        self.draft.profile = Value::Null;
        self.draft.evidence.clear();
        if let Some(p) = self.matched() {
            self.watching = None;
            let evidence = if components.is_empty() {
                "同一设备多次参考电量变化，仅此字段匹配"
            } else {
                "每个部件至少两次不同参考电量，在同一接口中分别找到唯一字段"
            };
            self.propose(&json!({"profile":p,"evidence":evidence}))?;
            // Preserve all successful per-part comparisons even if the final
            // verification cannot contact the receiver. Test state is never saved.
            self.save()?;
            let reading = self.read(false, &Value::Null)?;
            let matches = if components.is_empty() {
                reading["percent"] == pct
            } else {
                reading["batteries"].as_array().is_some_and(|v| {
                    v.iter().any(|p| {
                        p["name"] == component && p["online"] == true && p["percent"] == pct
                    })
                })
            };
            if !matches {
                self.test = Value::Null;
                return Err("复核值与参考值不一致，请检查所选设备。".into());
            }
        } else {
            self.log("暂时不能确定唯一字段，等待电量发生变化。");
        }
        Ok(())
    }
}
fn open_command(exe: &str, token: &str) -> String {
    let quoted = exe.replace('\'', "''");
    format!("& '{quoted}' assist open {token} --json | Out-String")
}

fn client_prompt(locale: &str, exe: &str, token: &str) -> String {
    let command = open_command(exe, token);
    if crate::localize::is_traditional(locale) {
        format!(
            "請用 BatteryHub 驗證已授權裝置各部件的電量和運作狀態。若已連線 BatteryHub MCP，先呼叫 inspect，每次呼叫都帶 task={token}。否則在本機 PowerShell 執行下列指令。\n{command}\n請依 inspect.guide 或 device.guide 操作，先檢查 notes、candidate、evidence 和 tested。若有 live.usb，先依指南用 usbCapture 觀察廠商軟體自動輪詢或開啟裝置頁時的通訊，無需手動重新整理。先看 live.usb.analysis，多條查詢核對 cycles、動態參數 dependencies、工作階段和分支 flows 和重播的 incompleteReasons，依 next 建議選擇對照操作，證據不足時不要猜測。若 inspect.live 存在，先看 live.captures 和 live.analysis。依實際單位比對百分比、格數、狀態或電壓，不猜測未觀察的欄位。僅在 live.canCapture 為 true 時用 capture 重複讀取。否則查看已確認的查詢回覆，缺少時請我在桌面核對並試讀。比對狀態變化，產生設定並優先用 replay 的 observed 模式核對本次擷取，保留新讀數獨立驗證。可組合同一介面的多份報告。廠商 query 只可依據已確認的查詢協定提交，由我在 BatteryHub 中核對並試讀，請勿自行傳送。命令列後續將 open 換成工具名稱，有參數時加 --stdin 並輸入單行 UTF-8 JSON。工作碼自建立起 30 分鐘有效，僅限本機使用。請用繁體中文說明實測結果或缺少的依據，由我確認啟用。"
        )
    } else if crate::localize::is_chinese(locale) {
        format!(
            "请用 BatteryHub 验证已授权设备各部件的电量和工作状态。若已连接 BatteryHub MCP，先调用 inspect，每次调用都带 task={token}。否则在本机 PowerShell 执行下列命令。\n{command}\n请按 inspect.guide 或 device.guide 操作，先核对 notes、candidate、evidence 和 tested。若有 live.usb，先按指南用 usbCapture 观察厂商软件自动轮询或打开设备页时的通信，无需手动刷新。先看 live.usb.analysis，多条查询核对 cycles、动态参数 dependencies、会话和分支 flows 和回放的 incompleteReasons，按 next 建议选择对照操作，证据不足时不要猜测。若 inspect.live 存在，先看 live.captures 和 live.analysis。按实际单位对照百分比、格数、状态或电压，不猜测未观察的字段。仅在 live.canCapture 为 true 时用 capture 重复读取。否则查看已确认的查询回包，缺少时请我在桌面核对并试读。对比状态变化，生成配置并优先用 replay 的 observed 模式核对本次采集，保留新读数独立验证。可组合同一接口的多份报告。厂商 query 只可依据已确认的查询协议提交，由我在 BatteryHub 中核对并试读，请勿自行发送。命令行后续将 open 换成工具名，有参数时加 --stdin 并输入单行 UTF-8 JSON。任务码自创建起 30 分钟有效，仅限本机使用。请用中文说明实测结果或缺少的依据，由我确认启用。"
        )
    } else {
        format!(
            "Help me verify battery readings and operating status for each authorized part in BatteryHub. If BatteryHub MCP is connected, call inspect first and include task={token} on every call. Otherwise run this local PowerShell command.\n{command}\nFollow inspect.guide or device.guide. Check notes, candidate, evidence and tested first. With live.usb use usbCapture to observe automatic polling or opening the device page. No refresh button is needed. For multiple queries check live.usb.analysis.cycles, dependencies, flows and replay incompleteReasons. Use live.usb.analysis and its next step to request independent controls. Do not guess missing fields. When inspect.live is present, review live.captures and live.analysis. Compare percentages, bars, states or voltage in their observed units. Leave unverified fields out. Use capture for repeat reads only when live.canCapture is true. Otherwise check the replies from reviewed queries and ask me to review and test in the app if missing. Compare state changes, draft a profile and prefer replay observed mode for this session. Hold out a new reading for independent verification. Combine reports on one collection if needed. Only propose a documented or corroborated battery query. Leave its review and test to me in BatteryHub. Never send it yourself. For CLI calls replace open with the tool name and add --stdin for one UTF-8 JSON line of arguments. The task is local and expires 30 minutes after creation. Report measured results or missing evidence. Leave activation to me."
        )
    }
}

fn external(t: &mut Task, locale: &str) -> Result<Value> {
    t.authorize_sink(false)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !t.external {
        bridge::start(t.id.clone())?;
        t.external = true;
        t.log("本机客户端可接手，授权在任务创建 30 分钟后失效");
    }
    t.localize(locale);
    let text = if t.practice.is_some() {
        practice::prompt(locale, &exe.to_string_lossy(), &t.id)
    } else if t.lab_only() {
        let cmd = open_command(&exe.to_string_lossy(), &t.id);
        let token = &t.id;
        if crate::localize::is_traditional(locale) {
            format!(
                "只做 BatteryHub 多查詢模擬。MCP 每次帶 task={token}，先呼叫 inspect。若無 MCP，請在本機 PowerShell 執行下列指令。\n{cmd}\n依 guide 呼叫 cycleLab 分析樣本，再用 cycleLab 提交 profile，回報隱藏測試結果。命令列將 open 換成 cycleLab，提交時加 --stdin 並傳入單行 JSON。不要操作真實裝置。"
            )
        } else if locale.starts_with("zh") {
            format!(
                "只做 BatteryHub 多查询模拟。MCP 每次带 task={token}，先调用 inspect。若无 MCP，请在本机 PowerShell 执行下列命令。\n{cmd}\n按 guide 用 cycleLab 分析样本，再用 cycleLab 提交 profile，报告隐藏测试结果。命令行将 open 换成 cycleLab，提交时加 --stdin 并传入单行 JSON。不要操作真实设备。"
            )
        } else {
            format!(
                "Run only the BatteryHub multi-query simulation. Call inspect first with task={token} on every MCP call, or run this local PowerShell command.\n{cmd}\nFollow the guide. Analyze cycleLab samples and submit the profile to cycleLab for hidden tests. Report the score. For CLI replace open with cycleLab and add --stdin with one JSON line for grading. Do not operate real hardware."
            )
        }
    } else {
        client_prompt(locale, &exe.to_string_lossy(), &t.id)
    };
    Ok(
        json!({"prompt":text,"config":{"mcpServers":{"batteryhub":{"command":exe,"args":["mcp","--stdio"]}}}}),
    )
}

fn start(d: Value, resume: bool) -> Result<Value> {
    let mut slot = guard()?;
    if slot.as_ref().is_some_and(|t| t.created.elapsed() < TTL) {
        return Err("请先结束当前任务".into());
    }
    let mut draft = if resume {
        load().ok_or("没有可恢复的近七天任务")?
    } else {
        Draft {
            component_kind: tools::part_kind(&d)?.map(str::to_owned),
            ..Draft::default()
        }
    };
    let source = if resume { &draft.target } else { &d };
    let req = json!({"vid":source["vid"],"pid":source["pid"]});
    let info = custom::command("inspect", req.clone())?;
    match info["status"].as_str() {
        Some("standard" | "builtin") => {
            return Err("系统或内置驱动已管理此设备，请查看设备总览。".into());
        }
        Some("ambiguous") => return Err("请暂时断开其他同型号设备后重试。".into()),
        Some("personal") => return Err("已有个人规则，请在设备列表管理。".into()),
        _ => (),
    }
    if reports(&info).is_empty() {
        return Err("没有符合要求的只读接口。".into());
    }
    if resume
        && (info["reports"] != draft.target["reports"] || info["name"] != draft.target["name"])
    {
        return Err("设备特征不再匹配，无法恢复。".into());
    }
    draft.target = info;
    let mut task = Task::new(draft)?;
    task.log("已检查系统、内置驱动和本地设备库");
    if resume {
        task.log("已恢复进度，启用前需要重新试读");
    } else {
        let auto = custom::command("auto", req)?;
        if auto["matched"] == true {
            task.log("已匹配官方设备库，软件会自动监测。");
            return Ok(
                json!({"official":true,"percent":auto["percent"],"level":auto["level"],"batteries":auto["batteries"]}),
            );
        }
        if task.draft.target["canSample"] == false {
            task.log("此接口不支持直接采样，请授权观察厂商通信。");
        } else {
            match task.sample(None) {
                Ok(sample)
                    if sample["truncated"] != true
                        && sample["fields"].as_array().is_some_and(|v| v.len() == 1) =>
                {
                    let hint = json!({
                        "index": 0,
                        "evidence": "仅发现一个声明为百分比的字段，请对照设备或厂商软件确认。"
                    });
                    let check = task
                        .propose(&hint)
                        .and_then(|_| task.read(false, &Value::Null));
                    if let Err(e) = check {
                        task.log(e);
                    }
                }
                Ok(_) => {}
                Err(e) => task.log(e),
            }
        }
    }
    task.save()?;
    let view = task.view();
    *slot = Some(task);
    Ok(view)
}
pub fn command(action: &str, data: Value, locale: &str) -> Result<Value> {
    match action {
        "practice" => {
            let mut slot = guard()?;
            if slot.as_ref().is_some_and(|t| t.created.elapsed() < TTL) {
                return Err("请先结束当前任务".into());
            }
            let t = practice::task(locale)?;
            let view = t.view();
            *slot = Some(t);
            return Ok(view);
        }
        "usbCapture" => return live::usb_capture(None, data),
        "start" | "resume" => return start(data, action == "resume"),
        "state" => {
            let mut slot = guard()?;
            if slot
                .as_ref()
                .is_some_and(|task| task.created.elapsed() >= TTL)
            {
                *slot = None;
                crate::ai::cancel();
            }
            return Ok(match slot.as_mut() {
                Some(t) if t.created.elapsed() < TTL => {
                    t.localize(locale);
                    t.view()
                }
                _ => json!({"active":false,"pending":load().map(|d|d.target["name"].clone())}),
            });
        }
        "cancel" | "pause" => {
            let mut slot = guard()?;
            let practicing = slot.as_ref().is_some_and(|t| t.practice.is_some());
            if data["practice"] == true && !practicing {
                return Ok(Value::Null);
            }
            if practicing && action == "pause" {
                return Err(practice::ISOLATED.into());
            }
            crate::ai::cancel();
            if practicing {
                *slot = None;
                return Ok(Value::Null);
            }
            if action == "pause" {
                if let Some(t) = slot.as_mut() {
                    if data.get("text").is_some() {
                        t.set_notes(&data)?;
                    }
                    t.save()?;
                }
            } else {
                forget()
            }
            *slot = None;
            return Ok(Value::Null);
        }
        "ai" => {
            let (token, context) = {
                let mut slot = guard()?;
                let t = active(&mut slot)?;
                t.localize(locale);
                t.authorize_sink(true)?;
                t.reply.clear();
                t.log("正在调用已配置的模型");
                (t.id.clone(), t.inspect())
            };
            let mut context = context;
            context["language"] = json!(locale);
            let reply = crate::ai::run(&token, context);
            let mut slot = guard()?;
            let t = active(&mut slot)?;
            if t.id != token {
                return Err("任务已切换".into());
            }
            t.reply = match reply {
                Ok(v) => v,
                Err(e) => {
                    t.log(e.clone());
                    return Err(e);
                }
            };
            return Ok(t.view());
        }
        _ => {}
    }
    let mut slot = guard()?;
    let t = active(&mut slot)?;
    if t.practice.is_some() {
        match action {
            "check" => {
                t.grade()?;
            }
            "external" => return external(t, locale),
            _ => return Err(practice::ISOLATED.into()),
        }
        return Ok(t.view());
    }
    match action {
        "grantCapture" => {
            t.grant_capture(&data)?;
            return Ok(t.view());
        }
        "revokeCapture" => {
            t.revoke_capture()?;
            return Ok(t.view());
        }
        "capture" => {
            t.capture(&json!({"label":data.get("label").cloned().unwrap_or(json!(""))}))?;
            return Ok(t.view());
        }
        "external" => {
            t.authorize_sink(false)?;
            if data.get("text").is_some() {
                t.set_notes(&data)?;
                t.save()?;
            }
            return external(t, locale);
        }
        "notes" => t.set_notes(&data)?,

        "reference" => {
            let (component, components) = workbench::selection(&data)?;
            t.compare_reference(
                data["percent"].as_u64().ok_or("请输入参考电量")?,
                &component,
                &components,
                tools::part_kind(&data)?,
            )?;
        }
        "watch" => {
            if t.draft.target["canSample"] == false {
                return Err("此接口不支持直接采样，请授权观察厂商通信。".into());
            }
            if t.live.is_some() {
                return Err("请先撤销当前完整报告授权。".into());
            }
            let token = t.id.clone();
            drop(slot);
            return reference::begin(token, tools::part_kind(&data)?.map(str::to_owned));
        }
        "unwatch" => {
            t.watching = None;
            t.log("已停止窗口比对");
        }
        "retry" => {
            if !t.allows_query(&data) {
                return Err("请在桌面核对并确认当前厂商查询指令".into());
            }
            t.check_device()?;
            t.read(false, &data)?;
        }
        "approve" => {
            if !t.confirmed(&data) {
                return Err("候选结果已变化，请重新核对。".into());
            }
            t.check_device()?;
            let value = t.read(true, &data)?;
            *slot = None;
            forget();
            return Ok(value);
        }
        _ => return Err("未知的设备任务操作".into()),
    }
    t.save()?;
    Ok(t.view())
}

#[cfg(test)]
mod matching_tests {
    use super::*;

    #[test]
    fn client_prompts_follow_the_ui_language_and_preserve_the_same_task() {
        let exe = r"C:\O'Brien\App\BatteryHub.exe";
        let token = "123456789abcdef0".repeat(3);
        let english = client_prompt("en", exe, &token);
        assert!(english.starts_with("Help me"));
        for locale in crate::localize::languages().iter().map(|v| v.0).chain([
            "zh",
            "zh-HK",
            "ZH_Hant",
            "zh-Hans-SG",
            "en-GB",
            "custom",
            "zhx",
        ]) {
            let text = client_prompt(locale, exe, &token);
            match locale {
                "zh-TW" | "zh-HK" | "ZH_Hant" => assert!(text.starts_with("請")),
                "zh-CN" | "zh" | "zh-Hans-SG" => assert!(text.starts_with("请")),
                _ => assert_eq!(text, english),
            }
            assert_eq!(text.matches(&token).count(), 2);
            assert_eq!(
                text.lines().nth(1).unwrap(),
                format!(
                    "& 'C:\\O''Brien\\App\\BatteryHub.exe' assist open {token} --json | Out-String"
                )
            );
            for term in [
                "inspect.live",
                "live.canCapture",
                "usbCapture",
                "capture",
                "notes",
                "tested",
                "evidence",
                "inspect.guide",
                "device.guide",
                "--stdin",
                "task=",
                "30",
                "query",
            ] {
                assert!(text.contains(term), "{locale} missing {term}");
            }
            let guide = recognition_guide(locale);
            assert!(
                !text.contains(guide),
                "the handoff should not carry a copy of the operating manual"
            );
            for term in [
                "sample",
                "compare",
                "validate",
                "propose",
                "evidence",
                "test",
                "schema",
                "diff",
                "template",
                "compose",
                "candidates",
                "audit",
                "replay",
                "components",
                "offsets",
                "componentKind",
                "source.batteries[]",
                "bars",
                "state",
                "estimate",
                "expect.level",
                "expect.batteries[].status",
                "usbCapture",
                "query.bytes",
                "source.reports",
                "reportIndices",
                "requiresConfirmation",
                "frames[].hex",
                "analysis",
                "stop",
            ] {
                assert!(guide.contains(term), "{locale} missing {term}");
            }
        }
    }

    fn source(offset: u16, mask: u8) -> Value {
        json!({"type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
               "reportId":1,"length":4,"offset":offset,"mask":mask,"min":0,"max":100,"prefix":[]})
    }

    fn frame(percent: u8, sources: Vec<Value>) -> Value {
        json!({"percent":percent,"sources":sources,"truncated":false})
    }

    #[test]
    fn unique_requires_two_different_readings_and_a_single_surviving_field() {
        let a = source(1, 255);
        let b = source(2, 255);
        let first = frame(70, vec![a.clone(), b.clone()]);
        let next = frame(68, vec![b.clone(), a.clone()]);
        assert!(unique(&[]).is_none());
        assert!(unique(std::slice::from_ref(&first)).is_none());
        assert!(unique(&[first.clone(), frame(70, vec![b.clone()])]).is_none());
        assert!(unique(&[first.clone(), next.clone()]).is_none());
        assert!(unique(&[first.clone(), frame(68, vec![])]).is_none());
        assert_eq!(unique(&[first, next, frame(65, vec![b.clone()])]), Some(b));
    }

    #[test]
    fn changing_high_bit_is_ignored_in_either_order_and_truncation_blocks_selection() {
        let normal = frame(83, vec![source(2, 255)]);
        let flagged = frame(80, vec![source(2, 127)]);
        for (a, b) in [(normal.clone(), flagged.clone()), (flagged, normal)] {
            assert_eq!(unique(&[a.clone(), b.clone()]), Some(source(2, 127)));
            let mut partial = b.clone();
            partial["truncated"] = json!(true);
            assert!(unique(&[a.clone(), partial.clone()]).is_none());
            assert!(unique(&[partial, a]).is_none());
        }
    }

    #[test]
    fn report_and_product_identity_are_required_even_with_the_same_offset() {
        let original = source(2, 255);
        let target = json!({"vid":4660,"pid":43981,"reports":[original]});
        assert!(fits(&target, &original));
        assert!(!fits(
            &json!({"vid":4660,"pid":43981,"reports":[]}),
            &original
        ));
        for (key, value) in [
            ("vid", json!(1)),
            ("pid", json!(2)),
            ("usagePage", json!(65281)),
            ("usage", json!(2)),
            ("type", json!("input")),
            ("length", json!(5)),
            ("reportId", json!(2)),
        ] {
            let mut changed = original.clone();
            changed[key] = value;
            assert!(!fits(&target, &changed), "{key}");
            assert!(
                unique(&[frame(88, vec![original.clone()]), frame(87, vec![changed])]).is_none(),
                "{key}"
            );
        }
        assert!(unique(&[frame(88, vec![original]), frame(87, vec![source(3, 255)])]).is_none());
    }

    #[test]
    fn no_prefilled_receiver_query_and_explicit_profile_replays() {
        let p: Value =
            serde_json::from_str(include_str!("../../docs/custom-device.lark-a2.json")).unwrap();
        let target = json!({"vid":13639,"pid":1041,"name":"USB","reports":[
            {"type":"input","vid":13639,"pid":1041,"usagePage":65424,"usage":1,"reportId":85,"length":64,
             "outputIds":[85],"outputLength":64}
        ]});
        let mut t = Task::new(Draft {
            target: target.clone(),
            ..Default::default()
        })
        .unwrap();
        assert!(t.inspect()["candidate"].is_null());
        assert!(t.inspect()["ruleExample"]["source"]["query"].is_null());
        assert!(!t.inspect().to_string().contains("HEART_GET"));
        t.propose(&json!({"profile":p,"evidence":"explicitly supplied in this regression test"}))
            .unwrap();
        assert_eq!(t.view()["requiresConfirmation"], true);
        assert!(t.inspect()["tested"].is_null());
        assert!(!t.allows_query(&json!({})));
        let mut frame = [0u8; 64];
        frame[..11].copy_from_slice(&[85, 187, 221, 16, 128, 0, 16, 1, 0, 96, 0]);
        let hex = frame.iter().map(|b| format!("{b:02X}")).collect::<String>();
        let replay = t
            .replay(
                &json!({"profile":p,"frames":[{"hex":hex,"expect":{"percent":96,"batteries":[
                    {"name":"TX1","online":true,"percent":96},{"name":"TX2","online":false}
                ]}}]}),
            )
            .unwrap();
        assert_eq!(replay["hardwareRead"], false);
        assert_eq!(replay["results"][0]["matches"], true);
        assert!(t.test.is_null());
        let mut wrong = target;
        wrong["reports"][0]["outputIds"] = json!([84]);
        assert!(!fits(&wrong, &p["source"]));
        let mut invalid = p;
        invalid["source"]["query"]["bytes"][3] = json!(17);
        assert!(t.validated(&json!({"profile":invalid})).is_err());
    }

    #[test]
    fn notes_preserve_entire_examples_and_refuse_overflow_without_replacing_them() {
        let mut t = Task::new(Draft::default()).unwrap();
        let text = format!("{}📎", "样".repeat(MAX_NOTES - 1));
        t.set_notes(&json!({"text":text})).unwrap();
        assert_eq!(t.inspect()["notes"], text);
        assert!(t.set_notes(&json!({"text":format!("{text}a")})).is_err());
        assert!(t.set_notes(&json!({"text":1})).is_err());
        assert_eq!(t.draft.notes, text);
        t.set_notes(&json!({"text":""})).unwrap();
        assert_eq!(t.inspect()["notes"], "");
    }

    #[test]
    fn inspect_shows_the_last_trial_and_resubmitting_the_same_rule_preserves_it() {
        let field = source(2, 255);
        let mut t = Task::new(Draft {
            target: json!({"name":"Mouse","vid":4660,"pid":43981,"reports":[field]}),
            ..Default::default()
        })
        .unwrap();
        let mut p = example(&t.draft.target, None);
        let args = json!({"profile":p,"evidence":"device protocol"});
        t.propose(&args).unwrap();
        t.test = json!({"percent":32,"level":"1/3","batteries":[{"name":"A","level":"1/3","percent":32}]});
        t.propose(&args).unwrap();
        let d = t.inspect();
        assert_eq!(d["evidence"], "device protocol");
        assert_eq!(d["tested"]["level"], "1/3");
        assert!(d["tested"].get("percent").is_none());
        assert!(d["tested"]["batteries"][0].get("percent").is_none());
        assert_eq!(t.test["percent"], 32);
        p["name"] = json!("Renamed");
        t.propose(&json!({"profile":p,"evidence":"corrected target"}))
            .unwrap();
        assert!(t.inspect()["tested"].is_null());
    }

    #[test]
    fn device_name_hints_distinguish_microphones_and_headphones_from_phones() {
        for (name, expected) in [
            ("Travel Keyboard", "keyboard"),
            ("游戏鼠标", "mouse"),
            ("Wireless Headphones", "headset"),
            ("Gamepad", "gamepad"),
            ("Microphone", "microphone"),
            ("Mic RX", "microphone"),
            ("Earphones", "headset"),
            ("Controller", "gamepad"),
            ("Dynamic Mouse", "mouse"),
            ("无线麦克风", "microphone"),
            ("Speakerphone", "speaker"),
            ("音箱", "speaker"),
            ("iPhone", "phone"),
            ("手機", "phone"),
            ("USB HID", "other"),
        ] {
            assert_eq!(kind(name), expected, "{name}");
        }
        assert!(tools::part_kind(&json!({"kind":"not-a-device"})).is_err());
        assert!(tools::part_kind(&json!({"kind":false})).is_err());
    }

    #[test]
    fn proposal_checks_evidence_and_replaces_previous_test_without_any_io() {
        let field = source(2, 255);
        let draft = Draft {
            target: json!({"name":"Test Mouse","vid":4660,"pid":43981,"reports":[field]}),
            sample: json!({"fields":[{"source":field,"percent":60}]}),
            ..Default::default()
        };
        let mut task = Task::new(draft).unwrap();
        assert!(task.propose(&json!({"index":0})).is_err());
        assert!(task.validated(&json!({"index":1})).is_err());
        let mut p = example(&task.draft.target, None);
        p["source"]["pid"] = json!(43982);
        assert!(task.validated(&json!({"profile":p})).is_err());
        task.test = json!({"percent":91});
        let candidate = task
            .propose(&json!({"index":0,"evidence":"documented status field"}))
            .unwrap();
        assert_eq!(candidate["source"], field);
        assert_eq!(candidate["kind"], "mouse");
        assert!(task.test.is_null());
    }
}
