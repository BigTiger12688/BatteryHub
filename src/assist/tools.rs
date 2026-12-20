//! The same read-only task contract is used by CLI, MCP and every model provider.
use serde_json::{Value, json};
use std::sync::LazyLock;

fn profile_schema() -> Value {
    let byte = json!({"type":"integer","minimum":0,"maximum":255});
    let offset = json!({"type":"integer","minimum":1,"maximum":255});
    let word = json!({"type":"integer","minimum":0,"maximum":65535});
    let flag = json!({
        "type":"object","additionalProperties":false,"required":["offset","mask"],
        "properties":{"offset":offset,"mask":{"type":"integer","enum":[1,2,4,8,16,32,64,128]},"inverted":{"type":"boolean"}}
    });
    let cell = json!({
        "type":"object","additionalProperties":false,"required":["name","offset","mask","min","max"],
        "properties":{
            "name":{"type":"string","minLength":1,"maxLength":24},
            "offset":offset,"mask":word,"min":word,"max":word,"inverted":{"type":"boolean"},
            "encoding":{"type":"string","enum":["u8","u16le","u16be"]},
            "online":flag,"charge":flag,"full":flag,"mute":flag
        }
    });
    let source = json!({
        "type":"object","additionalProperties":false,
        "description":"Copy one authorized report without release. Use offset/mask/min/max and optional charge OR batteries. Offset 0 is the ID. No overlapping bits or invented flags.",
        "required":["type","vid","pid","usagePage","usage","reportId","length"],
        "properties":{
            "type":{"type":"string","enum":["feature","input"]},
            "vid":word,"pid":word,"usagePage":word,"usage":word,
            "reportId":byte,"length":{"type":"integer","minimum":2,"maximum":256},
            "prefix":{"type":"array","items":byte,"maxItems":16},
            "connection":{"type":"string","enum":["usb","2.4g"]},
            "offset":offset,"mask":byte,"min":byte,"max":byte,"charge":flag,
            "batteries":{"type":"array","items":cell,"minItems":1,"maxItems":8}
        }
    });
    json!({
        "type":"object","additionalProperties":false,
        "required":["name","kind","intervalSec","source"],
        "properties":{
            "name":{"type":"string","minLength":1,"maxLength":64},
            "kind":{"type":"string","enum":["mouse","keyboard","headset","gamepad","microphone","speaker","phone","other"]},
            "intervalSec":{"type":"integer","minimum":3,"maximum":3600},
            "source":source
        }
    })
}

fn definitions() -> Value {
    let index = json!({"type":"integer","minimum":0,"maximum":255});
    let profile = profile_schema();
    let mut tools = Vec::new();
    let mut add = |name: &str, description: &str, props: Value, required: &[&str]| {
        tools.push(json!({"type":"function","function":{"name":name,"description":description,
            "parameters":{"type":"object","properties":props,"additionalProperties":false,"required":required}}}));
    };
    for (name, description) in [
        (
            "inspect",
            "Read the authorized model, reports, sample, component selection and notes.",
        ),
        (
            "sample",
            "Read filtered candidate percentages only. Never supply a reference value.",
        ),
        (
            "compare",
            "Combine independent desktop references. Every selected component needs a unique match at two different levels on the same report.",
        ),
        (
            "candidates",
            "List surviving field positions by component and identify missing, ambiguous or incomplete evidence.",
        ),
        (
            "diff",
            "Compare the last two filtered observations by descriptor and offset, ignoring candidate order. No new hardware read.",
        ),
        (
            "schema",
            "Describe the exact read rule format, bit fields, encoding and limits.",
        ),
        (
            "test",
            "Read the proposed rule on the selected device once. No activation.",
        ),
        (
            "audit",
            "Check the proposal against independent references and summarize which parts have a current test reading.",
        ),
        ("status", "Get task progress and the last measured result."),
    ] {
        add(name, description, json!({}), &[]);
    }
    add(
        "template",
        "Create an unverified example for one reports index with documented 0..100 byte offsets in role order. Never treat the template as evidence.",
        json!({
            "report":index,"layout":{"type":"string","enum":["single","earbuds","earbudsCase","dualMic"]},
            "offsets":{"type":"array","items":{"type":"integer","minimum":1,"maximum":255},"minItems":1,"maxItems":3}
        }),
        &["report", "layout", "offsets"],
    );
    add(
        "compose",
        "Build one unverified profile from named sample.fields indices on the same report. Confirm role assignments independently.",
        json!({
            "components":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["name","index"],
                "properties":{"name":{"type":"string","minLength":1,"maxLength":24},"index":index}}}
        }),
        &["components"],
    );
    let percent = json!({"type":"integer","minimum":-1,"maximum":100});
    let boolean = json!({"type":"boolean"});
    let expected = json!({"type":"object","additionalProperties":false,"properties":{
        "percent":percent,"charging":boolean,
        "batteries":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["name"],
          "properties":{"name":{"type":"string"},"percent":percent,"charging":boolean,"online":boolean,"full":boolean,"muted":boolean}}}
    }});
    add(
        "replay",
        "Decode up to eight documented or synthetic hex examples locally. Optional expect checks named parts. No USB access or proposal changes. Never supply captured private reports.",
        json!({
            "profile":profile,
            "frames":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["hex"],
                "properties":{"hex":{"type":"string","maxLength":1024},"expect":expected}}}
        }),
        &["profile", "frames"],
    );
    let mut choice = json!({"profile":profile,"index":index});
    add(
        "validate",
        "Validate one full rule or one sample.fields index for the selected report. Supply exactly one.",
        choice.clone(),
        &[],
    );
    choice["evidence"] = json!({"type":"string","minLength":4,"maxLength":800});
    add(
        "propose",
        "Submit one evidenced profile or index for testing. Cannot enable monitoring.",
        choice,
        &["evidence"],
    );
    Value::Array(tools)
}

static DEFINITIONS: LazyLock<Value> = LazyLock::new(definitions);
pub fn tools() -> Value {
    DEFINITIONS.clone()
}

pub(super) fn schema() -> Value {
    json!({"profile":profile_schema(),
        "offsetBase":"ID at byte 0. Prefix follows ID. All fields must fit the selected input/feature report.",
        "levels":"Continuous mask, shift to bit zero, min < max, scale to 0..100, optionally invert. Default u8. u16le and u16be span two bytes.",
        "flags":"One independent bit per state. Inverted means active low. Omit unknown flags.",
        "roles":["Left","Right","Case","TX1","TX2"],
        "aggregate":"Lowest valid online battery. Offline components cannot trigger zero-percent alerts."})
}

// Enforce the same top-level allowlist on both transports. Typed profile validation
// stays in the HID driver, never in provider-specific JSON handling.
pub fn tool_args(name: &str, args: &Value) -> bool {
    let Some(map) = args.as_object() else {
        return false;
    };
    let Some(item) = DEFINITIONS
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["function"]["name"] == name)
    else {
        return false;
    };
    let params = &item["function"]["parameters"];
    if map.keys().any(|k| params["properties"].get(k).is_none())
        || params["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| !map.contains_key(k.as_str().unwrap()))
    {
        return false;
    }
    match name {
        "validate" | "propose" => {
            map.contains_key("profile") != map.contains_key("index")
                && (args["profile"].is_object() || args["index"].is_u64())
                && map.get("evidence").is_none_or(|s| {
                    s.as_str()
                        .is_some_and(|s| (4..=800).contains(&s.trim().chars().count()))
                })
        }
        "template" => {
            args["report"].is_u64() && args["layout"].is_string() && args["offsets"].is_array()
        }
        "compose" => args["components"].is_array(),
        "replay" => args["profile"].is_object() && args["frames"].is_array(),
        _ => map.is_empty(),
    }
}
