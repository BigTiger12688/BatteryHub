//! A memory-only task. Both AI transports use the production profile parser
//! and decoder, with a synthetic descriptor and independently specified answers.
use super::*;

pub(super) const TOOLS: &[&str] = &[
    "inspect", "status", "schema", "validate", "replay", "propose", "test",
];
pub(super) const ISOLATED: &str = "练习仅使用内置样例，不能操作真实设备。";
const REFERENCE: &str = include_str!("../../docs/custom-device.multi-report.json");

pub(super) struct Practice {
    protocol: String,
    pub(super) exercise: Value,
}

struct Case {
    id: &'static str,
    input: &'static str,
    feature: &'static str,
    // Physical expectations, independent of the decoder and reference JSON.
    levels: [i32; 2],
    charging: [bool; 2],
}

const CASES: [Case; 4] = [
    Case {
        id: "both",
        input: "02 A1 4B 21",
        feature: "03 B1 03 02",
        levels: [75, 33],
        charging: [false, true],
    },
    Case {
        id: "mouseOffline",
        input: "02 A1 4B 21",
        feature: "03 B1 01 02",
        levels: [75, -1],
        charging: [false, false],
    },
    Case {
        id: "zero",
        input: "02 A1 00 47",
        feature: "03 B1 03 01",
        levels: [0, 71],
        charging: [true, false],
    },
    Case {
        id: "offline",
        input: "02 A1 0E 63",
        feature: "03 B1 00 03",
        levels: [-1, -1],
        charging: [false, false],
    },
];
impl Case {
    fn expected(&self) -> Value {
        let batteries = [(0, "Keyboard"), (1, "Mouse")].map(|(i, name)| {
            json!({"name":name, "online":self.levels[i]>=0, "percent":self.levels[i],
                "charging":self.charging[i], "muted":false, "full":false})
        });
        let lowest = (0..2)
            .filter(|&i| self.levels[i] >= 0)
            .min_by_key(|&i| self.levels[i]);
        json!({"percent":lowest.map_or(-1,|i| self.levels[i]),
            "charging":lowest.is_some_and(|i|self.charging[i]),"batteries":batteries})
    }

    fn packets(&self, src: &Value) -> Vec<&'static str> {
        profile_reports(src)
            .map(|r| {
                if r["type"] == "input" {
                    self.input
                } else {
                    self.feature
                }
            })
            .collect()
    }
}

fn protocol(locale: &str) -> String {
    let intro = if crate::localize::is_traditional(locale) {
        "模擬鍵鼠接收器。分別讀取 Keyboard 和 Mouse，不傳送指令。\nInput 從 02 A1 開始，第 2、3 位元組分別是鍵盤和滑鼠的電量百分比。報告 ID 在第 0 位元組。\nFeature 從 03 B1 開始，第 2 位元組表示連線，第 3 位元組表示充電。兩者都用遮罩 01 表示鍵盤、02 表示滑鼠。離線時忽略殘留值，連線時 0% 有效。"
    } else if crate::localize::is_chinese(locale) {
        "模拟键鼠接收器。分别读取 Keyboard 和 Mouse，无需发送命令。\nInput 以 02 A1 开头，第 2、3 字节分别是键盘和鼠标的电量百分比。报告 ID 位于第 0 字节。\nFeature 以 03 B1 开头，第 2 字节表示在线，第 3 字节表示充电。两者都用掩码 01 表示键盘、02 表示鼠标。离线时忽略残留值，在线时 0% 有效。"
    } else {
        "Simulated receiver with Keyboard and Mouse. No commands.\nInput starts with 02 A1. Offsets 2 and 3 hold Keyboard and Mouse percentages. ID is byte 0.\nFeature starts with 03 B1. Offset 2 gives online flags and offset 3 gives charging flags. For both fields, mask 01 selects Keyboard and 02 selects Mouse. Ignore stale values when offline. Online 0% is valid."
    };
    let mut text = intro.to_owned();
    for case in &CASES {
        text.push_str(&format!(
            "\n{}   {}  /  {}",
            case.id, case.input, case.feature
        ));
    }
    text
}

pub(super) fn task(locale: &str) -> Result<Task> {
    let report = |ty, id| {
        json!({"type":ty,"reportId":id,"length":4,"vid":4660,"pid":49154,
        "usagePage":65281,"usage":1,"release":1,"outputIds":[],"outputLength":0,
        "featureIds":[3],"featureLength":4})
    };
    let mut task = Task::new(Draft {
        target: json!({"name":"Keyboard + mouse","vid":4660,"pid":49154,
            "reports":[report("input",2),report("feature",3)]}),
        components: vec!["Keyboard".into(), "Mouse".into()],
        component_kind: Some("other".into()),
        ..Default::default()
    })?;
    task.practice = Some(Practice {
        protocol: protocol(locale),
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

pub(crate) fn scope_practice_tools(schemas: &mut Vec<Value>) {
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
            Some("propose") => {
                "Submit one passive practice profile with protocol evidence for local scoring."
            }
            Some("test") => {
                "Score the proposed practice profile against all synthetic cases. No device access. Check exercise.passed and exercise.cases."
            }
            Some("status") => {
                "Review the synthetic protocol, proposed profile and exercise results."
            }
            Some("schema") => "Get the passive practice profile schema and report references.",
            _ => continue,
        };
        f["description"] = json!(description);
    }
}

impl Task {
    pub(super) fn localize(&mut self, locale: &str) {
        let guide = recognition_guide(locale);
        if self.guide != guide {
            self.guide = guide;
            if let Some(p) = &mut self.practice {
                p.protocol = protocol(locale);
            }
        }
    }

    pub(super) fn with_exercise(&self, mut data: Value) -> Value {
        if let Some(p) = &self.practice {
            data["practice"] = json!(true);
            data["protocol"] = json!(p.protocol);
            data["exercise"] = p.exercise.clone();
            data["hardwareRead"] = json!(false);
        }
        data
    }

    pub(super) fn solution(&mut self) -> Result<()> {
        let profile: Value =
            serde_json::from_str(REFERENCE).expect("built-in keyboard and mouse example");
        self.propose(&json!({"profile":profile,"evidence":"Input 02 A1 + Feature 03 B1"}))?;
        Ok(())
    }

    pub(super) fn grade(&mut self) -> Result<Value> {
        if self.draft.profile.is_null() {
            return Err("还没有候选规则".into());
        }
        let src = &self.draft.profile["source"];
        let frames = CASES
            .iter()
            .map(|case| json!({"hex":case.packets(src),"expect":case.expected()}))
            .collect::<Vec<_>>();
        let result = self.replay(&json!({"profile":self.draft.profile,"frames":frames}))?;
        let cases = CASES.iter().enumerate().map(|(i,case)| {
            let r = &result["results"][i];
            let actual = if r["decoded"] == true {
                let mut reading = json!({"charging": r["charging"], "batteries": r["batteries"]});
                let unit = if r["level"].is_string() { "level" } else { "percent" };
                reading[unit] = r[unit].clone();
                reading
            } else {
                Value::Null
            };
            json!({"id": case.id, "expected": case.expected(), "actual": actual, "matched": r["matches"] == true})
        }).collect::<Vec<_>>();
        let passed = cases.iter().all(|c| c["matched"] == true);
        let exercise = json!({"passed":passed,"cases":cases});
        self.practice.as_mut().ok_or(ISOLATED)?.exercise = exercise.clone();
        Ok(json!({"practice":true,"hardwareRead":false,"exercise":exercise}))
    }
}

pub(super) fn prompt(locale: &str, exe: &str, token: &str) -> String {
    let command = open_command(exe, token);
    if crate::localize::is_traditional(locale) {
        format!(
            "請完成 BatteryHub 無硬體練習。使用 MCP 時先呼叫 inspect，各次呼叫都帶 task={token}。也可在本機 PowerShell 執行下列指令。\n{command}\n請先確認 practice=true，根據 protocol 及 guide 為 Keyboard 和 Mouse 編寫雙報告設定。可查閱 schema，只用 validate、replay、propose、test 和 status。命令列請將 open 換成工具名，有參數時加 --stdin 並輸入單行 UTF-8 JSON。用繁體中文逐項說明 exercise.cases 的差異，依 exercise.passed 判斷是否通過。這是模擬資料，禁止操作硬體或啟用監測。工作碼自建立起 30 分鐘有效。"
        )
    } else if crate::localize::is_chinese(locale) {
        format!(
            "请完成 BatteryHub 无硬件练习。使用 MCP 时先调用 inspect，每次调用都带 task={token}。也可在本机 PowerShell 执行下列命令。\n{command}\n请先确认 practice=true，根据 protocol 和 guide 为 Keyboard 和 Mouse 编写双报告配置。可查阅 schema，只用 validate、replay、propose、test 和 status。命令行请将 open 换成工具名，有参数时加 --stdin 并输入单行 UTF-8 JSON。用中文逐项说明 exercise.cases 的差异，依据 exercise.passed 判断是否通过。这是模拟数据，禁止操作硬件或启用监测。任务码自创建起 30 分钟有效。"
        )
    } else {
        format!(
            "Complete the BatteryHub practice exercise. On MCP call inspect first and include task={token} on every call. Alternatively run this in local PowerShell.\n{command}\nConfirm practice=true first. Follow protocol and guide to create a two-report profile for Keyboard and Mouse. Consult schema if needed. Use only validate, replay, propose, test and status. For CLI calls replace open with the tool name and pass parameters as one line of UTF-8 JSON with --stdin. Explain mismatches in exercise.cases and check exercise.passed. Synthetic data only. Never access hardware or enable monitoring. The task expires 30 minutes after creation."
        )
    }
}
