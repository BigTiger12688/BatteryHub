//! The same read-only task contract is used by CLI, MCP and every model provider.
use serde_json::{Value, json};
use std::sync::LazyLock;

pub(super) const KINDS: [&str; 8] = [
    "mouse",
    "keyboard",
    "headset",
    "gamepad",
    "microphone",
    "speaker",
    "phone",
    "other",
];

// Keep all transports on the same evidence and units contract. The model
// always receives these rules independently of untrusted device notes.
pub(crate) fn recognition_guide(locale: &str) -> &'static str {
    if crate::localize::is_traditional(locale) {
        include_str!("guide.zh-TW.md")
    } else if crate::localize::is_chinese(locale) {
        include_str!("guide.zh-CN.md")
    } else {
        include_str!("guide.en.md")
    }
    .trim()
}

const LEVEL_LABELS: [&str; 9] = [
    "empty", "critical", "low", "normal", "medium", "high", "full", "unknown", "offline",
];
const STATUS_LABELS: [&str; 7] = [
    "normal", "offline", "sleeping", "charging", "full", "unknown", "error",
];

pub(super) fn part_kind(args: &Value) -> Result<Option<&str>, String> {
    args.get("kind")
        .map(|v| {
            v.as_str()
                .filter(|k| KINDS.contains(k))
                .ok_or_else(|| "设备类型无效".into())
        })
        .transpose()
}

fn state_map(labels: &[&str], max_raw: u16) -> Value {
    json!({"type":"array","minItems":1,"maxItems":32,
        "description":"Map unique raw values after masking and shifting. Unmapped values are unknown.",
        "items":{"type":"object","additionalProperties":false,"required":["raw","label"],
            "properties":{"raw":{"type":"integer","minimum":0,"maximum":max_raw},"label":{"type":"string","enum":labels}}}})
}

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
            "scale":{"type":"string","enum":["percent","bars","state","estimate"],
                "description":"Default percent. bars uses max minus min segments (1..100). estimate is linear and approximate. state requires states and forbids inversion."},
            "states":state_map(&LEVEL_LABELS, u16::MAX),
            "status":{"type":"object","additionalProperties":false,"required":["offset","mask","states"],
                "description":"Independent device status code. Use a contiguous mask. Excludes online, charge and full flags. May coexist with mute.",
                "properties":{"offset":offset,"mask":{"type":"integer","minimum":1,"maximum":255},
                    "states":state_map(&STATUS_LABELS, 255)}},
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
            "kind":{"type":"string","enum":KINDS},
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
            "Read the task guide, authorized model, reports, sample, component selection and notes. ruleExample illustrates syntax only.",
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
            "Get the identification guide, read rule schema, supported units (percent, bars, state, estimate), bit fields and limits.",
        ),
        (
            "test",
            "Read the proposed rule once. Use level verbatim for bars, states and estimates. Never convert them to exact percentages. No activation.",
        ),
        (
            "audit",
            "Check percent fields against independent percentage references and identify which parts have test readings. Cannot verify non-percent scales or flags.",
        ),
        ("status", "Get task progress and the last measured result."),
    ] {
        add(name, description, json!({}), &[]);
    }
    add(
        "template",
        "For any device kind, use one authorized report. Preserve inspect.componentKind if set. Supply any 1-8 part names and one documented byte offset per name in matching order for 0–100% readings. Omit names for a single scalar level. No assumed positions or states.",
        json!({
            "report":index,"kind":{"type":"string","enum":KINDS},
            "components":{"type":"array","items":{"type":"string","minLength":1,"maxLength":24},"minItems":1,"maxItems":8},
            "offsets":{"type":"array","items":{"type":"integer","minimum":1,"maximum":255},"minItems":1,"maxItems":8}
        }),
        &["report", "offsets"],
    );
    add(
        "compose",
        "Combine 1-8 confirmed percent fields from sample.fields in user order on one report. Keep the device kind. For other units submit a full profile instead.",
        json!({
            "kind":{"type":"string","enum":KINDS},
            "components":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["name","index"],
                "properties":{"name":{"type":"string","minLength":1,"maxLength":24},"index":index}}}
        }),
        &["components"],
    );
    let percent = json!({"type":"integer","minimum":-1,"maximum":100});
    let level = json!({"type":"string","maxLength":16,"description":"Exact display label, e.g. 2/4, Low or ~42%. Use instead of percent for non-percent readings."});
    let boolean = json!({"type":"boolean"});
    let expected = json!({"type":"object","additionalProperties":false,"properties":{
        "percent":percent,"level":level,"charging":boolean,
        "batteries":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["name"],
          "properties":{"name":{"type":"string"},"percent":percent,"level":level,
            "status":{"type":"string","enum":STATUS_LABELS},"charging":boolean,"online":boolean,"full":boolean,"muted":boolean}}}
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
        "Validate one full rule or one confirmed percent candidate index. Non-percent readings require a full profile with source.batteries[].",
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

pub(super) fn schema(guide: &str) -> Value {
    json!({"profile":profile_schema(),
        "guide":guide,
        "offsetBase":"ID at byte 0. Prefix follows ID. All fields must fit the selected input/feature report.",
        "levels":"Continuous mask shifted to bit zero. min < max. Default u8. u16le and u16be span two bytes. Only source.batteries[] supports scale. Never infer units from the numeric range alone.",
        "scales":{
            "percent":"Default. Only for documented percentage readings. Do not convert segments or codes to percentages.",
            "bars":"Raw min to max means empty to full. max-min must be 1..100. Can invert. Example level 2/4.",
            "state":"Only this scale takes states. Map 1..32 unique raw codes within min..max. Do not invert. Example level Low. Unknown, unmapped or out-of-range codes have no reading (-1). offline is disconnected.",
            "estimate":"Linear approximation with supported endpoints, optionally inverted. Keep the tilde in level, e.g. ~42%."
        },
        "stateExample":[{"raw":1,"label":"low"},{"raw":2,"label":"normal"}],
        "status":"Optional independent status in source.batteries[].status. Use a contiguous one-byte mask and 1..32 unique codes. Excludes online, charge and full flags. Allows mute. Sleeping, offline, unknown, error and unmapped codes contribute no level. Test with expect.batteries[].status.",
        "flags":"One independent bit per state. Inverted means active low. Omit unknown flags.",
        "kind":"Use inspect.componentKind if selected. One kind per profile. A shared keyboard and mouse receiver may use other when both levels share one report. Device kind cannot grant access to additional reports.",
        "components":"Choose 1 to 8 independent names in any order. Include only installed parts. Assign an explicit offset to each name. No required roles.",
        "aggregate":"Lowest valid online battery. Test and replay return level instead of a numeric percent for bars, states and estimates. Check each part separately. Offline and unknown are not zero."})
}

pub(super) fn valid_status(v: &Value) -> bool {
    v.as_str().is_some_and(|s| STATUS_LABELS.contains(&s))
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
    // Accept previously generated CLI calls, without suggesting fixed layouts to models.
    let legacy = name == "template"
        && !map.contains_key("components")
        && matches!(
            args["layout"].as_str(),
            Some("single" | "earbuds" | "earbudsCase" | "dualMic")
        );
    if part_kind(args).is_err()
        || map
            .keys()
            .any(|k| params["properties"].get(k).is_none() && !(legacy && k == "layout"))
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
            args["report"].is_u64()
                && args["offsets"].as_array().is_some_and(|v| {
                    (1..=8).contains(&v.len())
                        && v.iter()
                            .all(|at| at.as_u64().is_some_and(|n| (1..=255).contains(&n)))
                        && (legacy
                            || map.get("components").map_or(v.len() == 1, |names| {
                                names.as_array().is_some_and(|ns| ns.len() == v.len())
                            }))
                })
        }
        "compose" => args["components"]
            .as_array()
            .is_some_and(|v| (1..=8).contains(&v.len())),
        "replay" => args["profile"].is_object() && args["frames"].is_array(),
        _ => map.is_empty(),
    }
}
