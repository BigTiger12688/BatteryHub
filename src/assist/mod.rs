//! One local, user-scoped onboarding job. Neither transport can approve a rule.
mod bridge;
mod reference;
mod tools;
mod workbench;
pub use bridge::cli;
pub use tools::{tool_args, tools};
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
    id: String,
    created: Instant,
    draft: Draft,
    test: Value,
    previous: Value,
    log: Vec<String>,
    external: bool,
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
fn fits(target: &Value, src: &Value) -> bool {
    ["vid", "pid"]
        .iter()
        .all(|k| target[k].as_u64().is_some() && target[k] == src[k])
        && reports(target).iter().any(|r| {
            ["type", "usagePage", "usage", "length", "reportId"]
                .iter()
                .all(|k| r[k] == src[k])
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
            id: id()?,
            created: Instant::now(),
            draft,
            test: Value::Null,
            previous: Value::Null,
            log: vec![],
            external: false,
            remaining: 24,
            reply: String::new(),
            watching: None,
        })
    }
    fn save(&mut self) -> Result<()> {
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
    fn view(&self) -> Value {
        json!({"active":self.created.elapsed()<TTL,"remaining":self.remaining,
            "name":self.draft.target["name"],"vid":self.draft.target["vid"],"pid":self.draft.target["pid"],
            "reports":reports(&self.draft.target).len(),
            "samples":self.draft.sample["fields"].as_array().map_or(0,Vec::len),
            "references":self.draft.references.iter().filter(|r|r["component"].as_str().unwrap_or("").is_empty()).map(|r|&r["percent"]).collect::<Vec<_>>(),
            "componentReferences":self.component_references(),"components":self.draft.components,"componentKind":self.draft.component_kind,
            "notes":self.draft.notes,"tested":self.test,"profile":self.draft.profile,
            "evidence":self.draft.evidence,"log":self.log,"external":self.external,"answer":self.reply,
            "watching":self.watching.is_some()})
    }
    fn inspect(&self) -> Value {
        let mut d = self.draft.target.clone();
        d["ruleExample"] = if self.draft.components.is_empty() {
            example(&d, self.draft.component_kind.as_deref())
        } else {
            Value::Null
        };
        d["instructions"] = json!(
            "Example is schema only. Select only evidenced fields. Never invent reference percentages. Unknown vendor commands are unsupported. Use propose with evidence and then test, or describe what information is missing. The desktop user alone can enable."
        );
        d["components"] = json!(self.draft.components);
        d["componentKind"] = json!(self.draft.component_kind);
        d["sample"] = self.draft.sample.clone();
        d["notes"] = json!(self.draft.notes);
        d["candidate"] = self.draft.profile.clone();
        d
    }
    fn sample(&mut self, reference: Option<Reference<'_>>) -> Result<Value> {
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
        let evidence = args["evidence"].as_str().unwrap_or("").trim();
        if !(4..=800).contains(&evidence.chars().count()) {
            return Err("请给出具体的协议或比对依据".into());
        }
        let p = self.validated(args)?;
        self.draft.profile = p.clone();
        self.draft.evidence = evidence.into();
        self.test = Value::Null;
        self.log("已校验候选规则，等待实机试读");
        Ok(p)
    }
    fn confirmed(&self, data: &Value) -> bool {
        !self.test.is_null()
            && data["confirm"] == true
            && data["profile"] == self.draft.profile
            && data["percent"] == self.test["percent"]
            && (!self.draft.profile["source"]["batteries"].is_array()
                || (self.test["batteries"].is_array()
                    && data["batteries"] == self.test["batteries"]))
    }
    fn read(&mut self, approve: bool) -> Result<Value> {
        if self.draft.profile.is_null() {
            return Err("还没有候选规则".into());
        }
        if approve && self.test.is_null() {
            return Err("请先试读并核对电量".into());
        }
        let mut d = self.request();
        d["profile"] = self.draft.profile.clone();
        d["confirm"] = json!(approve);
        self.test = Value::Null;
        let value = custom::command(if approve { "approve" } else { "test" }, d)?;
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
    let mut slot = guard()?;
    let t = active(&mut slot)?;
    if t.id != token {
        return Err("任务编号无效".into());
    }
    if args.to_string().len() > 8192
        || !(tool_args(name, &args) || (name == "open" && args == json!({})))
    {
        return Err("工具参数超出范围".into());
    }
    match name {
        "open" => return Ok(json!({"device":t.inspect(),"tools":tools()})),
        "inspect" => return Ok(t.inspect()),
        "status" => return Ok(t.view()),
        "compare" => return Ok(t.compare()),
        "candidates" => return Ok(t.candidates()),
        "diff" => return Ok(t.diff()),
        "audit" => return Ok(t.audit()),
        "schema" => return Ok(tools::schema()),
        "template" => return t.template(&args),
        "compose" => return t.compose(&args),
        "replay" => return t.replay(&args),
        "validate" => return t.validated(&args),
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
                t.read(false)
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
                "每个部件至少两次不同参考电量，均在同一报告中找到唯一字段"
            };
            self.propose(&json!({"profile":p,"evidence":evidence}))?;
            // Preserve all successful per-part comparisons even if the final
            // verification cannot contact the receiver. Test state is never saved.
            self.save()?;
            let reading = self.read(false)?;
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
fn client_prompt(locale: &str, exe: &str, token: &str) -> String {
    let quoted = exe.replace('\'', "''");
    let command = format!("& '{quoted}' assist open {token} --json | Out-String");
    if crate::localize::is_traditional(locale) {
        format!(
            "請協助我讀取 BatteryHub 目前裝置的電量，僅限這個 30 分鐘的本機工作。如果已設定 BatteryHub MCP，請先呼叫 inspect，將 task 設為 {token}。否則請用 PowerShell 執行以下指令取得裝置資訊與工具清單。\n{command}\n後續指令將 open 換成工具名稱，參數以 UTF-8 JSON 經標準輸入傳入並加上 --stdin。請查閱廠商公開資料及本機介面資訊，用 sample、diff、candidates 和 compare 核對每個部件。保留 inspect.componentKind 指定的整台裝置類型及 1 至 8 個部件的名稱和順序。kind 可為 mouse、keyboard、headset、gamepad、microphone、speaker、phone 或 other。單一鍵盤可以只有一個電量。鍵鼠共用接收器時，只有同一份報告包含兩個電量才能合併。查看 schema，用 template 傳 components 及一一對應的 offsets，或用 compose 組裝同一報告的已知欄位。不要假設部件位置，以 replay 檢查公開範例，試讀後用 audit 核對。範例不算實測。有可靠依據時才使用 validate、propose（附 evidence）和 test。不要直接把 0 到 100 的數字當作電量。若證據不足，請說明還需要什麼資料。僅透過本工作提供的工具讀取裝置，禁止記錄按鍵、傳送廠商指令、變更硬體或修改本機設定。不要上傳工作碼或路徑。請以繁體中文說明結果。最後由我在 BatteryHub 內確認啟用。"
        )
    } else if crate::localize::is_chinese(locale) {
        format!(
            "请帮我完成 BatteryHub 当前设备的电量适配，仅限这个 30 分钟的本机任务。若已接入 BatteryHub MCP，先调用 inspect，task 传 {token}。否则请用 PowerShell 运行下面一行获取设备资料与可用工具。\n{command}\n后续命令将 open 换成工具名，参数以 UTF-8 JSON 通过标准输入传入并追加 --stdin。请查阅厂商公开资料与本机接口特征，用 sample、diff、candidates 和 compare 核对每个部件。保留 inspect.componentKind 指定的整台设备类型及 1 至 8 个部件的名称和顺序。kind 可为 mouse、keyboard、headset、gamepad、microphone、speaker、phone 或 other。单个键盘可以只有一个电量。键鼠共用接收器时，只有同一条报告包含两个电量才能合并。查看 schema，用 template 传 components 及一一对应的 offsets，或用 compose 组装同一报告的已知字段。不要假定部件位置，以 replay 检查公开示例，试读后用 audit 核对。样例不算实测。仅在有可靠依据时用 validate、propose（附 evidence）和 test。不要把 0 到 100 的数字直接判为电量。缺少证据时说明还需哪种参考信息。只通过本任务工具读取设备，不能记录按键、发送厂商命令、更改硬件或修改本机配置。不要上传任务编号或路径。请用中文说明结果。最终由我在 BatteryHub 内确认启用。"
        )
    } else {
        format!(
            "Help me read the battery of the currently selected device in BatteryHub. Use only this 30-minute local task. If BatteryHub MCP is configured, call inspect first with task set to {token}. Otherwise run this line in PowerShell to get the device information and available tools.\n{command}\nFor subsequent calls, replace open with the tool name, append --stdin and pass UTF-8 JSON via standard input. Check public manufacturer documentation and the local interface details. Check each component with sample, diff, candidates and compare. Preserve inspect.componentKind for the whole device and the order of the 1 to 8 selected names. Supported kinds are mouse, keyboard, headset, gamepad, microphone, speaker, phone and other. A keyboard may have one battery. A shared receiver can combine mouse and keyboard levels only if both appear in the same report. Consult schema and pass components and matching offsets to template, or compose confirmed fields from one report. Never assume byte positions. Use replay for public examples and audit the measured result. Examples cannot substitute for evidence. Only with reliable evidence, use validate, propose (include evidence), then test. A number between 0 and 100 alone does not identify a battery reading. If the evidence is insufficient, explain what is missing. Access the device only through these task tools. Do not record keystrokes, send vendor commands, change hardware or local settings, or upload the task ID or path. Summarize the result. I will confirm activation in BatteryHub myself."
        )
    }
}

fn external(t: &mut Task, locale: &str) -> Result<Value> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !t.external {
        bridge::start(t.id.clone())?;
        t.external = true;
        t.log("本机客户端可接手，授权在任务创建 30 分钟后失效");
    }
    let text = client_prompt(locale, &exe.to_string_lossy(), &t.id);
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
                json!({"official":true,"percent":auto["percent"],"batteries":auto["batteries"]}),
            );
        }
        match task.sample(None) {
            Ok(sample)
                if sample["truncated"] != true
                    && sample["fields"].as_array().is_some_and(|v| v.len() == 1) =>
            {
                let hint = json!({
                    "index": 0,
                    "evidence": "仅发现一个声明为百分比的字段，请对照设备或厂商软件确认。"
                });
                let check = task.propose(&hint).and_then(|_| task.read(false));
                if let Err(e) = check {
                    task.log(e);
                }
            }
            Ok(_) => {}
            Err(e) => task.log(e),
        }
    }
    task.save()?;
    let view = task.view();
    *slot = Some(task);
    Ok(view)
}
pub fn command(action: &str, data: Value, locale: &str) -> Result<Value> {
    match action {
        "start" | "resume" => return start(data, action == "resume"),
        "state" => {
            let slot = guard()?;
            return Ok(match slot.as_ref() {
                Some(t) if t.created.elapsed() < TTL => t.view(),
                _ => json!({"active":false,"pending":load().map(|d|d.target["name"].clone())}),
            });
        }
        "cancel" | "pause" => {
            crate::ai::cancel();
            let mut slot = guard()?;
            if action == "pause" {
                if let Some(t) = slot.as_mut() {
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
    match action {
        "external" => return external(t, locale),
        "notes" => {
            t.draft.notes = data["text"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(2000)
                .collect();
        }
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
            let token = t.id.clone();
            drop(slot);
            return reference::begin(token, tools::part_kind(&data)?.map(str::to_owned));
        }
        "unwatch" => {
            t.watching = None;
            t.log("已停止窗口比对");
        }
        "retry" => {
            t.check_device()?;
            t.read(false)?;
        }
        "approve" => {
            if !t.confirmed(&data) {
                return Err("候选结果已变化，请重新核对。".into());
            }
            t.check_device()?;
            let value = t.read(true)?;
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
                "inspect",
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
                "--stdin",
            ]
            .into_iter()
            .chain(tools::KINDS)
            {
                assert!(text.contains(term), "{locale} missing {term}");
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
