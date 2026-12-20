//! Every request here goes to an ephemeral IPv4 loopback listener. No call
//! touches the user settings directory, a real provider, or any USB device.
use super::{provider::Api, settings::Credentials, *};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
};

const KEY: &str = "mock-secret-a1b2c3";
const TOKEN: &str = "session-capability-123";
const PRIVATE: &str = "internal-model-notes";

fn fixture(data: Value) -> Credentials {
    Stored::default().resolve(data).unwrap()
}

fn local(address: &str) -> Credentials {
    fixture(json!({"baseUrl":address,"model":"test-model","apiKey":KEY}))
}

#[test]
fn address_and_key_validation() {
    for bad in [
        "http://example.org/v1",
        "ftp://127.0.0.1",
        "http://localhost.example.org",
        "https://a?x=y",
        "https://a/v1#frag",
        "https://a/%2f",
        "https://me:p@host",
        "https://@host",
        "https://host/../other",
        "https://host\\@localhost",
        "https://host/responses",
        "https://host/sk-abcdef",
        "https://host/\nfoo",
    ] {
        assert!(
            Stored::default()
                .resolve(json!({"baseUrl":bad,"model":"test","apiKey":KEY}))
                .is_err(),
            "{bad}"
        );
    }
    for url in [
        "http://127.0.0.1:9000",
        "http://[::1]:8000/v1",
        "http://localhost:8022/v1/",
    ] {
        let c = fixture(json!({"baseUrl":url,"model":"local/model:7b"}));
        assert!(c.key.is_empty())
    }
    assert!(Stored::default().resolve(json!({"model":"test"})).is_err());
    for key in ["bad\r\nX:header", "abc def", "🔑"] {
        assert!(
            Stored::default()
                .resolve(json!({"model":"test","apiKey":key}))
                .is_err()
        );
    }
    assert_eq!(
        local("https://API.OPENAI.COM:443/v1/chat/completions/").base_url,
        "https://api.openai.com/v1"
    );
    assert_eq!(
        local("https://api.deepseek.com/chat/completions").base_url,
        "https://api.deepseek.com"
    );
}

#[test]
fn dpapi_round_trip_binds_endpoint_and_keeps_metadata_clean() {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!(
        "batteryhub-ai-test-{:032x}.json",
        u128::from_le_bytes(random)
    ));
    let creds = local("https://provider.invalid/v1");
    creds.save(&path).unwrap();
    let bytes = std::fs::read_to_string(&path).unwrap();
    let mut stored = Stored::load(&path).unwrap();
    let updated = stored
        .resolve(json!({"apiKey":"","model":"new-model"}))
        .unwrap();
    updated.save(&path).unwrap();
    assert_eq!(Stored::load(&path).unwrap().model, "new-model");
    settings::clear(&path).unwrap();
    assert!(!path.exists());
    assert_eq!(updated.key.as_str(), KEY);
    assert!(!bytes.contains(KEY));
    assert!(!view(&stored, None).to_string().contains(KEY));
    assert!(view(&stored, None)["hasKey"] == true);
    for change in [
        "https://other.invalid/v1",
        "https://provider.invalid/v2",
        "https://provider.invalid:5555/v1",
    ] {
        assert!(stored.resolve(json!({"baseUrl":change})).is_err());
    }
    // Even direct edits to the host persisted alongside the blob fail.
    stored.base_url = "https://attacker.invalid/v1".into();
    assert!(stored.resolve(Value::Null).is_err());
}

fn read_request(stream: &mut TcpStream) -> (String, Value) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = stream.read(&mut buffer).unwrap();
        assert!(n > 0);
        data.extend_from_slice(&buffer[..n]);
        if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
            let lines = String::from_utf8(data[..i].to_vec())
                .unwrap()
                .to_ascii_lowercase();
            let len: usize = lines
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            if data.len() >= i + 4 + len {
                return (
                    lines,
                    serde_json::from_slice(&data[i + 4..i + 4 + len]).unwrap(),
                );
            }
        }
    }
}

fn response(code: u16, message: &str, extra: &str) -> String {
    format!(
        "HTTP/1.1 {code} Mock\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    )
}
fn ok(m: Value) -> String {
    let v = json!({"usage":{"total_tokens":100},"choices":[{"message":m}]});
    response(200, &v.to_string(), "")
}
fn call(name: &str, args: Value) -> Value {
    json!({"type":"function","id":format!("call-{name}"),"function":{"name":name,"arguments":args.to_string()}})
}
fn tool(name: &str, args: Value) -> String {
    ok(json!({"role":"assistant","tool_calls":[call(name,args)],"reasoning_content":PRIVATE}))
}
fn done() -> String {
    ok(json!({"role":"assistant","content":"请核对读数。"}))
}

fn listen() -> (TcpListener, Credentials) {
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/v1", socket.local_addr().unwrap());
    (socket, local(&url))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn mock(
    job: &Job,
    replies: Vec<String>,
    invoke: impl FnMut(&str, Value) -> Result<Value>,
) -> (Result<String>, Vec<Value>) {
    let (listener, creds) = listen();
    let server = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        for reply in replies {
            let mut socket = loop {
                assert!(
                    Instant::now() < deadline,
                    "mock did not receive the expected request"
                );
                if let Ok((s, _)) = listener.accept() {
                    break s;
                }
                thread::sleep(Duration::from_millis(2));
            };
            socket.set_nonblocking(false).unwrap();
            let (headers, body) = read_request(&mut socket);
            assert!(headers.starts_with("post /v1/chat/completions "));
            assert!(headers.contains(&format!("authorization: bearer {KEY}")));
            assert!(!body.to_string().contains(KEY));
            assert!(!body.to_string().contains(TOKEN));
            assert!(!body.to_string().contains("private-path"));
            seen.push(body);
            let _ = socket.write_all(reply.as_bytes());
        }
        seen
    });
    let result=runtime().block_on(async{
        let api=Api::new(job,&creds,TOKEN).unwrap();
        api.analyze(json!({"name":"Synthetic","path":"private-path","serial":"private-path","reports":[],"sample":{"fields":[],"raw":"private-path"}}),
            crate::assist::tools(),invoke).await
    });
    (result, server.join().unwrap())
}

fn no_tool(_: &str, _: Value) -> Result<Value> {
    panic!("unexpected tool invocation")
}

#[test]
fn tool_dialogue_tracks_usage_and_replays_only_internally() {
    let job = Job::new();
    let mut events = Vec::new();
    let replies = vec![
        tool("compare", json!({})),
        tool("validate", json!({"index":0})),
        tool(
            "propose",
            json!({"index":0,"evidence":"两次独立对照唯一匹配"}),
        ),
        tool("test", json!({})),
        done(),
    ];
    let (answer, seen) = mock(&job, replies, |name, args| {
        events.push(name.to_owned());
        assert!(!args.to_string().contains(TOKEN));
        Ok(json!({"percent":58,"path":"private-path"}))
    });
    assert_eq!(answer.unwrap(), "请核对读数。");
    assert_eq!(events, ["compare", "validate", "propose", "test"]);
    assert_eq!(job.requests.load(SeqCst), 5);
    assert_eq!(job.tools.load(SeqCst), 4);
    assert_eq!(job.tokens.load(SeqCst), 500);
    assert_eq!(seen[0]["max_tokens"], 1200);
    assert_eq!(seen[0]["tools"].as_array().unwrap().len(), 7);
    assert_eq!(seen[1]["messages"][2]["reasoning_content"], PRIVATE);
    assert_eq!(seen[1]["messages"][3]["tool_call_id"], "call-compare");
    assert_eq!(seen[1]["messages"][3]["role"], "tool");
    assert!(
        !view(&Stored::default(), Some(&job))
            .to_string()
            .contains(PRIVATE)
    );
}

#[test]
fn complete_profiles_use_the_actual_validator_and_decoder() {
    // No mock at the parsing boundary. Only HTTP and the physical USB
    // response are synthetic. No stateful onboarding or writes are needed.
    for (file, packet, expected) in [
        (
            include_str!("../../docs/custom-device.example.json"),
            "01 AA 3A 01",
            58,
        ),
        (
            include_str!("../../docs/custom-device.input.json"),
            "02 89",
            60,
        ),
    ] {
        let profile: Value = serde_json::from_str(file).unwrap();
        let replies = vec![
            tool("validate", json!({"profile":profile})),
            tool(
                "propose",
                json!({"profile":profile,"evidence":"来自示例协议说明的测试数据"}),
            ),
            tool("test", json!({})),
            done(),
        ];
        let mut proposed = Value::Null;
        let mut tested = Value::Null;
        let (answer, seen) = mock(&Job::new(), replies, |name, args| match name {
            "validate" => crate::hid::custom::command("validate", args),
            "propose" => {
                proposed = crate::hid::custom::command("validate", args)?;
                Ok(proposed.clone())
            }
            "test" => {
                tested = crate::hid::custom::command(
                    "preview",
                    json!({"profile":proposed,"packet":packet}),
                )?;
                Ok(tested.clone())
            }
            _ => panic!("unexpected tool"),
        });
        assert_eq!(answer.unwrap(), "请核对读数。");
        assert_eq!(tested["percent"], expected);
        assert_eq!(tested["charging"], true);
        let declaration = seen[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["function"]["name"] == "propose")
            .unwrap();
        let schema = &declaration["function"]["parameters"]["properties"]["profile"];
        assert_eq!(
            schema["properties"]["source"]["properties"]["charge"]["properties"]["mask"]["type"],
            "integer"
        );
    }
}

#[test]
fn connection_probe_sends_no_device_or_tools() {
    let (listener, creds) = listen();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let (_, body) = read_request(&mut s);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert!(body.get("tools").is_none());
        assert_eq!(body["max_tokens"], 32);
        s.write_all(done().as_bytes()).unwrap();
    });
    let result = provider::execute(&Job::new(), &creds, None);
    assert_eq!(result.unwrap(), "连接成功");
    server.join().unwrap();
}

#[test]
fn official_provider_parameters_without_sending_requests() {
    runtime().block_on(async {
        let job = Job::new();
        let creds = local("https://api.openai.com");
        let open = Api::new(&job, &creds, TOKEN).unwrap().payload(&[], None);
        assert_eq!(open["max_completion_tokens"], 32);
        assert!(open.get("max_tokens").is_none());
        let creds = local("https://api.deepseek.com");
        let deep = Api::new(&job, &creds, TOKEN).unwrap().payload(&[], None);
        assert_eq!(deep["max_tokens"], 32);
        assert_eq!(deep["thinking"]["type"], "disabled");
    });
}

#[test]
fn deny_unauthorized_calls_and_untrusted_output() {
    let bad = vec![
        response(401, KEY, ""),
        response(200, &format!("invalid json {KEY}"), ""),
        ok(json!({"content":KEY})),
        ok(json!({"content":TOKEN})),
        ok(json!({"content":"[授权](https://untrusted.invalid)"})),
        ok(json!({"content":"<script>alert(1)</script>"})),
        tool("approve", json!({})),
        tool("test", json!({})),
        tool("sample", json!({"percent":70})),
        tool("status", json!({"session":"overridden"})),
        tool("propose", json!({"index":0,"evidence":KEY})),
        ok(json!({"tool_calls":[call("status",json!({})),call("approve",json!({}))]})),
    ];
    for reply in bad {
        let (result, _) = mock(&Job::new(), vec![reply], no_tool);
        let e = result.unwrap_err();
        assert!(!e.contains(KEY) && !e.contains(TOKEN));
    }
}

#[test]
fn redirect_cannot_forward_a_bearer() {
    let dest = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let location = format!("Location: http://{}/target\r\n", dest.local_addr().unwrap());
    let (result, _) = mock(&Job::new(), vec![response(307, KEY, &location)], no_tool);
    assert!(result.unwrap_err().contains("跳转"));
    dest.set_nonblocking(true).unwrap();
    assert_eq!(
        dest.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn budgets_stop_before_a_followup_request() {
    let job = Job::new();
    let replies = vec![tool("status", json!({})); REQUEST_LIMIT as usize];
    let (result, _) = mock(&job, replies, |_, _| Ok(json!({})));
    assert!(result.unwrap_err().contains("模型请求上限"));
    assert_eq!(job.requests.load(SeqCst), REQUEST_LIMIT);
    let job = Job::new();
    job.tokens.store(TOKEN_LIMIT - 1, SeqCst);
    let (result, _) = mock(&job, vec![tool("status", json!({}))], |_, _| Ok(json!({})));
    assert!(result.unwrap_err().contains("32,000"));
    assert_eq!(job.requests.load(SeqCst), 1);
    let job = Job::new();
    job.tools.store(TOOL_LIMIT, SeqCst);
    let (result, _) = mock(&job, vec![tool("status", json!({}))], no_tool);
    assert!(result.unwrap_err().contains("工具调用上限"));
}

#[test]
fn cancellation_drops_socket_without_waiting_for_server() {
    let (listener, creds) = listen();
    let job = Arc::new(Job::new());
    let stopper = job.clone();
    let (tx, rx) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut socket);
        stopper.cancelled.store(true, SeqCst);
        let _ = rx.recv_timeout(Duration::from_secs(4));
    });
    let start = Instant::now();
    let result = provider::execute(&job, &creds, None);
    let _ = tx.send(());
    server.join().unwrap();
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(job.requests.load(SeqCst), 1);
}

#[test]
fn cancellation_during_tool_prevents_next_round() {
    let job = Job::new();
    let (result, _) = mock(&job, vec![tool("status", json!({}))], |_, _| {
        job.cancelled.store(true, SeqCst);
        Ok(json!({}))
    });
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert_eq!(job.requests.load(SeqCst), 1);
}
