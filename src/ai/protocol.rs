//! Adapters between provider JSON and the common, locally validated tool loop.
//! Only protocol-defined fields are carried to later rounds. System instructions,
//! model, endpoints and schemas are always chosen locally.
use super::{
    Result,
    settings::{Credentials, Format},
};
use serde_json::{Value, json};

pub(super) const INVALID: &str =
    "服务未返回有效回复，请检查接口格式、地址、模型名称和工具调用支持。";
const LIMIT: &str = "模型达到单次输出上限，请精简备注或选择支持简短回复的模型。";

fn definition(format: Format, tool: &Value) -> Value {
    let f = &tool["function"];
    let mut schema = json!({"name":f["name"],"description":f["description"]});
    match format {
        Format::Responses => {
            schema["type"] = json!("function");
            schema["strict"] = Value::Bool(false);
            schema["parameters"] = f["parameters"].clone();
        }
        Format::Anthropic => schema["input_schema"] = f["parameters"].clone(),
        Format::Gemini => schema["parametersJsonSchema"] = f["parameters"].clone(),
        Format::ChatCompletions => return tool.clone(),
    };
    schema
}

pub(super) fn request(
    creds: &Credentials,
    messages: &[Value],
    tools: Option<&Value>,
    limit: u32,
) -> Value {
    let format = creds.format;
    let mut body = match format {
        Format::Responses => json!({"model":creds.model,"store":false,"max_output_tokens":limit}),
        Format::Anthropic => json!({"model":creds.model,"max_tokens":limit}),
        Format::Gemini => json!({"generationConfig":{"maxOutputTokens":limit,"candidateCount":1}}),
        Format::ChatCompletions => unreachable!("chat requests use the canonical history"),
    };
    if let Some(tools) = tools.and_then(Value::as_array) {
        let items: Vec<_> = tools.iter().map(|tool| definition(format, tool)).collect();
        body["tools"] = if format == Format::Gemini {
            json!([{"functionDeclarations":items}])
        } else {
            Value::Array(items)
        };
        if format == Format::Responses {
            // Stateless multi-turn reasoning models need their opaque context.
            body["include"] = json!(["reasoning.encrypted_content"]);
        }
    }
    let mut turns = Vec::new();
    let mut history = messages.iter().peekable();
    while let Some(msg) = history.next() {
        let content = &msg["content"];
        match msg["role"].as_str() {
            Some("system") => match format {
                Format::Responses => body["instructions"] = content.clone(),
                Format::Anthropic => body["system"] = content.clone(),
                Format::Gemini => body["systemInstruction"] = json!({"parts":[{"text":content}]}),
                _ => unreachable!(),
            },
            Some("user") => turns.push(if format == Format::Gemini {
                json!({"role":"user","parts":[{"text":content}]})
            } else {
                json!({"role":"user","content":content})
            }),
            Some("assistant") => {
                let native = &msg["continuation"];
                match format {
                    Format::Responses => {
                        turns.extend(native.as_array().into_iter().flatten().cloned())
                    }
                    Format::Anthropic => turns.push(json!({"role":"assistant","content":native})),
                    Format::Gemini => turns.push(json!({"role":"model","parts":native})),
                    _ => unreachable!(),
                }
                // Results of parallel calls belong to the same following turn.
                let mut results = Vec::new();
                let mut calls = native
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.get("functionCall"));
                while let Some(tool) = history.next_if(|m| m["role"] == "tool") {
                    let id = &tool["tool_call_id"];
                    let value = &tool["content"];
                    match format {
                        Format::Responses => turns.push(
                            json!({"type":"function_call_output","call_id":id,"output":value}),
                        ),
                        Format::Anthropic => results
                            .push(json!({"type":"tool_result","tool_use_id":id,"content":value})),
                        Format::Gemini => {
                            // Gemini may omit call IDs. Match results by original
                            // call order, and only return an ID when it sent one.
                            if let Some(call) = calls.next() {
                                let output = value
                                    .as_str()
                                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                                    .unwrap_or(Value::Null);
                                let mut result =
                                    json!({"name":call["name"],"response":{"output":output}});
                                if let Some(id) = call.get("id") {
                                    result["id"] = id.clone();
                                }
                                results.push(json!({"functionResponse":result}));
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                if !results.is_empty() {
                    turns.push(if format == Format::Gemini {
                        json!({"role":"user","parts":results})
                    } else {
                        json!({"role":"user","content":results})
                    });
                }
            }
            _ => {}
        }
    }
    body[match format {
        Format::Responses => "input",
        Format::Anthropic => "messages",
        Format::Gemini => "contents",
        _ => unreachable!(),
    }] = Value::Array(turns);
    body
}

pub(super) fn usage(format: Format, data: &Value) -> u64 {
    let usage = if format == Format::Gemini {
        &data["usageMetadata"]
    } else {
        &data["usage"]
    };
    if let Some(total) = usage["total_tokens"]
        .as_u64()
        .or_else(|| usage["totalTokenCount"].as_u64())
    {
        return total;
    }
    let fields: &[&str] = match format {
        Format::Anthropic => &[
            "input_tokens",
            "output_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        ],
        Format::Gemini => &[
            "promptTokenCount",
            "candidatesTokenCount",
            "thoughtsTokenCount",
        ],
        Format::Responses => &["input_tokens", "output_tokens"],
        Format::ChatCompletions => &["prompt_tokens", "completion_tokens"],
    };
    fields
        .iter()
        .filter_map(|k| usage[*k].as_u64())
        .fold(0u64, u64::saturating_add)
}

#[derive(Default)]
struct Reply {
    text: Vec<String>,
    calls: Vec<Value>,
    continuation: Vec<Value>,
}

impl Reply {
    fn call(&mut self, id: &str, name: &str, args: &str) {
        self.calls
            .push(json!({"type":"function","id":id,"function":{"name":name,"arguments":args}}))
    }

    fn response(&mut self, data: &Value) -> Result<()> {
        match data["status"].as_str() {
            Some("incomplete") if data["incomplete_details"]["reason"] == "max_output_tokens" => {
                return Err(LIMIT.into());
            }
            Some("completed") | None => {}
            _ => return Err(INVALID.into()),
        }
        for item in data["output"].as_array().ok_or(INVALID)? {
            match item["type"].as_str() {
                Some("message") if item["role"] == "assistant" => {
                    for part in item["content"].as_array().ok_or(INVALID)? {
                        if part["type"] != "output_text" {
                            return Err(INVALID.into());
                        }
                        self.text
                            .push(part["text"].as_str().ok_or(INVALID)?.to_owned());
                    }
                }
                Some("function_call") => {
                    let id = item["call_id"].as_str().ok_or(INVALID)?;
                    let name = item["name"].as_str().ok_or(INVALID)?;
                    let args = item["arguments"].as_str().ok_or(INVALID)?;
                    self.call(id, name, args);
                    self.continuation.push(
                        json!({"type":"function_call","name":name,"call_id":id,"arguments":args}),
                    );
                }
                Some("reasoning") => {
                    if let Some(blob) = item["encrypted_content"].as_str() {
                        let mut context =
                            json!({"type":"reasoning","encrypted_content":blob,"summary":[]});
                        if let Some(id) = item["id"].as_str() {
                            context["id"] = json!(id)
                        }
                        self.continuation.push(context);
                    }
                }
                _ => return Err(INVALID.into()),
            }
        }
        Ok(())
    }

    fn anthropic(&mut self, data: &Value) -> Result<()> {
        match data["stop_reason"].as_str() {
            Some("max_tokens") => return Err(LIMIT.into()),
            Some("tool_use" | "end_turn" | "stop_sequence") | None => {}
            _ => return Err(INVALID.into()),
        }
        if data.get("role").is_some() && data["role"] != "assistant" {
            return Err(INVALID.into());
        }
        for block in data["content"].as_array().ok_or(INVALID)? {
            match block["type"].as_str() {
                Some("text") => self
                    .text
                    .push(block["text"].as_str().ok_or(INVALID)?.to_owned()),
                Some("tool_use") => {
                    let id = block["id"].as_str().ok_or(INVALID)?;
                    let name = block["name"].as_str().ok_or(INVALID)?;
                    let input = block["input"].as_object().ok_or(INVALID)?;
                    self.call(id, name, &block["input"].to_string());
                    self.continuation
                        .push(json!({"type":"tool_use","id":id,"name":name,"input":input}));
                }
                // Extended thinking is not requested. Never expose it.
                Some("thinking" | "redacted_thinking") => {}
                _ => return Err(INVALID.into()),
            }
        }
        Ok(())
    }

    fn gemini(&mut self, data: &Value) -> Result<()> {
        let first = &data["candidates"][0];
        match first["finishReason"].as_str() {
            Some("MAX_TOKENS") => return Err(LIMIT.into()),
            Some("STOP") | None => {}
            _ => return Err(INVALID.into()),
        }
        let content = &first["content"];
        if content.get("role").is_some() && content["role"] != "model" {
            return Err(INVALID.into());
        }
        for part in content["parts"].as_array().ok_or(INVALID)? {
            let mut item = if let Some(call) = part.get("functionCall") {
                if part.get("text").is_some() || part["thought"] == true {
                    return Err(INVALID.into());
                }
                let name = call["name"].as_str().ok_or(INVALID)?;
                let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
                if !args.is_object() {
                    return Err(INVALID.into());
                }
                let mut native = json!({"name":name,"args":args});
                let id = if let Some(value) = call.get("id") {
                    let id = value.as_str().ok_or(INVALID)?;
                    native["id"] = json!(id);
                    id.to_owned()
                } else {
                    format!("gemini-{}", self.calls.len())
                };
                self.call(&id, name, &args.to_string());
                json!({"functionCall":native})
            } else if let Some(text) = part["text"].as_str() {
                if part["thought"] == true {
                    continue;
                }
                self.text.push(text.to_owned());
                // Preserve signed text parts in their original positions.
                if part.get("thoughtSignature").is_none() {
                    continue;
                }
                json!({"text":text})
            } else {
                return Err(INVALID.into());
            };
            if let Some(opaque) = part["thoughtSignature"].as_str() {
                item["thoughtSignature"] = json!(opaque);
            }
            self.continuation.push(item);
        }
        Ok(())
    }
}

pub(super) fn decode(format: Format, data: &Value) -> Result<Value> {
    let mut reply = Reply::default();
    match format {
        Format::ChatCompletions => {
            let choice = &data["choices"][0];
            if choice["finish_reason"] == "length" {
                return Err(LIMIT.into());
            }
            let message = &choice["message"];
            if choice["finish_reason"] == "content_filter"
                || !message.is_object()
                || (message.get("role").is_some() && message["role"] != "assistant")
            {
                return Err(INVALID.into());
            }
            return Ok(message.clone());
        }
        Format::Responses => reply.response(data)?,
        Format::Anthropic => reply.anthropic(data)?,
        Format::Gemini => reply.gemini(data)?,
    }
    Ok(
        json!({"role":"assistant","content":reply.text.join("\n"),"tool_calls":reply.calls,"continuation":reply.continuation}),
    )
}
