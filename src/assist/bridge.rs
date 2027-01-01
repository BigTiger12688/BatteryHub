//! A local named pipe exists only for a user-created external session.
//! Only the desktop process owns hardware. No TCP listener here.
use super::{Result, external_alive, invoke, recognition_guide, tools};
mod local_pipe;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, Write},
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions},
    runtime::{Builder, Runtime},
    time::timeout,
};
const REQUEST_FRAME: usize = super::MAX_TOOL_ARGS + 4096;
// Up to 6 USB windows of 128 reports plus authorized snapshots and profile.
const LIMIT: usize = 1280 * 1024;
const HELP: &str = "BatteryHub assist deviceLibrary local:system [--stdin] [--json]\nBatteryHub assist monitorPolicy local:system [--stdin] [--json]\nBatteryHub assist calibration offline:VID:PID [--stdin] [--json]\nBatteryHub assist open TASK --json\nBatteryHub assist <inspect|sample|exportProfile|selectReports|capture|usbCapture|cycleLab|diff|schema|template|compose|calibration|replay|audit|validate|propose|test|status> TASK [--stdin] [--json]\n--stdin reads a single UTF-8 JSON object on one line. Start in BatteryHub > Add device > My AI client.\nBatteryHub mcp --stdio";
fn pipe(token: &str) -> Result<String> {
    if token.len() != 48 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("无效的任务编号".into());
    }
    Ok(format!(
        r"\\.\pipe\BatteryHub-{:x}",
        Sha256::digest(token.as_bytes())
    ))
}
fn runtime() -> Result<Runtime> {
    Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())
}
async fn frame<T: tokio::io::AsyncRead + Unpin>(stream: &mut T, max: usize) -> io::Result<Value> {
    let len = stream.read_u32().await? as usize;
    if len > max {
        return Err(io::Error::other("request too large"));
    }
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}
async fn send<T: tokio::io::AsyncWrite + Unpin>(stream: &mut T, value: Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(&value)?;
    if bytes.len() > LIMIT {
        return Err(io::Error::other("response too large"));
    }
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(&bytes).await?;
    stream.flush().await
}
async fn serve(server: &mut NamedPipeServer, token: &str) -> io::Result<()> {
    let message = frame(server, REQUEST_FRAME).await?;
    if message["task"] != token || !external_alive(token) {
        return Err(io::Error::other("inactive task"));
    }
    let result = invoke(
        token,
        message["name"].as_str().unwrap_or(""),
        message["args"].clone(),
    );
    let response = match result {
        Ok(v) => json!({"value":v}),
        Err(e) => json!({"error":e}),
    };
    send(server, response).await?;
    server.read_u8().await?;
    Ok(())
}
pub(super) fn start(token: String) -> Result<()> {
    let path = pipe(&token)?;
    let rt = runtime()?;
    let mut server = {
        let _guard = rt.enter();
        local_pipe::create(&path).map_err(|e| e.to_string())?
    };
    thread::Builder::new()
        .name("device-assist".into())
        .spawn(move || {
            rt.block_on(async {
                while external_alive(&token) {
                    match timeout(Duration::from_secs(1), server.connect()).await {
                        Err(_) => continue,
                        Ok(Err(_)) => break,
                        Ok(Ok(())) => {}
                    }
                    let _ = timeout(
                        Duration::from_millis(u64::from(crate::hid::custom::USB_MAX_MS) + 8000),
                        serve(&mut server, &token),
                    )
                    .await;
                    let _ = server.disconnect();
                }
            })
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn request(token: &str, name: &str, args: Value) -> Result<Value> {
    if name == "deviceLibrary" {
        use crate::hid::custom;
        if token != "local:system"
            || !args.as_object().is_some_and(|m| {
                m.keys()
                    .all(|k| matches!(k.as_str(), "rule" | "file" | "previous"))
            })
        {
            return Err("Expected local:system and optional rule, file or previous".into());
        }
        crate::update::library::assistant_snapshot()?;
        custom::native::refresh_for_assistant()?;
        let mut view = custom::command("libraryCompatibility", args.clone())?;
        view["hardwareRead"] = json!(false);
        view["saved"] = json!(false);
        let Some(id) = args["rule"].as_str() else {
            if args.get("rule").is_some()
                || args.get("file").is_some()
                || args.get("previous").is_some()
            {
                return Err("Expected rule ID".into());
            }
            return Ok(view);
        };
        if id.is_empty() || id.len() > 80 {
            return Err("Expected rule ID".into());
        }
        let file = if let Some(file) = args.get("file") {
            if !file.is_object() || args.get("previous").is_some() {
                return Err("Expected one file".into());
            }
            let checked =
                custom::command("rulePreview", json!({"rule":id,"json":file.to_string()}))?;
            checked["imported"].clone()
        } else if args["previous"] == true {
            custom::command("rulePrevious", json!({"rule":id}))?["imported"].clone()
        } else {
            let output = custom::command("ruleFile", json!({"rule":id}))?;
            serde_json::from_str(output["json"].as_str().ok_or("Invalid file")?)
                .map_err(|e| e.to_string())?
        };
        view["requires"] = custom::command("ruleRequirements", file.clone())?;
        view["file"] = file;
        return Ok(view);
    }
    if name == "monitorPolicy" {
        if token != "local:system" {
            return Err("Expected local:system".into());
        }
        return crate::windows_devices::policy::invoke(args);
    }
    // Offline calibration uses only the selected product.
    // No live session, HID operation, rule activation or file write is involved.
    if name == "calibration"
        && let Some(id) = token.strip_prefix("offline:")
    {
        let error = "Expected offline:VID:PID";
        let (v, p) = id.split_once(':').ok_or(error)?;
        let pair = (
            u16::from_str_radix(v, 16).map_err(|_| error)?,
            u16::from_str_radix(p, 16).map_err(|_| error)?,
        );
        if matches!(pair.0, 0 | 65535)
            || matches!(pair.1, 0 | 65535)
            || format!("{:04X}:{:04X}", pair.0, pair.1) != id
            || !super::tools::tool_args(name, &args)
            || args.to_string().len() > super::MAX_TOOL_ARGS
        {
            return Err(error.into());
        }
        if let Some(p) = args.get("profile") {
            let profile = crate::hid::custom::command("validate", json!({"profile":p}))?;
            if profile["source"]["vid"] != pair.0 || profile["source"]["pid"] != pair.1 {
                return Err(error.into());
            }
            return crate::hid::custom::calibration_replay(&profile, &args["frames"]);
        }
        return super::calibration_evidence(pair, &args);
    }
    let path = pipe(token)?;
    let value = runtime()?
        .block_on(async {
            timeout(
                Duration::from_millis(u64::from(crate::hid::custom::USB_MAX_MS) + 10_000),
                async {
                    let mut retries = 0;
                    let mut conn = loop {
                        // Prohibit server impersonation by an unrelated local process.
                        match ClientOptions::new()
                            .security_qos_flags(0x100000)
                            .open(&path)
                        {
                            Ok(v) => break v,
                            Err(e) if e.raw_os_error() == Some(231) && retries < 20 => {
                                retries += 1;
                                tokio::time::sleep(Duration::from_millis(40)).await
                            }
                            Err(e) => return Err(e),
                        }
                    };
                    send(&mut conn, json!({"task":token,"name":name,"args":args})).await?;
                    let value = frame(&mut conn, LIMIT).await?;
                    conn.write_u8(1).await?;
                    conn.flush().await?;
                    Ok::<_, io::Error>(value)
                },
            )
            .await
        })
        .map_err(|_| "等待 BatteryHub 响应超时")?
        .map_err(|_| "无法连接本机任务，请在 BatteryHub 重新复制提示词。")?;
    if let Some(e) = value["error"].as_str() {
        return Err(e.to_string());
    }
    Ok(value["value"].clone())
}

fn mcp_tools() -> Value {
    let mut exposed = Vec::new();
    let mut list = tools();
    super::scope_task_tools(list.as_array_mut().unwrap(), false, true, true);
    for tool in list.as_array().unwrap() {
        let f = &tool["function"];
        let mut schema = f["parameters"].clone();
        schema["properties"]["task"] = json!({"type":"string","description":"Temporary task from the BatteryHub desktop prompt","pattern":"^[0-9a-f]{48}$"});
        if f["name"] == "calibration" {
            schema["properties"]["task"] = json!({"type":"string","description":"Task code, or offline:VID:PID for read-only local analysis of an existing device. Use uppercase four-digit hex IDs.","pattern":"^([0-9a-f]{48}|offline:[0-9A-F]{4}:[0-9A-F]{4})$"});
        }
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("task"));
        exposed.push(json!({"name":f["name"],"description":f["description"],"inputSchema":schema}));
    }
    exposed.push(crate::windows_devices::policy::schema());
    exposed.push(json!({"name":"deviceLibrary","description":"Inspect local rule compatibility. Omit rule for engine capabilities and deferred rules. Supply a library ID to export its effective configuration. Supply file for a validated preview, or previous for rollback preview. No hardware reads or changes.",
        "inputSchema":{"type":"object","additionalProperties":false,"required":["task"],"properties":{
            "task":{"const":"local:system","type":"string"},"rule":{"type":"string","minLength":1,"maxLength":80},
            "file":{"type":"object"},"previous":{"type":"boolean"}}}}));
    json!({"tools":exposed})
}
// Static resources only. A client-provided URI never becomes a file path.
const GUIDES: [(&str, &str); 3] = [
    ("batteryhub://guide/en", "en"),
    ("batteryhub://guide/zh-CN", "zh-CN"),
    ("batteryhub://guide/zh-TW", "zh-TW"),
];

fn dispatch(msg: &Value) -> Option<Value> {
    let id = msg.get("id")?;
    let error = |code: i64, s: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":s}}))
    };
    if msg["jsonrpc"] != "2.0" {
        return error(-32600, "Invalid request");
    }
    let params = &msg["params"];
    let result = match msg["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{},"resources":{}},"serverInfo":{"name":"BatteryHub","version":env!("CARGO_PKG_VERSION")},"instructions":recognition_guide("en")})
        }
        "ping" => json!({}),
        "resources/list" => {
            let resources = GUIDES.map(|(uri, locale)| json!({
                "uri":uri,"name":format!("BatteryHub device guide ({locale})"),"mimeType":"text/markdown"
            }));
            json!({"resources":resources})
        }
        "resources/read" => {
            let Some((uri, locale)) = GUIDES.into_iter().find(|(uri, _)| params["uri"] == *uri)
            else {
                return error(-32002, "Unknown BatteryHub guide");
            };
            json!({"contents":[{"uri":uri,"mimeType":"text/markdown","text":recognition_guide(locale)}]})
        }
        "tools/list" => mcp_tools(),
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return error(-32602, "Tool name required");
            };
            if !matches!(name, "monitorPolicy" | "deviceLibrary")
                && !tools()
                    .as_array()?
                    .iter()
                    .any(|v| v["function"]["name"] == name)
            {
                return error(-32602, "Unknown tool");
            }
            let mut args = params["arguments"].clone();
            let Some(Value::String(task)) = args.as_object_mut().and_then(|m| m.remove("task"))
            else {
                return error(-32602, "Task required");
            };
            let (text, failed) = match request(&task, name, args) {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e, true),
            };
            json!({"isError":failed,"content":[{"type":"text","text":text}]})
        }
        _ => return error(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn line(input: &mut impl BufRead) -> Result<Option<String>> {
    use std::io::Read;
    let mut s = String::new();
    if input
        .take(REQUEST_FRAME as u64 + 1)
        .read_line(&mut s)
        .map_err(|e| e.to_string())?
        == 0
    {
        return Ok(None);
    }
    if s.len() > REQUEST_FRAME {
        return Err("message too long".into());
    }
    Ok(Some(s.trim_start_matches('\u{feff}').trim().to_owned()))
}
pub fn cli(args: &[String]) -> Result<()> {
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    if args[0] == "mcp" {
        if args.len() != 2 || args[1] != "--stdio" {
            return Err(HELP.into());
        }
        while let Some(s) = line(&mut input)? {
            let reply = match serde_json::from_str::<Value>(&s) {
                Ok(message) => dispatch(&message),
                Err(_) => Some(
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
                ),
            };
            if let Some(reply) = reply {
                writeln!(out, "{reply}")
                    .and_then(|_| out.flush())
                    .map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }
    if args
        .get(1)
        .is_some_and(|v| matches!(v.as_str(), "--help" | "help"))
    {
        return writeln!(out, "{HELP}").map_err(|e| e.to_string());
    }
    if args.len() < 3
        || args[3..]
            .iter()
            .any(|a| !matches!(a.as_str(), "--json" | "--stdin"))
    {
        return Err(HELP.into());
    }
    let body = if args[3..].iter().any(|x| x == "--stdin") {
        serde_json::from_str(&line(&mut input)?.ok_or("需要一行 JSON 参数")?)
            .map_err(|e| e.to_string())?
    } else {
        json!({})
    };
    let result = request(&args[2], &args[1], body)?;
    writeln!(out, "{result}").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mcp_never_exposes_enable_or_credentials() {
        let t = mcp_tools();
        let exposed = t["tools"].as_array().unwrap();
        assert_eq!(exposed.len(), 20);
        for tool in exposed {
            assert!(!matches!(
                tool["name"].as_str(),
                Some("approve" | "compare" | "candidates" | "grantCapture" | "listenLocal")
            ));
            assert!(
                tool["inputSchema"]["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("task"))
            );
        }
        assert!(pipe("..").is_err());
        assert!(dispatch(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
    }
    #[test]
    fn offline_library_inspection_roundtrips_without_activation() {
        let run = |args| request("local:system", "deviceLibrary", args);
        let report = run(json!({"rule":"1038:230A"})).unwrap();
        assert_eq!(report["hardwareRead"], false);
        assert_eq!(report["ruleRevision"], 1);
        assert!(report["file"]["config"].is_object());
        let mut file = report["file"].clone();
        file["name"] = json!("Preview only");
        assert_eq!(
            run(json!({"rule":"1038:230A","file":file})).unwrap()["file"]["name"],
            "Preview only"
        );
        assert_ne!(
            run(json!({"rule":"1038:230A"})).unwrap()["file"]["name"],
            "Preview only"
        );
        assert!(run(json!({"enable":true})).is_err());
        assert!(request("task", "deviceLibrary", json!({})).is_err());
    }
    #[test]
    fn local_calibration_only_previews_the_specified_rule() {
        let key = "offline:1038:230A";
        assert!(request(key, "sample", json!({})).is_err());
        assert!(request("offline:1038:230a", "calibration", json!({})).is_err());
        assert!(request(key, "calibration", json!({"enable":true})).is_err());
        let r = request(key, "calibration", json!({"library":{"resolution":3}})).unwrap();
        assert_eq!(r["file"]["config"]["calibration"]["resolution"], 3);
        assert_eq!(r["file"]["id"], "1038:230A");
        assert_eq!(r["saved"], false);
        assert_eq!(r["hardwareRead"], false);
    }
    #[test]
    fn scoped_pipe_connects_and_rejects_mutations() {
        let mut s = super::super::Task::new(super::super::Draft {
            target: json!({"name":"QA","vid":4660,"pid":49153,"reports":[{"type":"feature","vid":4660,"pid":49153,"usagePage":65281,"usage":1,"reportId":1,"length":8}]}),
            ..Default::default()
        })
        .unwrap();
        let id = s.id.clone();
        s.test = json!({"percent":15,"level":"Low","batteries":[{"name":"Cell","percent":15,"level":"Low","status":"normal"}]});
        let mut slot = super::super::guard().unwrap();
        s.live = Some(super::super::live::Live::offline_usb());
        let handoff = super::super::external(&mut s, "zh-CN").unwrap();
        assert!(handoff["prompt"].as_str().unwrap().contains(&id));
        *slot = Some(s);
        drop(slot);
        let opened = request(&id, "open", json!({})).unwrap();
        assert_eq!(opened["device"]["name"], "QA");
        let initial = &opened["device"]["live"];
        assert_eq!(initial["usb"]["running"], false);
        assert_eq!(initial["usb"]["observations"], 0);
        assert_eq!(initial["canTestQueries"], true);
        assert_eq!(initial["canCapture"], true);
        assert_eq!(
            request(&id, "selectReports", json!({"reports":[0]})).unwrap()["live"],
            *initial
        );
        assert!(request(&id, "selectReports", json!({"reports":[1]})).is_err());
        let lab = request(&id, "cycleLab", json!({})).unwrap();
        assert_eq!(lab["hardwareRead"], false);
        let simulation=dispatch(&json!({"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"cycleLab","arguments":{"task":id}}})).unwrap();
        let same: Value =
            serde_json::from_str(simulation["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(same, lab);
        let profile = crate::assist::cycle_client::solve_lab(&same);
        let grade=dispatch(&json!({"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"cycleLab","arguments":{"task":id,"profile":profile}}})).unwrap();
        let score: Value =
            serde_json::from_str(grade["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(score["passed"], true);
        assert_eq!(
            request(&id, "cycleLab", json!({"profile":profile})).unwrap(),
            score
        );
        assert_eq!(lab["analysis"]["cycles"][0]["repeats"], 10);
        let challenge = request(&id, "cycleLab", json!({"mode":"dynamic"})).unwrap();
        let profile = crate::assist::cycle_client::solve_dynamic(&challenge);
        let grade=dispatch(&json!({"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"cycleLab","arguments":{"task":id,"profile":profile}}})).unwrap();
        let score: Value =
            serde_json::from_str(grade["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(score["passed"], true);
        assert_eq!(
            request(&id, "cycleLab", json!({"profile":profile})).unwrap(),
            score
        );
        let challenge = request(&id, "cycleLab", json!({"mode":"session"})).unwrap();
        let profile = crate::assist::cycle_client::solve_session(&challenge);
        let grade=dispatch(&json!({"jsonrpc":"2.0","id":45,"method":"tools/call","params":{"name":"cycleLab","arguments":{"task":id,"profile":profile}}})).unwrap();
        let score: Value =
            serde_json::from_str(grade["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(score["passed"], true);
        assert_eq!(score["complete"], 16);
        assert!(request(&id, "cycleLab", json!({"confirm":true})).is_err());
        assert_eq!(opened["device"]["guide"], recognition_guide("zh-CN"));
        let inspected = dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"inspect","arguments":{"task":id}}})).unwrap();
        let device: Value =
            serde_json::from_str(inspected["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(device, opened["device"]);
        assert_eq!(
            request(&id, "schema", json!({})).unwrap()["guide"],
            device["guide"]
        );
        let status = request(&id, "status", json!({})).unwrap();
        assert_eq!(status["tested"]["level"], "Low");
        assert!(status["tested"].get("percent").is_none());
        assert_eq!(status["tested"]["batteries"][0]["status"], "normal");
        assert!(status["tested"]["batteries"][0].get("percent").is_none());
        let mut guard = super::super::guard().unwrap();
        let session = guard.as_mut().unwrap();
        assert_eq!(session.test["percent"], 15, "retain desktop approval data");
        session.live = None;
        session.draft.profile =
            json!({"source":{"reports":[{"query":{"type":"output","bytes":[1,2]}}]}});
        drop(guard);
        let cached = request(&id, "test", json!({})).unwrap();
        assert_eq!(cached["hardwareRead"], false);
        assert_eq!(cached["cached"], true);
        assert_eq!(cached["level"], "Low");
        assert!(cached.get("percent").is_none());
        super::super::guard().unwrap().as_mut().unwrap().test = Value::Null;
        let pending = dispatch(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"test","arguments":{"task":id}}})).unwrap();
        let payload: Value =
            serde_json::from_str(pending["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(payload["requiresConfirmation"], true);
        assert_eq!(payload["hardwareRead"], false);
        for name in ["test", "retry", "approve", "send", "query", "write"] {
            assert!(request(&id, name, json!({"confirmQuery":true})).is_err());
        }
        let mut guard = super::super::guard().unwrap();
        let session = guard.as_mut().unwrap();
        assert!(session.view().get("remaining").is_none());
        session.draft.profile = Value::Null;
        drop(guard);
        let p = request(
            &id,
            "template",
            json!({"report":0,"kind":"headset","components":["Right","Left","Case"],"offsets":[3,2,4]}),
        )
        .unwrap();
        let a=dispatch(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"replay","arguments":{"task":id,"profile":p["profile"],"frames":[{"hex":"01 AA 54 26 47 07 02 00","expect":{"percent":38}}]}}})).unwrap();
        let data: Value =
            serde_json::from_str(a["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(data["results"][0]["matches"], true);
        assert_eq!(data["results"][0]["batteries"][0]["name"], "Right");
        assert_eq!(data["results"][0]["batteries"][0]["percent"], 38);
        assert_eq!(data["results"][0]["batteries"][2]["name"], "Case");
        assert!(request(&id, "status", json!({})).unwrap()["tested"].is_null());
        assert!(
            request(
                &id,
                "replay",
                json!({"profile":p["profile"],"frames":[],"approve":true})
            )
            .is_err()
        );
        assert!(request(&id, "approve", json!({})).is_err());
        assert!(request(&id, "sample", json!({"percent":80})).is_err());
        let answer=dispatch(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{"task":id}}})).unwrap();
        assert_eq!(answer["result"]["isError"], false);
        // Only the USB transport is synthetic. Exercise the actual task pipe,
        // background observation and token revocation used by local clients.
        assert!(request(&id, "usbCapture", json!({"action":"start"})).is_err());
        {
            let mut slot = super::super::guard().unwrap();
            let task = slot.as_mut().unwrap();
            task.live = Some(super::super::live::Live::offline_usb());
        }
        let started = request(&id, "usbCapture", json!({"action":"start"})).unwrap();
        assert_eq!(started["usb"]["running"], true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let status = request(&id, "usbCapture", json!({"action":"status"})).unwrap();
            if status["usb"]["running"] == false {
                assert_eq!(status["usb"]["analysis"]["latest"]["status"], "paired");
                assert_eq!(status["usb"]["observations"], 1);
                assert_eq!(
                    status["usb"]["traces"][0]["events"]
                        .as_array()
                        .unwrap()
                        .len(),
                    6
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let observed = request(&id, "inspect", json!({})).unwrap();
        assert_eq!(observed["live"]["usb"]["analysis"]["latest"]["pairs"], 3);
        let watch = request(
            &id,
            "usbCapture",
            json!({"action":"watch","durationMs":2000}),
        )
        .unwrap();
        assert_eq!(watch["usb"]["watching"], true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        for stopping in [false, true] {
            loop {
                let status = request(&id, "usbCapture", json!({"action":"status"})).unwrap();
                let usb = &status["usb"];
                if stopping && usb["running"] == false {
                    assert_eq!(usb["watching"], false);
                    assert!(usb["traces"].as_array().unwrap().len() >= 8);
                    break;
                }
                if !stopping && usb["observations"].as_u64().unwrap() >= 9 {
                    request(&id, "usbCapture", json!({"action":"stop"})).unwrap();
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let resumed = request(&id, "usbCapture", json!({})).unwrap();
        assert!(resumed["usb"]["observations"].as_u64().unwrap() >= 10);
        super::super::guard()
            .unwrap()
            .as_mut()
            .unwrap()
            .revoke_capture()
            .unwrap();
        assert!(request(&id, "usbCapture", json!({"action":"status"})).is_err());
        *super::super::guard().unwrap() = None;
        assert!(request(&id, "status", json!({})).is_err());

        // Reuse the process-wide pipe fixture to avoid competing desktop tasks.
        let mut info = super::super::Task::new(super::super::Draft {
            target:json!({"name":"Audio","vid":292,"pid":64257,"reports":[],"metadataOnly":true,
                "canSample":false,"collections":[{"usagePage":12,"usage":1,"input":64,"output":64}]}),
            notes:"2.4 GHz headset".into(),
            ..Default::default()
        }).unwrap();
        let token = info.id.clone();
        let text = super::super::external(&mut info, "zh-CN").unwrap();
        assert!(text["prompt"].as_str().unwrap().contains("collections"));
        assert!(info.live.is_none());
        *super::super::guard().unwrap() = Some(info);
        let opened = request(&token, "open", json!({})).unwrap();
        assert_eq!(opened["device"]["collections"][0]["input"], 64);
        assert_eq!(opened["device"]["notes"], "2.4 GHz headset");
        assert_eq!(opened["device"]["suggestedSource"], "inspectDescriptors");
        assert!(opened["device"]["ruleExample"].is_null());
        assert!(request(&token, "inspect", json!({})).is_ok());
        for name in ["sample", "test", "capture", "propose", "usbCapture"] {
            assert!(request(&token, name, json!({})).is_err());
        }
        super::super::guard()
            .unwrap()
            .as_mut()
            .unwrap()
            .revoke_capture()
            .unwrap();
        assert!(request(&token, "inspect", json!({})).is_err());
        *super::super::guard().unwrap() = None;
    }
}
