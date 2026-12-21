//! An unknown, memory-only receiver. No protocol, answer or exam frames
//! travel to the agent. Practice tools cannot call the HID sampler.
mod receiver;
use super::*;
use receiver::{ACTIONS, Receiver};

pub(super) const TOOLS: &[&str] = &[
    "inspect", "status", "schema", "sample", "validate", "replay", "propose", "test",
];
pub(super) const ISOLATED: &str = "未知设备挑战仅允许模拟采样，不能操作真实设备。";
const HISTORY: usize = 64;
const BATCH: usize = 16;

pub(super) struct Practice {
    receiver: Receiver,
    captures: Vec<Value>,
    pub(super) exercise: Value,
}

pub(super) fn actions() -> Value {
    json!({"type":"array","minItems":1,"maxItems":BATCH,
        "description":"Only for practice=true. Start each experiment from the same baseline. Repeat observe to identify unrelated changes. Never pass actions on a hardware task.",
        "items":{"type":"string","enum":ACTIONS}})
}

pub(super) fn valid_actions(actions: &Value) -> bool {
    actions.as_array().is_some_and(|items| {
        (1..=BATCH).contains(&items.len())
            && items
                .iter()
                .all(|item| item.as_str().is_some_and(|name| ACTIONS.contains(&name)))
    })
}

impl Practice {
    pub(super) fn ready(&self) -> bool {
        ACTIONS
            .iter()
            .all(|action| self.captures.iter().any(|row| row["action"] == *action))
    }

    pub(super) fn sample(&mut self, args: &Value) -> Result<Value> {
        let actions = args
            .get("actions")
            .cloned()
            .unwrap_or_else(|| json!(["observe"]));
        if !valid_actions(&actions) {
            return Err("工具参数超出范围".into());
        }
        let requested = actions.as_array().unwrap();
        let discard = (self.captures.len() + requested.len()).saturating_sub(HISTORY);
        self.captures.drain(..discard);
        let start = self.captures.len();
        for action in requested {
            self.captures
                .push(self.receiver.capture(action.as_str().unwrap()));
        }
        Ok(json!({"practice":true,"hardwareRead":false,"captures":&self.captures[start..]}))
    }
}

pub(super) fn task(locale: &str) -> Result<Task> {
    let receiver = Receiver::new()?;
    let mut task = Task::new(Draft {
        target: receiver.descriptor(),
        components: vec!["Keyboard".into(), "Mouse".into()],
        component_kind: Some("other".into()),
        ..Default::default()
    })?;
    task.practice = Some(Practice {
        receiver,
        captures: vec![],
        exercise: Value::Null,
    });
    task.guide = recognition_guide(locale);
    Ok(task)
}

// Keep CLI, scoped schema requests and model tools on the same passive subset.
fn passive_profile(profile: &mut Value) {
    for path in [
        "/properties/source/properties",
        "/properties/source/properties/reports/items/properties",
    ] {
        if let Some(fields) = profile.pointer_mut(path).and_then(Value::as_object_mut) {
            fields.remove("query");
        }
    }
}

pub(super) fn schema(guide: &str) -> Value {
    let mut result = tools::schema(guide);
    passive_profile(&mut result["profile"]);
    result.as_object_mut().unwrap().remove("query");
    result["confirmation"] = json!(
        "Synthetic cases only. Validate, replay and propose. Use test to check exercise.passed. Never send queries or enable monitoring."
    );
    result
}

pub(super) fn scope_practice_tools(schemas: &mut Vec<Value>) {
    schemas.retain(|tool| {
        tool["function"]["name"]
            .as_str()
            .is_some_and(|name| TOOLS.contains(&name))
    });
    for tool in schemas {
        let f = &mut tool["function"];
        if let Some(profile) = f.pointer_mut("/parameters/properties/profile") {
            passive_profile(profile);
        }
        let description = match f["name"].as_str() {
            Some("replay") => {
                f["parameters"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("observed");
                f["parameters"]["required"] = json!(["profile", "frames"]);
                "Decode up to eight synthetic frames in profile order. No hardware."
            }
            Some("propose") => {
                "Submit a passive profile with evidence from all experiments. No commands."
            }
            Some("sample") => {
                "Capture requested synthetic experiments. The hex array follows inspect.reports order and includes IDs. No hardware."
            }
            Some("test") => {
                "Score the proposed practice profile against all synthetic cases. No device access. Check exercise.passed and exercise.cases."
            }
            Some("status") => "Review the captures, proposed profile and exercise results.",
            Some("schema") => "Get the passive practice profile schema and report references.",
            _ => continue,
        };
        f["description"] = json!(description);
    }
}

impl Task {
    pub(super) fn localize(&mut self, locale: &str) {
        self.guide = recognition_guide(locale);
    }

    pub(super) fn with_exercise(&self, mut data: Value) -> Value {
        if let Some(p) = &self.practice {
            data["practice"] = json!(true);
            data["actions"] = json!(ACTIONS);
            data["captures"] = json!(p.captures);
            data["samples"] = json!(p.captures.len());
            data["exercise"] = p.exercise.clone();
            data["hardwareRead"] = json!(false);
        }
        data
    }

    pub(super) fn grade(&mut self) -> Result<Value> {
        if self.draft.profile.is_null() {
            return Err("还没有候选规则".into());
        }
        let trials = self.practice.as_mut().ok_or(ISOLATED)?.receiver.exam()?;
        let frames = trials
            .iter()
            .map(|trial| {
                // The profile may choose either descriptor as its primary report.
                let packets = profile_reports(&self.draft.profile["source"])
                    .map(|report| &trial.packets[usize::from(report["type"] == "feature")])
                    .collect::<Vec<_>>();
                json!({"hex": packets, "expect":trial.expected})
            })
            .collect::<Vec<_>>();
        let result = self.replay(&json!({"profile":self.draft.profile,"frames":frames}))?;
        let cases = trials.iter().enumerate().map(|(i,case)| {
            let r = &result["results"][i];
            let actual = if r["decoded"] == true {
                let mut reading = json!({"charging": r["charging"], "batteries": r["batteries"]});
                let unit = if r["level"].is_string() { "level" } else { "percent" };
                reading[unit] = r[unit].clone();
                reading
            } else {
                Value::Null
            };
            json!({"id": case.id, "expected": case.expected, "actual": actual, "matched": r["matches"] == true})
        }).collect::<Vec<_>>();
        let passed = cases.iter().all(|c| c["matched"] == true);
        let exercise = json!({"passed":passed,"cases":cases});
        self.practice.as_mut().ok_or(ISOLATED)?.exercise = exercise.clone();
        Ok(json!({"practice":true,"hardwareRead":false,"exercise":exercise}))
    }
}

pub(super) fn prompt(locale: &str, exe: &str, token: &str) -> String {
    let command = open_command(exe, token);
    let (instructions, usage) = if crate::localize::is_traditional(locale) {
        (
            "請完成 BatteryHub 未知裝置挑戰。用 MCP 先呼叫 inspect，或執行下方 PowerShell 命令。確認 practice=true，依 guide 操作。只用 BatteryHub 工具主動 sample 擷取模擬資料、做對照實驗、推斷協定。自行撰寫設定，validate、replay、propose 後用 test 驗證隱藏情境。用繁體中文說明證據、結果及不確定之處。禁止讀取程式碼、檔案或操作硬體。",
            "MCP 每次呼叫帶上方工作碼。命令列將 open 換成工具名。有參數時加 --stdin 並輸入單行 UTF-8 JSON。每次 sample 最多 16 組，replay 最多 8 組。",
        )
    } else if crate::localize::is_chinese(locale) {
        (
            "请完成 BatteryHub 未知设备挑战。使用 MCP 时先调用 inspect，或运行下方 PowerShell 命令。确认 practice=true，按 guide 操作。只用 BatteryHub 工具主动 sample 抓取模拟数据、做对照实验、推断协议。自行编写配置，validate、replay、propose 后用 test 验证隐藏场景。用中文说明依据、结果和不确定之处。禁止读取源码、文件或操作硬件。",
            "每次调用 MCP 都带上方任务码。命令行将 open 换成工具名。有参数时加 --stdin 并输入单行 UTF-8 JSON。每次 sample 最多 16 组，replay 最多 8 组。",
        )
    } else {
        (
            "Complete the BatteryHub unknown device challenge. Start with MCP inspect or the PowerShell command below. Confirm practice=true and follow guide. Use BatteryHub tools only. Call sample to capture synthetic reports, run controlled experiments and infer the protocol. Write a profile, validate, replay, propose and test against hidden cases. Explain evidence, results and uncertainties. Do not read source code or files or touch hardware.",
            "Pass the task code above on every MCP call. In CLI replace open with the tool name. For arguments add --stdin and pipe a single UTF-8 JSON line. Up to 16 captures per sample and 8 frames per replay.",
        )
    };
    format!("{instructions}\n{command}\nMCP task={token}\n{usage}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_challenges_can_be_solved_from_observations_only() {
        let mut solutions = std::collections::HashSet::new();
        for _ in 0..32 {
            let (initial, mut call) = practice_tools("en");
            let mut list = ACTIONS.to_vec();
            list.push("observe");
            let samples = call("sample", json!({"actions":list})).unwrap();
            let inferred = practice_infer(&initial, &samples["captures"]);
            solutions.insert(inferred["source"]["batteries"].to_string());
            call(
                "propose",
                json!({"profile":inferred,"evidence":"Controlled differences"}),
            )
            .unwrap();
            let scored = call("test", json!({})).unwrap();
            assert_eq!(scored["exercise"]["passed"], true);
            assert!(!scored.to_string().contains("\"hex\""));
            let after = call("inspect", json!({})).unwrap();
            assert_eq!(after["captures"], samples["captures"]);
            assert!(after["tested"].is_null());
        }
        assert!(solutions.len() > 1, "layout reused across sessions");
    }

    #[test]
    fn sampling_is_bounded_and_rejects_real_session_interventions() {
        let mut ordinary = Task::new(Draft::default()).unwrap();
        let request = json!({"actions":["keyboardOffline"]});
        assert!(dispatch_tool(&mut ordinary, "sample", request.clone()).is_err());
        assert!(ordinary.view().get("remaining").is_none());
        let real = dispatch_tool(&mut ordinary, "open", json!({})).unwrap();
        let sample = real["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["function"]["name"] == "sample")
            .unwrap();
        assert_eq!(sample["function"]["parameters"]["properties"], json!({}));
        let (_, mut call) = practice_tools("zh-CN");
        for _ in 0..HISTORY / BATCH {
            call("sample", json!({"actions":vec!["observe";BATCH]})).unwrap();
        }
        assert!(call("sample", request).is_ok());
        assert_eq!(
            call("status", json!({})).unwrap()["captures"]
                .as_array()
                .unwrap()
                .len(),
            HISTORY
        );
    }
}
