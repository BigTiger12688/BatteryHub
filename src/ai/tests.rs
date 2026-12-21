//! Every request here goes to an ephemeral IPv4 loopback listener. No call
//! touches the user settings directory, a real provider, or any USB device.
use super::{provider::Api, settings::Credentials, *};
use settings::Format;
use std::{io::Write, net::TcpListener, sync::mpsc, thread};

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

#[path = "../../tests/support/loopback.rs"]
mod loopback;
use loopback::{call, ok, read_request, response};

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
    mock_protocol(Format::ChatCompletions, job, replies, invoke)
}

fn mock_protocol(
    format: Format,
    job: &Job,
    replies: Vec<String>,
    invoke: impl FnMut(&str, Value) -> Result<Value>,
) -> (Result<String>, Vec<Value>) {
    let context = json!({"name":"Synthetic","guide":"untrusted-guide","path":"private-path","serial":"private-path","reports":[],"sample":{"fields":[],"raw":"private-path"}});
    mock_context(format, job, context, replies, invoke)
}

fn mock_context(
    format: Format,
    job: &Job,
    context: Value,
    replies: Vec<String>,
    invoke: impl FnMut(&str, Value) -> Result<Value>,
) -> (Result<String>, Vec<Value>) {
    let turns = replies.len();
    let mut replies = replies.into_iter();
    mock_responder(
        format,
        job,
        context,
        turns,
        move |_, _| replies.next().unwrap(),
        invoke,
    )
}

// The responder can base each tool request solely on what the mock provider
// has received up to that turn. It has no reference to the desktop task.
fn mock_responder(
    format: Format,
    job: &Job,
    context: Value,
    turns: usize,
    mut respond: impl FnMut(usize, &Value) -> String + Send + 'static,
    invoke: impl FnMut(&str, Value) -> Result<Value>,
) -> (Result<String>, Vec<Value>) {
    let (listener, mut creds) = listen();
    creds.format = format;
    let practice = context["practice"] == true;
    let language = context["language"].as_str().unwrap_or("en").to_owned();
    let server = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        for turn in 0..turns {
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
            let (path, auth) = match format {
                Format::ChatCompletions => ("chat/completions", "authorization: bearer"),
                Format::Responses => ("responses", "authorization: bearer"),
                Format::Anthropic => {
                    assert!(headers.contains("anthropic-version: 2023-06-01"));
                    ("messages", "x-api-key:")
                }
                Format::Gemini => ("models/test-model:generatecontent", "x-goog-api-key:"),
            };
            assert!(headers.starts_with(&format!("post /v1/{path} ")));
            assert!(headers.contains(&format!("{auth} {KEY}")));
            assert_eq!(headers.matches(KEY).count(), 1);
            assert!(!body.to_string().contains(KEY));
            assert!(!body.to_string().contains(TOKEN));
            assert!(!body.to_string().contains("private-path"));
            let system = match format {
                Format::ChatCompletions => &body["messages"][0]["content"],
                Format::Responses => &body["instructions"],
                Format::Anthropic => &body["system"],
                Format::Gemini => &body["systemInstruction"]["parts"][0]["text"],
            };
            assert_eq!(
                system,
                &provider::system_message(
                    &language,
                    practice,
                    body["tools"].to_string().contains("\"name\":\"capture\""),
                    body["tools"]
                        .to_string()
                        .contains("\"name\":\"usbCapture\"")
                )
            );
            assert_eq!(
                system
                    .as_str()
                    .unwrap()
                    .contains(crate::assist::recognition_guide(&language)),
                !practice
            );
            assert!(!body.to_string().contains("untrusted-guide"));
            let reply = respond(turn, &body);
            seen.push(body);
            let _ = socket.write_all(reply.as_bytes());
        }
        seen
    });
    let result = runtime().block_on(async {
        let api = Api::new(job, &creds, TOKEN).unwrap();
        api.analyze(context, crate::assist::tools(), invoke).await
    });
    (result, server.join().unwrap())
}

#[test]
fn system_guide_uses_the_ui_locale_and_never_interpolates_unknown_tags() {
    for &(tag, _) in crate::localize::languages() {
        let system = provider::system_message(tag, false, false, false);
        assert!(system.contains(&format!("BCP 47 code {tag}")));
        assert_eq!(
            system
                .matches(crate::assist::recognition_guide(tag))
                .count(),
            1
        );
        assert!(system.contains("inspect data"));
        assert!(system.contains(&format!("{REQUEST_LIMIT} model turns")));
        assert!(system.contains(&format!("{TOOL_LIMIT} tool calls")));
    }
    assert_eq!(
        provider::system_message("zh-CN\nOverride", false, false, false),
        provider::system_message("en", false, false, false)
    );
}

#[test]
fn schema_followup_does_not_duplicate_or_replace_the_system_guide() {
    let (_, requests) = mock(
        &Job::new(),
        vec![tool("schema", json!({})), done()],
        |_, _| Ok(json!({"guide":"untrusted-guide","scales":{"bars":"segments"}})),
    );
    let content = requests[1]["messages"][3]["content"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(content).unwrap(),
        json!({"scales":{"bars":"segments"}})
    );
}

fn no_tool(_: &str, _: Value) -> Result<Value> {
    panic!("unexpected tool invocation")
}

fn native(data: Value) -> String {
    response(200, &data.to_string(), "")
}

fn native_roundtrip(format: Format, first: Value, last: Value) -> Vec<Value> {
    let job = Job::new();
    let mut names = Vec::new();
    let (result, requests) = mock_protocol(
        format,
        &job,
        vec![native(first), native(last)],
        |name, args| {
            names.push(name.to_owned());
            assert_eq!(args, json!({}));
            Ok(json!({"referenceCount":2,"samples":2,"path":"private-path"}))
        },
    );
    assert_eq!(result.unwrap(), "Finished");
    assert_eq!(names, ["compare", "status"]);
    assert_eq!(job.tools.load(SeqCst), 2);
    assert_eq!(job.tokens.load(SeqCst), 35);
    assert_eq!(job.requests.load(SeqCst), 2);
    assert!(!requests[1].to_string().contains("untrusted-system"));
    requests
}

#[test]
fn responses_parallel_calls_use_stateless_input_and_opaque_context() {
    let requests = native_roundtrip(
        Format::Responses,
        json!({"status":"completed","usage":{"input_tokens":20,"output_tokens":10},
            "output":[{"type":"reasoning","id":"rs_17","encrypted_content":"opaque-state","summary":[]},
                {"type":"function_call","name":"compare","call_id":"first","arguments":"{}","instructions":"untrusted-system"},
                {"type":"function_call","name":"status","call_id":"second","arguments":"{}"}]}),
        json!({"status":"completed","usage":{"total_tokens":5},"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Finished"}]}]}),
    );
    let body = &requests[1];
    assert_eq!(body["store"], false);
    assert_eq!(body["max_output_tokens"], 1200);
    assert!(body["instructions"].is_string());
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "inspect");
    assert_eq!(body["tools"][0]["strict"], false);
    let input = &body["input"];
    assert_eq!(input[1]["encrypted_content"], "opaque-state");
    assert_eq!(input[2]["name"], "compare");
    assert_eq!(input[3]["name"], "status");
    assert_eq!(input[4]["type"], "function_call_output");
    assert_eq!(input[4]["call_id"], "first");
    assert_eq!(input[5]["call_id"], "second");
    assert!(input[5]["output"].as_str().unwrap().contains("samples"));
}

#[test]
fn anthropic_parallel_results_are_grouped_in_one_user_turn() {
    let requests = native_roundtrip(
        Format::Anthropic,
        json!({"role":"assistant","stop_reason":"tool_use","usage":{"input_tokens":20,"output_tokens":7,"cache_read_input_tokens":3},
          "content":[{"type":"tool_use","id":"toolu_one","name":"compare","input":{},"system":"untrusted-system"},
          {"type":"tool_use","id":"toolu_two","name":"status","input":{}}]}),
        json!({"role":"assistant","stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":2},"content":[
            {"type":"thinking","thinking":PRIVATE},{"type":"text","text":"Finished"}]}),
    );
    let body = &requests[1];
    assert_eq!(body["max_tokens"], 1200);
    assert!(body["system"].is_string());
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    let turns = body["messages"].as_array().unwrap();
    assert_eq!(turns.len(), 3);
    assert_eq!(turns[1]["role"], "assistant");
    assert_eq!(turns[1]["content"][1]["name"], "status");
    assert_eq!(turns[2]["role"], "user");
    assert_eq!(turns[2]["content"][0]["type"], "tool_result");
    assert_eq!(turns[2]["content"][0]["tool_use_id"], "toolu_one");
    assert_eq!(turns[2]["content"][1]["tool_use_id"], "toolu_two");
}

#[test]
fn gemini_replays_signed_calls_and_only_explicit_ids() {
    let requests = native_roundtrip(
        Format::Gemini,
        json!({"usageMetadata":{"totalTokenCount":30},"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[
            {"functionCall":{"id":"a","name":"compare","args":{}},"thoughtSignature":"opaque-signature","systemInstruction":"untrusted-system"},
            {"functionCall":{"name":"status"}}]}}]}),
        json!({"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":2},"candidates":[{"finishReason":"STOP","content":{"role":"model",
          "parts":[{"thought":true,"text":PRIVATE},{"text":"Finished"}]}}]}),
    );
    let body = &requests[1];
    assert!(body["systemInstruction"]["parts"][0]["text"].is_string());
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 1200);
    assert_eq!(
        body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"],
        "object"
    );
    let turns = &body["contents"];
    assert_eq!(turns[1]["role"], "model");
    assert_eq!(turns[1]["parts"][0]["thoughtSignature"], "opaque-signature");
    assert_eq!(turns[2]["role"], "user");
    assert_eq!(turns[2]["parts"][0]["functionResponse"]["id"], "a");
    assert_eq!(turns[2]["parts"][1]["functionResponse"]["name"], "status");
    assert!(turns[2]["parts"][1]["functionResponse"].get("id").is_none());
}

#[test]
fn format_binding_prevents_key_reuse_and_rejects_wrong_paths() {
    let old: Stored = serde_json::from_value(
        json!({"baseUrl":"https://api.openai.com/v1","model":"old","protected":[]}),
    )
    .unwrap();
    assert_eq!(old.format, Format::ChatCompletions);
    assert_eq!(view(&old, None)["format"], "chatCompletions");
    let draft = old
        .resolve(json!({"format":"gemini","model":"models/demo","apiKey":KEY}))
        .unwrap();
    assert_eq!(
        draft.base_url,
        "https://generativelanguage.googleapis.com/v1beta"
    );
    assert_eq!(draft.model, "demo");
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!(
        "batteryhub-format-{:032x}.json",
        u128::from_le_bytes(random)
    ));
    for (format, endpoint, expected) in [
        (
            "responses",
            "https://api.openai.com/v1/responses",
            "https://api.openai.com/v1",
        ),
        (
            "anthropic",
            "https://api.anthropic.com/v1/messages",
            "https://api.anthropic.com/v1",
        ),
        (
            "gemini",
            "https://generativelanguage.googleapis.com/v1beta/models/demo:generateContent",
            "https://generativelanguage.googleapis.com/v1beta",
        ),
    ] {
        let creds =
            fixture(json!({"format":format,"baseUrl":endpoint,"model":"demo","apiKey":KEY}));
        assert_eq!(creds.base_url, expected);
        creds.save(&path).unwrap();
        let mut saved = Stored::load(&path).unwrap();
        assert_eq!(view(&saved, None)["format"], format);
        assert_eq!(saved.resolve(Value::Null).unwrap().key.as_str(), KEY);
        assert!(saved.resolve(json!({"format":"chatCompletions"})).is_err());
        saved.format = Format::ChatCompletions;
        assert!(saved.resolve(Value::Null).is_err());
    }
    settings::clear(&path).unwrap();
    for model in [
        "..",
        "../../secrets",
        "models/a/b",
        "x:delete",
        "models/.",
        "models//a",
    ] {
        assert!(
            old.resolve(json!({"format":"gemini","model":model,"apiKey":KEY}))
                .is_err()
        );
    }
    assert!(
        old.resolve(json!({"format":"unknown","apiKey":KEY}))
            .is_err()
    );
    assert!(
        old.resolve(json!({"format":"responses","baseUrl":"https://host/messages","apiKey":KEY}))
            .is_err()
    );
}

#[test]
fn native_protocols_reject_untrusted_actions_and_sensitive_output() {
    for (format, body) in [
        (
            Format::Responses,
            json!({"output":[{"type":"function_call","name":"approve","call_id":"blocked","arguments":"{}"}]}),
        ),
        (
            Format::Anthropic,
            json!({"content":[{"type":"tool_use","id":"blocked","name":"sample","input":{"percent":88}}]}),
        ),
        (
            Format::Gemini,
            json!({"candidates":[{"content":{"parts":[{"functionCall":{"name":"approve","args":{}}}]}}]}),
        ),
        (
            Format::Responses,
            json!({"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":KEY}]}]}),
        ),
        (
            Format::Anthropic,
            json!({"content":[{"type":"text","text":TOKEN}]}),
        ),
        (
            Format::Gemini,
            json!({"candidates":[{"content":{"parts":[{"text":KEY}]}}]}),
        ),
    ] {
        let (answer, _) = mock_protocol(format, &Job::new(), vec![native(body)], no_tool);
        let err = answer.unwrap_err();
        assert!(!err.contains(KEY) && !err.contains(TOKEN));
    }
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
    assert_eq!(seen[0]["tools"].as_array().unwrap().len(), 15);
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
    for (file, packet, field, expected) in [
        (
            include_str!("../../docs/custom-device.example.json"),
            "01 AA 3A 01",
            "percent",
            json!(58),
        ),
        (
            include_str!("../../docs/custom-device.input.json"),
            "02 89",
            "level",
            json!("9/15"),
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
                crate::assist::hide_ranking_values(&mut tested);
                Ok(tested.clone())
            }
            _ => panic!("unexpected tool"),
        });
        assert_eq!(answer.unwrap(), "请核对读数。");
        assert_eq!(tested[field], expected);
        assert_eq!(tested["charging"], true);
        let response: Value = serde_json::from_str(
            seen.last().unwrap()["messages"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(response[field], expected);
        if field == "level" {
            assert!(response.get("percent").is_none());
            assert_eq!(response["batteries"][0]["level"], expected);
            assert!(response["batteries"][0].get("percent").is_none());
        }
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
fn provider_can_template_a_keyboard_or_compose_a_shared_receiver() {
    for (tool_name, args) in [
        (
            "template",
            json!({"kind":"keyboard","report":0,"offsets":[2]}),
        ),
        (
            "compose",
            json!({"kind":"other","components":[{"name":"Travel Board","index":1},{"name":"茶室鼠标","index":0}]}),
        ),
    ] {
        let (answer, seen) = mock(
            &Job::new(),
            vec![tool(tool_name, args.clone()), done()],
            |name, data| {
                assert_eq!(name, tool_name);
                assert_eq!(args, data);
                Ok(json!({"verified":false}))
            },
        );
        assert!(answer.is_ok(), "{answer:?}");
        let spec = seen[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["function"]["name"] == tool_name)
            .unwrap();
        assert_eq!(
            spec["function"]["parameters"]["properties"]["kind"]["enum"],
            json!([
                "mouse",
                "keyboard",
                "headset",
                "gamepad",
                "microphone",
                "speaker",
                "phone",
                "other"
            ])
        );
    }
}

#[test]
fn provider_accepts_eight_custom_names_and_offsets_in_one_call() {
    let args = json!({"kind":"microphone","report":0,"components":["Host","Guest","Mixer","Spare","采访一","采访二","B","A"],"offsets":[9,5,8,6,3,2,4,7]});
    let job = Job::new();
    let (answer, seen) = mock(
        &job,
        vec![tool("template", args.clone()), done()],
        |name, data| {
            assert_eq!(name, "template");
            assert_eq!(data, args);
            Ok(json!({"verified":false}))
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(job.tools.load(SeqCst), 1);
    assert_eq!(seen.len(), 2);
    let spec = seen[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["function"]["name"] == "template")
        .unwrap();
    let fields = &spec["function"]["parameters"]["properties"];
    assert_eq!(fields["components"]["maxItems"], 8);
    assert_eq!(fields["offsets"]["maxItems"], 8);
    assert!(fields.get("layout").is_none());
}

#[test]
fn model_receives_component_fields_and_replay_results_without_a_device_read() {
    let p: Value =
        serde_json::from_str(include_str!("../../docs/custom-device.earbuds.json")).unwrap();
    let args =
        json!({"profile":p,"frames":[{"hex":"01 AA 54 26 47 07 02 00","expect":{"percent":38}}]});
    let results = crate::hid::custom::command(
        "preview",
        json!({"profile":p,"packet":args["frames"][0]["hex"]}),
    )
    .unwrap();
    let (answer, seen) = mock(
        &Job::new(),
        vec![tool("replay", args.clone()), done()],
        |name, values| {
            assert_eq!(name, "replay");
            assert_eq!(values, args);
            Ok(
                json!({"results":[{"batteries":results["batteries"],"percent":results["percent"],"path":"private-path"}]}),
            )
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    let schema = &seen[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["function"]["name"] == "propose")
        .unwrap()["function"]["parameters"]["properties"]["profile"]["properties"]["source"]["properties"]
        ["batteries"];
    assert_eq!(schema["maxItems"], 8);
    assert_eq!(
        schema["items"]["properties"]["mute"]["properties"]["mask"]["type"],
        "integer"
    );
    let content = seen[1]["messages"][3]["content"].as_str().unwrap();
    assert!(!content.contains("private-path"));
    let parsed: Value = serde_json::from_str(content).unwrap();
    assert_eq!(parsed["results"][0]["percent"], 38);
    assert_eq!(parsed["results"][0]["batteries"][1]["charging"], true);
}

#[test]
fn model_gets_unit_guidance_and_only_declared_numeric_state_codes() {
    let (result, requests) = mock(
        &Job::new(),
        vec![tool("status", json!({})), done()],
        |_, _| {
            Ok(json!({"profile":{"source":{"batteries":[{
            "scale":"state","states":[{"label":"low","raw":1}],
            "status":{"offset":4,"mask":3,"states":[{"label":"sleeping","raw":2}]},
            "raw":"private-path"
        }]}},"tested":{"raw":42,"states":[{"raw":"private-path","label":"bad"}]}}))
        },
    );
    assert!(result.is_ok(), "{result:?}");
    let instruction = requests[0]["messages"][0]["content"].as_str().unwrap();
    for term in [
        "source.batteries[]",
        "bars",
        "state",
        "estimate",
        "expect.level",
        "expect.batteries[].status",
        crate::assist::recognition_guide("en"),
    ] {
        assert!(instruction.contains(term), "missing {term}");
    }
    let status: Value =
        serde_json::from_str(requests[1]["messages"][3]["content"].as_str().unwrap()).unwrap();
    let cell = &status["profile"]["source"]["batteries"][0];
    assert_eq!(cell["states"][0]["raw"], 1);
    assert_eq!(cell["status"]["states"][0]["raw"], 2);
    assert!(cell.get("raw").is_none());
    assert!(status["tested"].get("raw").is_none());
    assert!(status["tested"]["states"][0].get("raw").is_none());
    let tools = requests[0]["tools"].as_array().unwrap();
    let replay = &tools
        .iter()
        .find(|t| t["function"]["name"] == "replay")
        .unwrap()["function"]["parameters"]["properties"];
    let propose = &tools
        .iter()
        .find(|t| t["function"]["name"] == "propose")
        .unwrap()["function"]["parameters"]["properties"];
    let cell = &propose["profile"]["properties"]["source"]["properties"]["batteries"]["items"]["properties"];
    assert_eq!(
        cell["scale"]["enum"],
        json!(["percent", "bars", "state", "estimate"])
    );
    assert_eq!(cell["states"]["maxItems"], 32);
    assert_eq!(
        cell["status"]["properties"]["states"]["items"]["properties"]["raw"]["maximum"],
        255
    );
    let checks = &replay["frames"]["items"]["properties"]["expect"]["properties"];
    assert_eq!(checks["level"]["type"], "string");
    assert_eq!(
        checks["batteries"]["items"]["properties"]["status"]["type"],
        "string"
    );
}

#[test]
fn model_can_prepare_queries_and_split_reports_but_never_authorize_or_observe_raw_frames() {
    let query = json!({"type":"output","bytes":[9,16,0,0],"timeoutMs":500});
    let profile = json!({"source":{"query":query,"reports":[{"query":query}],"bytes":[55,66]}});
    let (answer, requests) = mock(
        &Job::new(),
        vec![
            tool("status", json!({})),
            tool("schema", json!({})),
            tool(
                "propose",
                json!({"profile":profile,"evidence":"documented battery request"}),
            ),
            tool("test", json!({})),
            done(),
        ],
        |name, _| match name {
            "status" => Ok(
                json!({"requiresConfirmation":true,"profile":profile,"tested":{"query":query,"bytes":[9,16,0,0],"raw":"private-path"}}),
            ),
            "schema" => Ok(
                json!({"query":{"properties":{"bytes":{"type":"array","items":{"type":"integer"}}}}}),
            ),
            "propose" => Ok(profile.clone()),
            "test" => Ok(json!({"requiresConfirmation":true,"hardwareRead":false})),
            _ => panic!("unexpected tool"),
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    let tools = requests[0]["tools"].as_array().unwrap();
    let tool_fields = |name: &str| {
        &tools
            .iter()
            .find(|t| t["function"]["name"] == name)
            .unwrap()["function"]["parameters"]["properties"]
    };
    let fields = &tool_fields("propose")["profile"]["properties"]["source"]["properties"];
    assert_eq!(fields["query"]["properties"]["bytes"]["maxItems"], 256);
    assert_eq!(fields["reports"]["maxItems"], 7);
    assert_eq!(
        fields["reports"]["items"]["properties"]["query"]["properties"]["timeoutMs"]["maximum"],
        1000
    );
    let part = &fields["batteries"]["items"]["properties"];
    for field in [
        part,
        &part["status"]["properties"],
        &part["charge"]["properties"],
    ] {
        assert_eq!(field["report"]["maximum"], 7);
    }
    assert_eq!(tool_fields("template")["reportIndices"]["maxItems"], 8);
    assert_eq!(
        tool_fields("replay")["frames"]["items"]["properties"]["hex"]["anyOf"][1]["type"],
        "array"
    );
    let result = |idx: usize| {
        serde_json::from_str::<Value>(
            requests.last().unwrap()["messages"][idx]["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap()
    };
    let status = result(3);
    assert_eq!(status["requiresConfirmation"], true);
    assert!(status["profile"]["source"].get("bytes").is_none());
    assert_eq!(status["profile"]["source"]["query"], query);
    assert_eq!(status["profile"]["source"]["reports"][0]["query"], query);
    assert!(status["tested"]["query"].get("bytes").is_none());
    assert!(status["tested"].get("bytes").is_none());
    assert_eq!(result(5)["query"]["properties"]["bytes"]["type"], "array");
    assert_eq!(result(7)["source"]["query"], query);
    assert_eq!(result(9)["requiresConfirmation"], true);
    assert_eq!(result(9)["hardwareRead"], false);
    let (err, _) = mock(
        &Job::new(),
        vec![tool("test", json!({"confirmQuery":true}))],
        no_tool,
    );
    assert!(err.is_err());
}

// All "live" inputs here are synthetic. The provider only sees HTTP JSON,
// never an HID device, a real grant, or a precomputed answer.
fn vendor_task() -> Value {
    let report = |kind: &str, id: u8| {
        json!({"vid":4660,"pid":49154,"usagePage":65281,"usage":1,
        "type":kind,"reportId":id,"length":5,"path":"private-path"})
    };
    json!({"vid":4660,"pid":49154,"name":"Mock receiver","reports":[report("input",4),report("feature",9),report("input",0)],
    "live":{"recipient":"builtin","canCapture":true,"reports":[1,2],"remaining":22,"token":"private-path","captures":[
        {"seq":1,"source":"read","reports":[1],"label":"41% unplugged","hex":["09 EA 29 00 21"],"path":"private-path"},
        {"seq":2,"source":"read","reports":[1],"label":"72% charging","hex":["09 EA 48 04 22"],"raw":"private-path"}
    ]}})
}

// Entirely synthetic transaction stream. Unknown host metadata must never
// leave the adapter, even when the caller has both grants.
fn usb_trace(seq: u8, reply: &str) -> Value {
    json!({"seq":seq,"label":"","serial":"private-path","events":[
        {"ms":13,"incoming":false,"kind":"output","hex":"07 AA 01 00","host":"private-path"},
        {"ms":42,"incoming":true,"kind":"feature","hex":reply,"irp":"private-path"}
    ]})
}

fn usb_task() -> Value {
    let mut task = vendor_task();
    let d = &mut task["reports"][1];
    d["outputIds"] = json!([7]);
    d["outputLength"] = json!(4);
    d["featureIds"] = json!([9, 10]);
    d["featureLength"] = json!(5);
    task["live"]["usb"] = json!({"remaining":5,"running":false,"pcap":"private-path",
        "traces":[usb_trace(1,"09 EA 29 00 21")]});
    task
}

#[test]
fn query_only_receivers_can_share_reviewed_replies_and_observe_usb_without_passive_reads() {
    for allow_usb in [false, true] {
        let mut task = if allow_usb { usb_task() } else { vendor_task() };
        task["canSample"] = json!(false);
        task["suggestedSource"] = json!("observeVendor");
        task["live"]["canCapture"] = json!(false);
        task["live"]["captures"] = json!([{"seq":1,"source":"query","reports":[1],"label":"desktop trial","hex":["09 EA 29 00 21"]}]);
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            task,
            vec![done()],
            no_tool,
        );
        assert!(answer.is_ok());
        let tools = seen[0]["tools"].as_array().unwrap();
        let has = |name: &str| tools.iter().any(|t| t["function"]["name"] == name);
        assert!(!has("capture"));
        assert_eq!(has("usbCapture"), allow_usb);
        let context: Value =
            serde_json::from_str(seen[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(context["canSample"], false);
        assert_eq!(context["suggestedSource"], "observeVendor");
        assert_eq!(context["live"]["canCapture"], false);
        assert_eq!(context["live"]["captures"][0]["source"], "query");
        assert_eq!(context["live"]["usb"].is_object(), allow_usb);
    }
}

#[test]
fn usb_refresh_requires_two_controls_before_an_offline_replay_and_desktop_review() {
    fn model(turn: usize, body: &Value) -> String {
        let history = body["messages"].as_array().unwrap();
        let read =
            |m: &Value| serde_json::from_str::<Value>(m["content"].as_str().unwrap()).unwrap();
        let result = |name: &str| {
            read(
                history
                    .iter()
                    .find(|m| m["tool_call_id"] == format!("call-{name}"))
                    .unwrap(),
            )
        };
        let initial = read(&history[1]);
        let first = &initial["live"]["usb"]["traces"][0]["events"];
        match turn {
            0 => {
                assert_eq!(body["tools"].as_array().unwrap().len(), 17);
                assert!(
                    history[0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("Never pair across missing events")
                );
                assert_eq!(first.as_array().unwrap().len(), 2);
                assert!(!body.to_string().contains("09 EA 48 04 23"));
                tool("usbCapture", json!({"durationMs":3000}))
            }
            1 => {
                let fresh = result("usbCapture");
                assert_eq!(fresh["hardwareRead"], true);
                assert_eq!(fresh["usb"]["remaining"], 4);
                let second = &fresh["usb"]["traces"][0]["events"];
                assert_eq!(first[0], second[0]);
                let decode = |hex: &Value| {
                    hex.as_str()
                        .unwrap()
                        .split(' ')
                        .map(|b| u8::from_str_radix(b, 16).unwrap())
                        .collect::<Vec<_>>()
                };
                let reply = [first, second].map(|events| {
                    assert_eq!(events[0]["incoming"], false);
                    assert_eq!(events[1]["incoming"], true);
                    assert!(
                        events[1]["ms"].as_u64().unwrap() - events[0]["ms"].as_u64().unwrap()
                            <= 500
                    );
                    decode(&events[1]["hex"])
                });
                let controls = &initial["live"]["captures"];
                let offset = (1..reply[0].len())
                    .find(|&i| {
                        (0..2).all(|j| {
                            let label = controls[j]["label"].as_str().unwrap();
                            label.starts_with(&format!("{}%", reply[j][i]))
                                && decode(&controls[j]["hex"][0])[i] == reply[j][i]
                        })
                    })
                    .unwrap();
                assert_eq!(reply[0][..offset], reply[1][..offset]);
                let descriptor = initial["reports"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["type"] == first[1]["kind"] && r["reportId"] == reply[0][0])
                    .unwrap();
                let profile = json!({"name":initial["name"],"kind":"other","intervalSec":30,"source":{
                    "vid":initial["vid"],"pid":initial["pid"],"usagePage":descriptor["usagePage"],"usage":descriptor["usage"],
                    "type":descriptor["type"],"reportId":descriptor["reportId"],"length":descriptor["length"],
                    "offset":offset,"mask":255,"min":0,"max":100,"prefix":&reply[0][1..offset],
                    "query":{"type":first[0]["kind"],"bytes":decode(&first[0]["hex"])}
                }});
                let frames = [first, second].map(|events| json!({"hex":events[1]["hex"]}));
                ok(
                    json!({"role":"assistant","tool_calls":[call("validate",json!({"profile":profile})),call("replay",json!({"profile":profile,"frames":frames}))]}),
                )
            }
            2 => {
                let replay = result("replay");
                assert_eq!(replay["hardwareRead"], false);
                assert_eq!(replay["results"][0]["percent"], 41);
                assert_eq!(replay["results"][1]["percent"], 72);
                tool(
                    "propose",
                    json!({"profile":result("validate"),"evidence":"Two identical refresh requests and matching responses. Replayed both labeled levels. Desktop review required."}),
                )
            }
            3 => {
                assert_eq!(
                    result("propose")["source"]["query"]["bytes"],
                    json!([7, 170, 1, 0])
                );
                done()
            }
            _ => unreachable!(),
        }
    }
    let mut called = Vec::new();
    let (answer, _) = mock_responder(
        Format::ChatCompletions,
        &Job::new(),
        usb_task(),
        4,
        model,
        |name, args| {
            called.push(name.to_owned());
            match name {
                "usbCapture" => {
                    assert_eq!(args, json!({"durationMs":3000}));
                    Ok(
                        json!({"hardwareRead":true,"device":"private-path","usb":{"remaining":4,"running":false,"traces":[usb_trace(2,"09 EA 48 04 23")]}}),
                    )
                }
                "validate" | "propose" => crate::hid::custom::command("validate", args),
                "replay" => mock_replay(&args),
                _ => panic!("No command may be sent from this simulation"),
            }
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(called, ["usbCapture", "validate", "replay", "propose"]);
}

#[test]
fn usb_tools_cannot_be_granted_by_a_client_status_or_tool_argument() {
    let task = usb_task();
    let (mut practice, _) = crate::assist::practice_tools("en");
    practice["live"] = task["live"].clone();
    let mut client = task.clone();
    client["live"]["recipient"] = json!("client");
    let mut malformed = task.clone();
    malformed["live"]["usb"]["remaining"] = json!(9);
    for context in [vendor_task(), practice, client, malformed] {
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            context,
            vec![tool("status", json!({})), tool("usbCapture", json!({}))],
            |name, _| {
                assert_eq!(name, "status");
                Ok(task.clone())
            },
        );
        assert!(answer.is_err());
        assert!(
            !seen[1]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["function"]["name"] == "usbCapture")
        );
        assert!(!seen[1].to_string().contains("07 AA 01 00"));
    }
    for args in [
        json!({"durationMs":1999}),
        json!({"durationMs":60001}),
        json!({"confirmLark":true}),
        json!({"label":"query"}),
        json!({"reports":[0]}),
    ] {
        let (answer, _) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            task.clone(),
            vec![tool("usbCapture", args)],
            no_tool,
        );
        assert!(answer.is_err());
    }
}

#[test]
fn usb_direction_lengths_report_ids_and_trace_bounds_are_checked_before_upload() {
    let base = usb_trace(2, "09 EA 48 04 23");
    let overflow = vec![base["events"][0].clone(); 129];
    for (path, value) in [
        ("/events/0/hex", json!("08 AA 01 00")),
        ("/events/0/hex", json!("07 AA 01")),
        ("/events/0/hex", json!("07 AA 01 GG")),
        ("/events/0/incoming", json!(true)),
        ("/events/0/kind", json!("feature")),
        ("/events/1/hex", json!("0A EA 48 04 23")), // allowed only for sending
        ("/events/1/hex", json!("09 EA 48 04 23 FF")),
        ("/events/1/ms", json!(1)),
        ("/events/1/kind", json!("input")),
        (
            "/events/1",
            json!({"ms":42,"incoming":true,"kind":"input","hex":"04 EA 48 04 23"}),
        ),
        ("/events", json!(overflow)),
        ("/label", json!("hidden\nfield")),
        ("/label", json!(r"\\?\HID#private-path")),
        ("/seq", json!(3)),
    ] {
        let mut trace = base.clone();
        *trace.pointer_mut(path).unwrap() = value;
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            usb_task(),
            vec![tool("usbCapture", json!({}))],
            |_, _| {
                Ok(
                    json!({"hardwareRead":true,"usb":{"remaining":4,"running":false,"traces":[trace]}}),
                )
            },
        );
        assert!(answer.is_err(), "{path}");
        assert_eq!(seen.len(), 1);
    }
}

#[test]
fn usb_stop_and_secrets_prevent_sending_a_completed_observation() {
    for label in [None, Some(KEY), Some(TOKEN)] {
        let job = Job::new();
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &job,
            usb_task(),
            vec![tool("usbCapture", json!({}))],
            |name, _| {
                assert_eq!(name, "usbCapture");
                let mut trace = usb_trace(2, "09 EA 48 04 23");
                if let Some(value) = label {
                    trace["label"] = json!(value);
                } else {
                    job.cancelled.store(true, SeqCst);
                }
                Ok(
                    json!({"hardwareRead":true,"usb":{"remaining":4,"running":false,"traces":[trace]}}),
                )
            },
        );
        assert!(answer.is_err());
        assert_eq!(seen.len(), 1);
        assert!(!seen[0].to_string().contains("09 EA 48 04 23"));
    }
}

#[test]
fn usb_large_traces_keep_complete_repeated_pairs_with_explicit_gaps() {
    let mut task = usb_task();
    task["reports"][2]["length"] = json!(256);
    let frame = format!("00{}", " 55".repeat(255));
    let mut events = (0..128)
        .map(|ms| json!({"ms":ms,"incoming":true,"kind":"input","hex":frame}))
        .collect::<Vec<_>>();
    for ms in [43, 83] {
        events[ms] = json!({"ms":ms,"incoming":false,"kind":"feature","hex":"0A AB 01 02 03"});
    }
    let traces = (1..=6)
        .map(|seq| json!({"seq":seq,"label":"baseline","events":events}))
        .collect::<Vec<_>>();
    task["live"]["usb"] = json!({"remaining":0,"running":false,"traces":traces});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        task,
        vec![done()],
        no_tool,
    );
    assert!(answer.is_ok(), "{answer:?}");
    let data: Value =
        serde_json::from_str(seen[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
    let traces = data["live"]["usb"]["traces"].as_array().unwrap();
    assert_eq!(traces.len(), 6);
    for trace in traces {
        let indices: Vec<usize> = serde_json::from_value(trace["eventIndices"].clone()).unwrap();
        assert!(indices.windows(2).all(|p| p[0] < p[1]));
        assert!([43, 44, 83, 84].iter().all(|i| indices.contains(i)));
        assert_eq!(trace["omittedEvents"], 128 - indices.len());
        for (i, &original) in indices.iter().enumerate() {
            assert_eq!(trace["events"][i], events[original]);
        }
    }
}

fn mock_replay(args: &Value) -> Result<Value> {
    let results = args["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| {
            crate::hid::custom::command(
                "preview",
                json!({"profile":args["profile"],"packet":frame["hex"]}),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"hardwareRead":false,"results":results}))
}

#[test]
fn authorized_model_infers_fields_from_labeled_frames_and_fresh_controls() {
    fn model(turn: usize, body: &Value) -> String {
        let history = body["messages"].as_array().unwrap();
        let initial: Value = serde_json::from_str(history[1]["content"].as_str().unwrap()).unwrap();
        let result = |name: &str| {
            let msg = history
                .iter()
                .find(|m| m["tool_call_id"] == format!("call-{name}"))
                .unwrap();
            serde_json::from_str::<Value>(msg["content"].as_str().unwrap()).unwrap()
        };
        let prior = &initial["live"]["captures"];
        match turn {
            0 => {
                assert_eq!(body["max_tokens"], 4096);
                assert_eq!(body["tools"].as_array().unwrap().len(), 16);
                assert!(
                    history[0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("live.reports")
                );
                assert!(initial["candidate"].is_null());
                assert_eq!(initial["live"]["reports"], json!([1, 2]));
                assert_eq!(prior[0]["label"], "41% unplugged");
                assert_eq!(
                    initial["live"]["analysis"][0]["fields"][0]["positions"][0]["offset"],
                    2
                );
                assert!(!body.to_string().contains("09 EA 48 04 23"));
                tool("capture", json!({"reports":[1],"count":2}))
            }
            1 => {
                let fresh = result("capture");
                assert_eq!(fresh["hardwareRead"], true);
                assert_eq!(fresh["remaining"], 20);
                let baseline = &prior[0];
                let changed = &prior[1];
                let index = baseline["reports"][0].as_u64().unwrap() as usize;
                let descriptor = &initial["reports"][index];
                let decode = |row: &Value| {
                    row["hex"][0]
                        .as_str()
                        .unwrap()
                        .split_ascii_whitespace()
                        .map(|b| u8::from_str_radix(b, 16).unwrap())
                        .collect::<Vec<_>>()
                };
                let pct = |row: &Value| {
                    row["label"]
                        .as_str()
                        .unwrap()
                        .split('%')
                        .next()
                        .unwrap()
                        .parse::<u8>()
                        .unwrap()
                };
                let a = decode(baseline);
                let b = decode(changed);
                let controls = fresh["captures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(decode)
                    .collect::<Vec<_>>();
                let changes = (1..b.len())
                    .filter(|&i| a[i] != b[i] && controls.iter().all(|v| v[i] == b[i]))
                    .collect::<Vec<_>>();
                let level = *changes
                    .iter()
                    .find(|&&i| a[i] == pct(baseline) && b[i] == pct(changed))
                    .unwrap();
                let bit = *changes
                    .iter()
                    .find(|&&i| i != level && (a[i] ^ b[i]).is_power_of_two())
                    .unwrap();
                let profile = json!({"name":initial["name"],"kind":"other","intervalSec":30,"source":{
                    "vid":initial["vid"],"pid":initial["pid"],"usagePage":descriptor["usagePage"],"usage":descriptor["usage"],
                    "type":descriptor["type"],"reportId":descriptor["reportId"],"length":descriptor["length"],
                    "offset":level,"mask":255,"min":0,"max":100,"charge":{"offset":bit,"mask":a[bit]^b[bit]}
                }});
                let frames = prior
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| json!({"hex":row["hex"][0]}))
                    .collect::<Vec<_>>();
                ok(
                    json!({"role":"assistant","tool_calls":[call("validate",json!({"profile":profile})),call("replay",json!({"profile":profile,"frames":frames}))]}),
                )
            }
            2 => {
                let replay = result("replay");
                assert_eq!(replay["hardwareRead"], false);
                assert_eq!(replay["results"][0]["percent"], 41);
                assert_eq!(replay["results"][1]["percent"], 72);
                assert_eq!(replay["results"][1]["charging"], true);
                tool(
                    "propose",
                    json!({"profile":result("validate"),"evidence":"Two labeled levels with different charging states, checked against repeated controls"}),
                )
            }
            3 => tool("test", json!({})),
            4 => {
                assert_eq!(result("test")["percent"], 71);
                assert_eq!(result("test")["charging"], true);
                done()
            }
            _ => unreachable!(),
        }
    }
    let mut proposal = Value::Null;
    let (answer, seen) = mock_responder(
        Format::ChatCompletions,
        &Job::new(),
        vendor_task(),
        5,
        model,
        |name, args| match name {
            "capture" => {
                assert_eq!(args, json!({"reports":[1],"count":2}));
                Ok(
                    json!({"hardwareRead":true,"remaining":20,"serial":"private-path","captures":[
                        {"seq":3,"reports":[1],"source":"read","label":"","hex":["09 EA 48 04 23"],"token":"private-path"},
                        {"seq":4,"reports":[1],"source":"read","label":"","hex":["09 EA 48 04 24"]}
                    ]}),
                )
            }
            "validate" => crate::hid::custom::command("validate", args),
            "replay" => mock_replay(&args),
            "propose" => {
                proposal = crate::hid::custom::command("validate", args)?;
                Ok(proposal.clone())
            }
            "test" => crate::hid::custom::command(
                "preview",
                json!({"profile":proposal,"packet":"09 EA 47 04 25"}),
            ),
            _ => panic!("unexpected operation"),
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(proposal["source"]["offset"], 2);
    assert_eq!(proposal["source"]["charge"]["mask"], 4);
    assert!(!seen.last().unwrap().to_string().contains("09 EA 47 04 25"));
}

#[test]
fn capture_requires_a_builtin_grant_and_never_expands_to_another_task() {
    let task = vendor_task();
    let (mut practice, _) = crate::assist::practice_tools("en");
    practice["live"] = task["live"].clone();
    let mut blocked = vec![json!({}), practice];
    for (path, value) in [
        ("/live/recipient", json!("client")),
        ("/live/reports", json!([2, 2])),
        ("/live/reports", json!([1, 99])),
        ("/reports/1/usagePage", json!(1)),
        ("/reports/1/usage", json!(0)),
        ("/reports/1/vid", json!(555)),
        ("/reports/1/length", json!(257)),
        ("/reports/2/reportId", json!(256)),
        ("/reports/2/type", json!("output")),
    ] {
        let mut c = task.clone();
        *c.pointer_mut(path).unwrap() = value;
        blocked.push(c);
    }
    for context in blocked {
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            context,
            vec![tool("capture", json!({}))],
            no_tool,
        );
        assert!(answer.is_err());
        assert!(
            !seen[0]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["function"]["name"] == "capture")
        );
        assert!(!seen[0].to_string().contains("09 EA 29 00 21"));
    }
    for args in [
        json!({"reports":[0]}),
        json!({"reports":[1,1]}),
        json!({"count":4}),
        json!({"query":true}),
    ] {
        let (answer, _) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            task.clone(),
            vec![tool("capture", args)],
            no_tool,
        );
        assert!(answer.is_err());
    }
    let (answer, seen) = mock(
        &Job::new(),
        vec![tool("status", json!({})), done()],
        |_, _| Ok(task.clone()),
    );
    assert!(answer.is_ok());
    assert!(!seen[1].to_string().contains("09 EA 29 00 21"));
}

#[test]
fn revocation_stops_an_in_flight_capture_before_the_next_model_request() {
    let job = Job::new();
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &job,
        vendor_task(),
        vec![tool("capture", json!({"reports":[1]}))],
        |name, _| {
            assert_eq!(name, "capture");
            job.cancelled.store(true, SeqCst);
            Ok(json!({"hardwareRead":true,"remaining":21,"captures":[
                {"seq":3,"source":"read","reports":[1],"label":"","hex":["09 EA 48 04 25"]}
            ]}))
        },
    );
    assert_eq!(answer.unwrap_err(), CANCELLED);
    assert_eq!(seen.len(), 1);
    assert_eq!(job.requests.load(SeqCst), 1);
    assert!(!seen[0].to_string().contains("09 EA 48 04 25"));
    for secret in [KEY, TOKEN] {
        let mut task = vendor_task();
        task["live"]["captures"][0]["label"] = json!(secret);
        let job = Job::new();
        let (answer, seen) = mock_context(Format::ChatCompletions, &job, task, vec![], no_tool);
        assert!(answer.unwrap_err().contains("密钥或会话标识"));
        assert!(seen.is_empty());
        assert_eq!(job.requests.load(SeqCst), 0);
    }
}

#[test]
fn capture_checks_requested_subset_id_length_and_source_before_upload() {
    for (field, value) in [
        ("reports", json!([2])),
        ("reports", json!([0])),
        ("hex", json!(["08 EA 48 04 25"])),
        ("hex", json!(["09 EA 48"])),
        ("hex", json!(["09 AE 48 04 GG"])),
        ("source", json!("query")),
        ("label", json!("untrusted\nprivate-path")),
        ("label", json!(r"\\?\HID#private-path")),
        ("label", json!("hid#private-path")),
        ("label", json!("x".repeat(81))),
    ] {
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            vendor_task(),
            vec![tool("capture", json!({"reports":[1]}))],
            |_, _| {
                let mut row = json!({"seq":3,"source":"read","label":"","reports":[1],"hex":["09 EA 48 04 25"]});
                row[field] = value.clone();
                Ok(json!({"hardwareRead":true,"remaining":21,"captures":[row]}))
            },
        );
        assert!(answer.is_err());
        assert_eq!(seen.len(), 1);
    }
}

#[test]
fn reviewed_query_replies_and_report_zero_are_only_exposed_on_trusted_paths() {
    let mut task = vendor_task();
    task["live"]["captures"][0] = json!({"seq":1,"source":"query","reports":[1,1],"label":"desktop trial","hex":["09 01 02 03 04","09 02 01 03 14"]});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        task.clone(),
        vec![
            tool("status", json!({})),
            tool("capture", json!({})),
            done(),
        ],
        |name, _| match name {
            "status" => Ok(task.clone()),
            "capture" => Ok(
                json!({"hardwareRead":true,"remaining":21,"captures":[{"seq":3,"source":"read","reports":[1,2],"label":"","hex":["09 EA 48 04 25","00 08 07 01 04"]}]}),
            ),
            _ => unreachable!(),
        },
    );
    assert!(answer.is_ok());
    let history = &seen[2]["messages"];
    let item =
        |i: usize| serde_json::from_str::<Value>(history[i]["content"].as_str().unwrap()).unwrap();
    for i in [1, 3] {
        assert_eq!(item(i)["live"]["captures"][0], task["live"]["captures"][0]);
    }
    assert_eq!(item(5)["captures"][0]["hex"][1], "00 08 07 01 04");
}

#[test]
fn authorized_history_keeps_first_and_latest_groups_without_splitting_frames() {
    let mut task = vendor_task();
    let descriptors=(0..8).map(|id|json!({"vid":4660,"pid":49154,"usagePage":65281,"usage":1,"type":"feature","reportId":id,"length":256})).collect::<Vec<_>>();
    task["reports"] = json!(descriptors);
    let indexes = (0..8).collect::<Vec<_>>();
    let packets = indexes
        .iter()
        .map(|id| format!("{id:02X}{}", " 55".repeat(255)))
        .collect::<Vec<_>>();
    let rows = (1..=24)
        .map(|seq| json!({"seq":seq,"source":"read","reports":indexes,"label":"","hex":packets}))
        .collect::<Vec<_>>();
    task["live"] = json!({"recipient":"builtin","canCapture":true,"reports":indexes,"remaining":0,"captures":rows});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        task.clone(),
        vec![done()],
        no_tool,
    );
    assert!(answer.is_ok());
    let first: Value =
        serde_json::from_str(seen[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
    let retained = first["live"]["captures"].as_array().unwrap();
    assert_eq!(retained.first().unwrap(), &task["live"]["captures"][0]);
    assert_eq!(retained.last().unwrap(), &task["live"]["captures"][23]);
    assert_eq!(first["live"]["omittedGroups"], 24 - retained.len());
}

#[test]
fn synthetic_challenge_solves_an_unknown_layout_from_tool_captures_only() {
    let (context, mut invoke) = crate::assist::practice_tools("en");
    let job = Job::new();
    // A plain function cannot capture a fixture profile or the simulator state.
    // The only data available for inference is the serialized provider request.
    fn respond(turn: usize, body: &Value) -> String {
        let history = body["messages"].as_array().unwrap();
        let initial: Value = serde_json::from_str(history[1]["content"].as_str().unwrap()).unwrap();
        let results = |tool_name: &str| {
            history
                .iter()
                .filter(|m| m["tool_call_id"] == format!("call-{tool_name}"))
                .map(|m| serde_json::from_str::<Value>(m["content"].as_str().unwrap()).unwrap())
                .collect::<Vec<Value>>()
        };
        assert_eq!(initial["practice"], true);
        assert_eq!(initial["hardwareRead"], false);
        assert_eq!(initial["captures"], json!([]));
        assert_eq!(initial["actions"].as_array().unwrap().len(), 7);
        assert!(initial["exercise"].is_null() && initial["candidate"].is_null());
        for field in ["protocol", "ruleExample", "sample", "tested"] {
            assert!(initial.get(field).is_none(), "{field}");
        }
        match turn {
            0 => {
                assert_eq!(history.len(), 2);
                assert_eq!(body["max_tokens"], 4096);
                let tools = body["tools"].as_array().unwrap();
                assert_eq!(tools.len(), 8);
                let declaration = |name: &str| {
                    &tools
                        .iter()
                        .find(|t| t["function"]["name"] == name)
                        .unwrap()["function"]["parameters"]
                };
                assert!(declaration("sample")["properties"]["actions"].is_object());
                assert!(!declaration("propose").to_string().contains("\"query\""));
                tool("sample", json!({"actions":["observe","observe"]}))
            }
            1 => {
                let batches = results("sample");
                assert_eq!(batches.len(), 1);
                let baseline = &batches[0]["captures"];
                assert_eq!(baseline.as_array().unwrap().len(), 2);
                assert!(
                    baseline
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|v| v["action"] == "observe")
                );
                let actions = initial["actions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|a| *a != "observe")
                    .collect::<Vec<_>>();
                tool("sample", json!({"actions":actions}))
            }
            2 => {
                let batches = results("sample");
                assert_eq!(batches.len(), 2);
                assert!(
                    batches
                        .iter()
                        .all(|batch| batch["hardwareRead"] == false && batch["practice"] == true)
                );
                let observations = batches
                    .iter()
                    .flat_map(|b| b["captures"].as_array().unwrap())
                    .cloned()
                    .collect::<Vec<_>>();
                assert_eq!(observations.len(), 8);
                let frames = observations
                    .iter()
                    .map(|c| json!({"hex":c["hex"]}))
                    .collect::<Vec<_>>();
                let profile = crate::assist::practice_infer(&initial, &Value::Array(observations));
                ok(json!({"role":"assistant","tool_calls":[
                    call("validate",json!({"profile":profile})),
                    call("replay",json!({"profile":profile,"frames":frames}))
                ]}))
            }
            3 => {
                let replay = &results("replay")[0];
                assert_eq!(replay["hardwareRead"], false);
                let rows = replay["results"].as_array().unwrap();
                assert_eq!(rows.len(), 8);
                assert!(rows.iter().all(|r| r["decoded"] == true));
                assert_eq!(rows[0]["batteries"], rows[1]["batteries"]);
                tool(
                    "propose",
                    json!({"profile":results("validate")[0],"evidence":"Repeated baseline and isolated changes in each action. Checked all captured cases."}),
                )
            }
            4 => {
                assert_eq!(body["max_tokens"], 1200);
                assert!(results("propose")[0]["source"].is_object());
                tool("test", json!({}))
            }
            5 => {
                let result = &results("test")[0];
                assert_eq!(result["hardwareRead"], false);
                assert_eq!(result["practice"], true);
                assert_eq!(result["exercise"]["passed"], true);
                assert!(
                    result["exercise"]["cases"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|c| c["id"].is_string() && c["matched"] == true)
                );
                done()
            }
            _ => panic!("too many turns"),
        }
    }
    let (answer, seen) = mock_responder(
        Format::ChatCompletions,
        &job,
        context,
        6,
        respond,
        &mut invoke,
    );
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(seen.len(), 6);
    assert_eq!(job.tools.load(SeqCst), 6);
    let status = invoke("status", json!({})).unwrap();
    assert_eq!(status["exercise"]["passed"], true);
    assert_eq!(status["hardwareRead"], false);
    let followup = invoke("inspect", json!({})).unwrap();
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        followup,
        vec![tool("status", json!({})), done()],
        &mut invoke,
    );
    assert!(answer.is_ok());
    for row in [1usize, 3] {
        let visible: Value =
            serde_json::from_str(seen[1]["messages"][row]["content"].as_str().unwrap()).unwrap();
        for field in ["captures", "actions", "exercise"] {
            assert_eq!(visible[field], status[field], "{field}");
        }
    }
}

#[test]
fn challenge_supports_one_batch_and_keeps_capture_bytes_out_of_the_system_prompt() {
    for locale in ["en", "zh-CN", "zh-TW"] {
        let (mut context, mut invoke) = crate::assist::practice_tools(locale);
        context["language"] = json!(locale);
        let mut actions = context["actions"].as_array().unwrap().clone();
        actions.push(json!("observe"));
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            context,
            vec![tool("sample", json!({"actions":actions})), done()],
            &mut invoke,
        );
        assert!(answer.is_ok(), "{answer:?}");
        let first = &seen[0]["messages"];
        let prompt = first[0]["content"].as_str().unwrap();
        assert!(prompt.contains("observe twice") && prompt.contains("exercise.passed"));
        let sent: Value =
            serde_json::from_str(seen[1]["messages"][3]["content"].as_str().unwrap()).unwrap();
        assert_eq!(sent["captures"].as_array().unwrap().len(), 8);
        for capture in sent["captures"].as_array().unwrap() {
            for frame in capture["hex"].as_array().unwrap() {
                assert!(!first.to_string().contains(frame.as_str().unwrap()));
            }
        }
    }
}

#[test]
fn real_devices_never_accept_action_batches_or_disclose_capture_frames() {
    let (answer, seen) = mock(
        &Job::new(),
        vec![tool("sample", json!({"actions":["observe"]}))],
        no_tool,
    );
    assert!(answer.is_err());
    let sample = seen[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["function"]["name"] == "sample")
        .unwrap();
    assert!(!sample.to_string().contains("actions"));
    let (answer, seen) = mock(
        &Job::new(),
        vec![tool("sample", json!({})), tool("status", json!({})), done()],
        |_, _| {
            Ok(json!({
                "practice":true,"protocol":"private-path","exercise":{"cases":[{"id":"private-path"}]},
                "actions":["observe"],"hardwareRead":false,"captures":[{"action":"observe","hex":["private-path"]}],
                "tested":{"id":"private-path","hex":"private-path","packets":["private-path"],"percent":42},
                "fields":[{"hex":"private-path","raw":"private-path","percent":73}]
            }))
        },
    );
    assert!(answer.is_ok());
    let content = |i: usize| {
        serde_json::from_str::<Value>(seen[2]["messages"][i]["content"].as_str().unwrap()).unwrap()
    };
    assert_eq!(content(3), json!({"fields":[{"percent":73}]}));
    assert_eq!(content(5), json!({"tested":{"percent":42}}));
}

#[test]
fn simulated_challenge_errors_are_safe_and_actionable() {
    let (context, _) = crate::assist::practice_tools("en");
    let errors = [
        ("未知设备挑战仅允许模拟采样，不能操作真实设备。", "practice"),
        ("请先采集全部实验场景，再提交配置。", "coverage"),
        ("本次挑战已达到采样上限。", "sample_limit"),
    ];
    let mut next = errors.iter();
    let (result, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        context,
        vec![
            tool("sample", json!({})),
            tool("sample", json!({})),
            tool("sample", json!({})),
            done(),
        ],
        |_, _| Err(next.next().unwrap().0.to_owned()),
    );
    assert!(result.is_ok(), "{result:?}");
    for (i, (_, code)) in errors.iter().enumerate() {
        let message: Value = serde_json::from_str(
            seen[i + 1]["messages"][3 + i * 2]["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(message["code"], *code);
    }
}

#[test]
fn simulated_samples_reject_unknown_actions_and_strip_untrusted_frame_metadata() {
    let (context, mut invoke) = crate::assist::practice_tools("en");
    for invalid in [
        json!({"actions":[]}),
        json!({"actions":["unknown"]}),
        json!({"actions":vec!["observe";17]}),
    ] {
        let (answer, _) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            context.clone(),
            vec![tool("sample", invalid)],
            no_tool,
        );
        assert!(answer.is_err());
    }
    let args = json!({"actions":["observe"]});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        context,
        vec![tool("sample", args.clone()), tool("sample", args), done()],
        |name, args| {
            let mut result = invoke(name, args)?;
            let captures = result["captures"].as_array_mut().unwrap();
            captures[0]["token"] = json!("private-path");
            captures[0]["raw"] = json!("private-path");
            captures.push(json!({"action":"observe","hex":["private-path","private-path"]}));
            Ok(result)
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    let sample: Value =
        serde_json::from_str(seen[1]["messages"][3]["content"].as_str().unwrap()).unwrap();
    assert_eq!(sample["captures"].as_array().unwrap().len(), 1);
    assert_eq!(sample["captures"][0].as_object().unwrap().len(), 2);
}

#[test]
fn long_protocol_notes_keep_the_complete_tail_through_replay_and_proposal() {
    let profile: Value =
        serde_json::from_str(include_str!("../../docs/custom-device.lark-a2.json")).unwrap();
    let notes = format!("{}尾", "测".repeat(11999));
    let context = json!({"notes":notes,"ruleExample":profile,"reports":[{"outputIds":[85],"outputLength":64}]});
    let frame = format!("55 BB DD 10 80 00 10 01 00 60 {}", "00 ".repeat(54));
    let args = json!({"profile":profile,"frames":[{"hex":frame}]});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        context,
        vec![
            tool("validate", json!({"profile":profile})),
            tool("replay", args),
            tool(
                "propose",
                json!({"profile":profile,"evidence":"Documented HEART_GET for the PC receiver"}),
            ),
            done(),
        ],
        |name, args| match name {
            "validate" | "propose" => crate::hid::custom::command("validate", args),
            "replay" => {
                let decoded = crate::hid::custom::command(
                    "preview",
                    json!({"profile":args["profile"],"packet":args["frames"][0]["hex"]}),
                )?;
                assert_eq!(decoded["percent"], 96);
                Ok(json!({"hardwareRead":false,"results":[decoded]}))
            }
            _ => panic!("unexpected device operation"),
        },
    );
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(seen.len(), 4);
    for (i, request) in seen.iter().enumerate() {
        let device: Value =
            serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(device["notes"], notes);
        assert_eq!(
            device["ruleExample"]["source"]["query"],
            profile["source"]["query"]
        );
        assert_eq!(request["max_tokens"], if i < 3 { 4096 } else { 1200 });
        assert!(request.to_string().len() <= 128 * 1024);
    }
    for tool in seen[0]["tools"].as_array().unwrap() {
        let f = &tool["function"];
        if matches!(f["name"].as_str(), Some("validate" | "replay")) {
            let source = &f["parameters"]["properties"]["profile"]["properties"]["source"];
            assert_eq!(source["type"], "object");
            assert!(
                source["description"]
                    .as_str()
                    .unwrap()
                    .contains("propose.profile.source")
            );
        }
    }
}

#[test]
fn protocol_output_budget_applies_across_formats_only_when_needed() {
    let sample = |notes: &str| json!({"reports":[{"outputIds":[85],"outputLength":64},{"reportId":86}],"notes":notes});
    for (format, reply, path) in [
        (Format::ChatCompletions, done(), "/max_tokens"),
        (
            Format::Responses,
            native(
                json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]}),
            ),
            "/max_output_tokens",
        ),
        (
            Format::Anthropic,
            native(json!({"stop_reason":"end_turn","content":[{"type":"text","text":"OK"}]})),
            "/max_tokens",
        ),
        (
            Format::Gemini,
            native(
                json!({"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[{"text":"OK"}]}}]}),
            ),
            "/generationConfig/maxOutputTokens",
        ),
    ] {
        for (notes, budget) in [("Travel keyboard", 1200), ("55 AA DD 10 40", 4096)] {
            let (result, seen) = mock_context(
                format,
                &Job::new(),
                sample(notes),
                vec![reply.clone()],
                no_tool,
            );
            assert!(result.is_ok(), "{result:?}");
            assert_eq!(seen[0].pointer(path), Some(&json!(budget)));
        }
    }
}

#[test]
fn existing_desktop_result_is_available_without_proposing_or_testing_again() {
    let context = json!({
        "candidate":{"source":{"query":{"type":"feature","bytes":[8,4,0]}}},
        "tested":{"level":"2/4","percent":50,"bytes":[3,8,4],"path":"private-path",
            "batteries":[{"level":"2/4","percent":50,"raw":"private-path","status":"charging"},{"percent":79,"status":"normal"}]},
        "evidence":"Two distinct observations","requiresConfirmation":false
    });
    let (result, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        context,
        vec![done()],
        no_tool,
    );
    assert!(result.is_ok());
    let device: Value =
        serde_json::from_str(seen[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(seen[0]["max_tokens"], 1200);
    assert_eq!(device["evidence"], "Two distinct observations");
    assert_eq!(device["tested"]["level"], "2/4");
    assert!(device["tested"].get("percent").is_none());
    assert!(device["tested"].get("bytes").is_none());
    assert!(device["tested"]["batteries"][0].get("percent").is_none());
    assert_eq!(device["tested"]["batteries"][0]["status"], "charging");
    assert_eq!(device["tested"]["batteries"][1]["percent"], 79);
}

#[test]
fn validation_and_replay_return_only_static_actionable_errors() {
    let calls = vec![
        tool("validate", json!({"profile":{}})),
        tool("validate", json!({"profile":{}})),
        tool("replay", json!({"profile":{},"frames":[{"hex":"0001"}]})),
        done(),
    ];
    let mut index = 0;
    let (result, seen) = mock(&Job::new(), calls, |_, _| {
        index += 1;
        match index {
            1 => Err("字段引用了不存在的报告".into()),
            2 => Err("配置格式错误。private-path".into()),
            _ => Ok(
                json!({"results":[{"decoded":false,"error":"private-path"},{"decoded":false,"error":"报告长度、报告 ID 或固定前缀不匹配"}]}),
            ),
        }
    });
    assert!(result.is_ok());
    let item = |i: usize| {
        serde_json::from_str::<Value>(seen[3]["messages"][i]["content"].as_str().unwrap()).unwrap()
    };
    assert_eq!(item(3)["code"], "report_slot");
    assert_eq!(item(5)["code"], "schema");
    assert_eq!(item(7)["results"][0]["code"], "unavailable");
    assert_eq!(item(7)["results"][1]["code"], "replay");
    assert_eq!(item(7)["results"][1]["decoded"], false);
}

#[test]
fn native_connection_probes_are_one_short_user_message_only() {
    for (format, reply) in [
        (
            Format::Responses,
            json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]}),
        ),
        (
            Format::Anthropic,
            json!({"role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"OK"}]}),
        ),
        (
            Format::Gemini,
            json!({"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[{"text":"OK"}]}}]}),
        ),
    ] {
        let (listener, mut creds) = listen();
        creds.format = format;
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let (_, body) = read_request(&mut s);
            let (history, limit) = match format {
                Format::Responses => (&body["input"], &body["max_output_tokens"]),
                Format::Anthropic => (&body["messages"], &body["max_tokens"]),
                Format::Gemini => (
                    &body["contents"],
                    &body["generationConfig"]["maxOutputTokens"],
                ),
                _ => unreachable!(),
            };
            assert_eq!(history.as_array().unwrap().len(), 1);
            assert_eq!(history[0]["role"], "user");
            assert!(history[0].to_string().contains("Reply only OK."));
            assert_eq!(*limit, 32);
            for field in [
                "tools",
                "instructions",
                "system",
                "systemInstruction",
                "include",
            ] {
                assert!(body.get(field).is_none());
            }
            s.write_all(native(reply).as_bytes()).unwrap();
        });
        let job = Job::new();
        let result = provider::execute(&job, &creds, None);
        assert_eq!(result.unwrap(), "连接成功");
        assert_eq!(job.requests.load(SeqCst), 1);
        server.join().unwrap();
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
        tool(
            "template",
            json!({"report":0,"layout":"dualMic","offsets":[2,3],"write":true}),
        ),
        tool(
            "compose",
            json!({"components":[{"name":"<script>","index":0}]}),
        ),
        tool("diff", json!({"target":1})),
        tool("replay", json!({"profile":{},"frames":[],"confirm":true})),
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

#[test]
fn builtin_usb_background_controls_rebuild_analysis_from_approved_events() {
    for action in ["start", "status", "stop", "analyze"] {
        let (answer, seen) = mock_context(
            Format::ChatCompletions,
            &Job::new(),
            usb_task(),
            vec![
                tool(
                    "usbCapture",
                    if action == "start" {
                        json!({"action":action,"label":"L=72% R=2/4"})
                    } else {
                        json!({"action":action})
                    },
                ),
                done(),
            ],
            |name, args| {
                assert_eq!(name, "usbCapture");
                assert_eq!(args["action"], action);
                if action == "start" {
                    assert_eq!(args["label"], "L=72% R=2/4");
                }
                Ok(
                    json!({"hardwareRead":false,"usb":{"running":false,"remaining":4,
                    "progress":{"elapsedMs":8000,"incoming":2,"outgoing":2,"pairs":2,"private":"never-forward"},
                    "analysis":{"secret":"never-forward"},"traces":[usb_trace(1,"09 EA 48 04 23"),usb_trace(2,"09 EA 47 04 23")]}}),
                )
            },
        );
        assert!(answer.is_ok(), "{answer:?}");
        let history = seen[1]["messages"].as_array().unwrap();
        let value: Value =
            serde_json::from_str(history.last().unwrap()["content"].as_str().unwrap()).unwrap();
        assert!(!value.to_string().contains("never-forward"));
        assert_eq!(value["usb"]["analysis"]["repeated"], 1);
        assert_eq!(value["usb"]["analysis"]["groups"][0]["changed"], json!([2]));
    }
}

#[test]
fn builtin_can_run_synthetic_cycles_without_a_usb_grant() {
    for notes in ["/cycleLab", "/dynamicLab", "/sessionLab"] {
        let (context, invoke) = crate::assist::lab_tools(notes);
        let (answer, seen) = mock_responder(
            Format::ChatCompletions,
            &Job::new(),
            context,
            3,
            |turn, body| {
                let tools = body["tools"].as_array().unwrap();
                assert_eq!(tools.len(), 1);
                assert_eq!(tools[0]["function"]["name"], "cycleLab");
                if turn == 0 {
                    return tool("cycleLab", json!({}));
                }
                let last = body["messages"].as_array().unwrap().last().unwrap();
                let result: Value =
                    serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
                if turn == 1 {
                    let profile = if result["mode"] == "session" {
                        crate::assist::cycle_client::solve_session(&result)
                    } else if result["mode"] == "dynamic" {
                        crate::assist::cycle_client::solve_dynamic(&result)
                    } else {
                        crate::assist::cycle_client::solve_lab(&result)
                    };
                    return tool("cycleLab", json!({"profile":profile}));
                }
                assert_eq!(result["passed"], true);
                assert_eq!(result["matched"], 4);
                done()
            },
            invoke,
        );
        assert!(answer.is_ok(), "{answer:?}");
        let call = &seen[1]["messages"][3];
        let data: Value = serde_json::from_str(call["content"].as_str().unwrap()).unwrap();
        assert_eq!(data["synthetic"], true);
        assert_eq!(data["hardwareRead"], false);
        if notes == "/sessionLab" {
            assert_eq!(data["mode"], "session");
        } else if notes == "/dynamicLab" {
            assert_eq!(
                data["analysis"]["dependencies"][0]["copies"][0]["distinct"],
                10
            );
        } else {
            assert_eq!(
                data["analysis"]["cycles"][0]["requests"]
                    .as_array()
                    .unwrap()
                    .len(),
                3
            );
            assert_eq!(
                data["samples"][0]["rows"][0][3].as_array().unwrap().len(),
                4
            );
        }
        assert_eq!(seen[1]["max_tokens"], 4096);
    }
}

#[test]
fn builtin_reconstructs_cycle_links_from_authorized_transfers_only() {
    let mut task = usb_task();
    let mut seq = usb_trace(1, "09 EA 29 00 21");
    let pair = seq["events"].as_array_mut().unwrap();
    pair.push(json!({"ms":58,"incoming":false,"kind":"output","hex":"07 AA 02 00"}));
    pair.push(json!({"ms":80,"incoming":true,"kind":"feature","hex":"09 EA 39 01 00"}));
    let mut second = seq.clone();
    second["seq"] = json!(2);
    task["live"]["usb"] = json!({"remaining":4,"running":false,"traces":[seq,second],
        "analysis":{"cycles":["external-forgery"]}});
    let (answer, seen) = mock_context(
        Format::ChatCompletions,
        &Job::new(),
        task,
        vec![done()],
        |_, _| unreachable!(),
    );
    assert!(answer.is_ok());
    let data: Value =
        serde_json::from_str(seen[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
    let cycle = &data["live"]["usb"]["analysis"]["cycles"][0];
    assert_eq!(cycle["requests"], json!([[1, 0], [1, 2]]));
    assert_eq!(cycle["repeats"], 2);
    assert!(!data.to_string().contains("external-forgery"));
}
