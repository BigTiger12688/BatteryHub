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

fn calibration_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{
    "reportedLevel":{"type":"string","enum":["unknown","percentage","coarsePercentage","fuelGauge","voltageOnly","bars","statusOnly"]},
    "curveSource":{"type":"string","enum":["unknown","manufacturer","manufacturerReference","measured","community","generic","learned"]},
    "preferredSource":{"type":"string","enum":["auto","reported","voltageCurve"]},
    "learning":{"type":"boolean","default":true},
    "resolution":{"type":"integer","minimum":1,"maximum":50},
    "validationRuns":{"type":"integer","minimum":3,"maximum":12,"description":"Required later passes, after at least 3 training passes. Never fit to display."},
    "maxCorrection":{"type":"integer","minimum":0,"maximum":3,"description":"Local curve correction in percentage points. Zero for observation only."},
    "learnEndpoints":{"type":"boolean","description":"Learn plateau and end-of-discharge hints. These are not hardware flags."},
    "lowAt":{"type":"integer","minimum":0,"maximum":50,"description":"Known hardware low flag trigger only. Never use the user alert threshold."},
    "curve":{"type":"array","minItems":21,"maxItems":21,"items":{"type":"integer","minimum":500,"maximum":20000},"description":"Strictly increasing mV values for 0 to 100 percent every 5 percent. Never infer from a single pair."}
    }})
}
fn profile_schema() -> Value {
    let byte = json!({"type":"integer","minimum":0,"maximum":255});
    let offset = json!({"type":"integer","minimum":1,"maximum":255});
    let word = json!({"type":"integer","minimum":0,"maximum":65535});
    let report = json!({"type":"integer","minimum":0,"maximum":7});
    let response = json!({"type":"string","enum":["feature","input"]});
    let length = json!({"type":"integer","minimum":2,"maximum":256});
    let prefix = json!({"type":"array","items":byte,"maxItems":16});
    let prefix_mask = json!({"type":"array","items":{"type":"integer","enum":[0,15,240,255]},"maxItems":16,
        "description":"Optional same-length response mask. 0 skips changing bytes. Keep at least one 255. Set ignored prefix bits to 0. Never mask a request."});
    let query = json!({
        "type":"object","additionalProperties":false,"required":["type","bytes"],
        "description":"Documented battery request only. Include ID and padding. Requires response prefix and desktop approval.",
        "properties":{"type":{"type":"string","enum":["output","feature"]},
            "bytes":{"type":"array","items":byte,"minItems":2,"maxItems":256},
            "sessionPolls":{"type":"integer","minimum":2,"maximum":1024,"description":"On initialization only. Reuse the handle and ACK for this many polls including the first. No battery fields on the ACK."},
            "branch":{"type":"object","additionalProperties":false,"required":["report","offset","mask","equals","otherwise"],
                "description":"Test an earlier reply byte AND mask against equals. If different use otherwise as the full alternate read-only template. Same ID and length, change at least one fixed command byte.",
                "properties":{"report":report,"offset":offset,"mask":offset,"equals":byte,"otherwise":{"type":"array","items":byte,"minItems":2,"maxItems":256}}},
            "stream":{"type":"object","additionalProperties":false,"required":["length","payload","minLength"],
                "description":"Variable Input. For one packet supply only length, payload and minLength. For fragments use byte offsets index, length (payload size), count (total packets) or last plus lastMask, then payload start. base 0 or 1. Keep the first header then concatenate payloads in index order. minLength is the minimum assembled byte length including header. Up to 32 packets and 256 assembled bytes.",
                "properties":{"index":offset,"length":offset,"payload":offset,"minLength":length,"base":{"type":"integer","enum":[0,1]},"count":offset,"last":offset,"lastMask":offset}},
            "initialize":{"type":"boolean","description":"First fixed read-only handshake. Expect one ACK per session or per poll without sessionPolls."},
            "join":{"type":"boolean","description":"Same query for distinct Input fragments. Append later payloads without ID and prefix to first in profile order."},
            "parameters":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["report","from","offset"],
              "properties":{"report":report,"from":offset,"offset":{"type":"integer","minimum":2,"maximum":255},"echo":{"type":"integer","minimum":1,"maximum":16}},
              "description":"Copy byte from earlier physical report at from to request offset. Optional echo is a wildcard byte in each reply."}},
            "checksum":{"type":"object","additionalProperties":false,"required":["type","start","offset"],
                 "properties":{"type":{"type":"string","enum":["sum8","negSum8","xor8"]},"start":byte,"offset":byte}},
            "sequence":{"type":"object","additionalProperties":false,"required":["offset","echo"],
                "description":"For +1 mod 256 counters, optionally combined with parameters. Use sequence.checksum for the final request. bytes is the first observed request. echo is an ignored prefix byte in each reply. Requires three consecutive matching exchanges (two separate pairs for sessionPolls=2) and desktop approval.",
                "properties":{"offset":{"type":"integer","minimum":2,"maximum":255},"echo":{"type":"integer","minimum":1,"maximum":16},
                    "checksum":{"type":"object","additionalProperties":false,"required":["type","start","offset"],
                    "properties":{"type":{"type":"string","enum":["sum8","negSum8","xor8"]},"start":byte,"offset":byte}}}},
            "timeoutMs":{"type":"integer","minimum":100,"maximum":1000}}
    });
    let extra = json!({
        "type":"object","additionalProperties":false,"required":["type","reportId","length"],
        "properties":{"type":response,"reportId":byte,"length":length,"prefix":prefix,"prefixMask":prefix_mask,"query":query}
    });
    // Logical offsets after stripping at least ID and header on up to seven tails.
    let offset = json!({"type":"integer","minimum":1,"maximum":2033});
    let flag = json!({
        "type":"object","additionalProperties":false,"required":["offset","mask"],
        "properties":{"report":report,"offset":offset,"mask":{"type":"integer","enum":[1,2,4,8,16,32,64,128]},"inverted":{"type":"boolean"}}
    });
    let voltage = json!({"type":"object","required":["offset"],"additionalProperties":false,"description":"unsigned 16-bit mV, little endian by default","properties":{"report":report,"offset":offset,"bigEndian":{"type":"boolean"}}});
    let cell = json!({
        "type":"object","additionalProperties":false,"required":["name","offset","mask","min","max"],
        "properties":{
            "name":{"type":"string","minLength":1,"maxLength":24},
            "report":report,"offset":offset,"mask":word,"min":word,"max":word,"inverted":{"type":"boolean"},
            "encoding":{"type":"string","enum":["u8","u16le","u16be"]},
            "scale":{"type":"string","enum":["percent","bars","state","estimate"],
                "description":"Default percent. bars uses max minus min segments (1..100). estimate is linear and approximate. state requires states and forbids inversion."},
            "states":state_map(&LEVEL_LABELS, u16::MAX),
            "status":{"type":"object","additionalProperties":false,"required":["offset","mask","states"],
                "description":"Independent device status code. Use a contiguous mask. Excludes online, charge and full flags. May coexist with mute.",
                "properties":{"report":report,"offset":offset,"mask":{"type":"integer","minimum":1,"maximum":255},
                    "states":state_map(&STATUS_LABELS, 255)}},
            "online":flag,"charge":flag,"full":flag,"mute":flag,"voltage":voltage,"low":flag
        }
    });
    let source = json!({
        "type":"object","additionalProperties":false,
        "description":"Copy primary report 0 without metadata. Append up to 7 reports on the same collection. Multiple reports require batteries. Set report on each part (default 0). Flags and status inherit it unless overridden. Offset 0 is the ID.",
        "required":["type","vid","pid","usagePage","usage","reportId","length"],
        "properties":{
            "type":response,"libraryRule":{"type":"string","pattern":"^[0-9A-F]{4}:[0-9A-F]{4}$"},
            "vid":word,"pid":word,"usagePage":word,"usage":word,
            "reportId":byte,"length":length,"prefix":prefix,"prefixMask":prefix_mask,"query":query,
            "reports":{"type":"array","items":extra,"maxItems":7},
            "connection":{"type":"string","enum":["usb","2.4g"]},
            "offset":offset,"mask":byte,"min":byte,"max":byte,"charge":flag,"full":flag,"low":flag,"voltage":voltage,
            "batteries":{"type":"array","items":cell,"minItems":1,"maxItems":8}
        }
    });
    json!({
        "type":"object","additionalProperties":false,
        "required":["name","kind","intervalSec","source"],
        "properties":{
            "name":{"type":"string","minLength":1,"maxLength":64},
            "kind":{"type":"string","enum":KINDS},
            "icon":{"type":"string","enum":["mouse","keyboard","headset","microphone","speaker","gamepad","phone","laptop","tablet","battery"]},
            "intervalSec":{"type":"integer","minimum":3,"maximum":3600},
            "source":source,"calibration":calibration_schema(),
            "powerPolicy":crate::windows_devices::policy::power_schema()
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
    add(
        "inspect",
        "Read the task guide, authorized model, reports, notes, candidate, evidence and prior device test. Generic ruleExample illustrates syntax only.",
        json!({}),
        &[],
    );
    add(
        "cycleLab",
        "Only on explicit request for a synthetic challenge. {} gives random USB observations and descriptors. Use mode=dynamic for a handshake or mode=session for persistent polls, branches, counters and variable fragments. Submit {profile} here alone to grade on unseen controls. No hardware, capture grant, proposal, or persistent changes. Never reuse simulation data on a real device.",
        json!({"profile":profile,"mode":{"type":"string","enum":["dynamic","session"]}}),
        &[],
    );
    add(
        "sample",
        "For hardware, no arguments. Read filtered candidate percentages only. For practice=true, request experiments using actions and receive synthetic captures in descriptor order. Never supply reference values.",
        json!({"actions":super::practice::actions()}),
        &[],
    );
    for (name, description) in [
        (
            "diff",
            "Compare the last two filtered observations by descriptor and offset, ignoring candidate order. No new hardware read.",
        ),
        (
            "schema",
            "Get profile schema, vendor battery query limits, report references, units and bit fields.",
        ),
        (
            "test",
            "Test the proposed rule on the device. With live.canTestQueries, test verified vendor queries repeatedly after stopping usbCapture. Otherwise queries return requiresConfirmation or cached. hardwareRead=true marks a fresh read.",
        ),
        (
            "audit",
            "List parts with test readings, exact levels or estimates. Cannot verify protocol semantics or flags.",
        ),
        (
            "status",
            "Get task progress, prior readings and any authorized captures.",
        ),
    ] {
        add(name, description, json!({}), &[]);
    }
    let mut field = profile["properties"]["source"]["properties"]["batteries"]["items"].clone();
    field.as_object_mut().unwrap().remove("required");
    for key in ["name", "report", "offset", "role"] {
        field["properties"].as_object_mut().unwrap().remove(key);
    }
    add(
        "template",
        "Build an unverified passive profile. Use inspect.reports indices, reportIndices in part order starting with report, and one documented offset per part. Omit components for one percent scalar. For named parts, fields are optional decoding settings in the same order. Defaults: u8 percent, mask 255, min 0, max 100. Set actual ranges, units and status flags from evidence. Flag report numbers are local slots in first-use order.",
        json!({
            "fields":{"type":"array","items":field,"minItems":1,"maxItems":8},
            "report":index,"reportIndices":{"type":"array","items":index,"minItems":1,"maxItems":8},"kind":{"type":"string","enum":KINDS},
            "components":{"type":"array","items":{"type":"string","minLength":1,"maxLength":24},"minItems":1,"maxItems":8},
            "offsets":{"type":"array","items":{"type":"integer","minimum":1,"maximum":255},"minItems":1,"maxItems":8}
        }),
        &["report", "offsets"],
    );
    add(
        "compose",
        "Combine 1-8 confirmed percent fields from sample.fields in user order across reports on one collection. Keep the device kind. For other units submit a full profile instead.",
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
    let hex = json!({"type":"string","maxLength":1024});
    add(
        "calibration",
        "Read saved evidence for the target USB IDs (no args), preview a matching library file (library options), or simulate a validated personal profile with timestamped frames (time in seconds). Read adaptive.bands for past-only time backtests, raw/curve/adjusted proxy errors, endpoint hints and suggestedSettings. No hardware access or writes. Shared IDs may return multiple batteries.",
        json!({"library":calibration_schema(),"profile":profile,"frames":{"type":"array","minItems":1,"maxItems":256,"items":{"type":"object","additionalProperties":false,"required":["time"],"oneOf":[{"required":["hex"]},{"required":["event"]}],"properties":{"event":{"enum":["sleep","offline"]},"time":{"type":"integer","minimum":1,"maximum":4102444800_i64},"hex":{"anyOf":[hex,{"type":"array","minItems":1,"maxItems":8,"items":hex}]}}}}}),
        &[],
    );
    add(
        "replay",
        "Offline only. Prefer observed=capture or usb to decode session records. USB replays consecutive queries in profile order, grouping shared replies. Check incompleteReasons and conflicts. Otherwise supply frames (up to eight ordered reply sets). Never combine the two. No commands.",
        json!({
            "profile":profile,
            "observed":{"type":"string","enum":["capture","usb"]},
            "frames":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["hex"],
                "properties":{"hex":{"anyOf":[hex,{"type":"array","minItems":1,"maxItems":8,"items":hex}]},"expect":expected}}}
        }),
        &["profile"],
    );
    let label = json!({"type":"string","maxLength":75,"description":"Independent observations only. Space separated, unique names, e.g. p1=76% p2=3/5 p1.charge=1 p3=low p2.status=status:charging V=3841mV. Omit if unknown. Not proof or approval."});
    add(
        "exportProfile",
        "Return filename and UTF-8 json for the current candidate. No files are written. Do not include task notes, raw captures or tokens in the file.",
        json!({}),
        &[],
    );
    add(
        "selectReports",
        "Change active vendor reports on this device using inspect.reports indices from one collection. Stop usbCapture first. Changing selection clears the previous collection's traces. Repeating the selection refreshes USBPcap availability without losing traces. Returns inspect.",
        json!({"reports":{"type":"array","items":index,"minItems":1,"maxItems":8,"uniqueItems":true}}),
        &["reports"],
    );
    add(
        "capture",
        "Only when inspect.live.canCapture is true. Read complete authorized vendor reports with no writes. reports refers to global inspect.reports indices in desired order. Defaults to all selected reports and one group. Each capture.hex contains IDs. Optional label for independent controls. Compare inspect.live.analysis. Repeat without quota. No device commands.",
        json!({"label":label,"reports":{"type":"array","items":index,"minItems":1,"maxItems":8,"uniqueItems":true},
            "count":{"type":"integer","minimum":1,"maximum":3}}),
        &[],
    );
    add(
        "usbCapture",
        "Passive only with live.usb. analysis.flows suggests session parameters, counters, branches and fragment boundaries. analysis.dependencies links earlier reply bytes to later requests. analysis.cycles links repeated orders to request event indices and analysis.groups. {} listens adaptively up to 60s. Optional durationMs fixes the window. action=start runs once in background. action=watch repeats windows until stop or an error. durationMs controls each window. No cumulative quota or task timer. status shows observations and recent traces by seq. Use a new label only after stopping. stop keeps the observed events. analyze compares all traces and state labels. Inspect after running becomes false. No writes. request and reply are [trace sequence,event index]. Do not infer process identity.",
        json!({"label":label,"action":{"type":"string","enum":["start","watch","status","stop","analyze"]},"durationMs":{"type":"integer","minimum":2000,"maximum":crate::hid::custom::USB_MAX_MS}}),
        &[],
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
        "Propose one profile or index with evidence. For query document the source and purpose of each command. Use test for authorized trials. The user enables monitoring.",
        choice,
        &["evidence"],
    );
    Value::Array(tools)
}

static DEFINITIONS: LazyLock<Value> = LazyLock::new(definitions);
pub fn tools() -> Value {
    DEFINITIONS.clone()
}

// Static MCP discovery lists both uses of sample. Once the session is known,
// CLI and provider clients receive only the arguments authorized for the task.
pub(crate) fn scope_task_tools(
    tools: &mut Vec<Value>,
    practice: bool,
    allow_capture: bool,
    allow_usb: bool,
) {
    // A query-only receiver can still be observed via its independent USB grant.
    if !allow_usb || practice {
        tools.retain(|t| t["function"]["name"] != "usbCapture");
    }
    if !allow_capture {
        tools.retain(|tool| {
            !matches!(
                tool["function"]["name"].as_str(),
                Some("capture" | "selectReports")
            )
        });
    }
    if let Some(tool) = tools.iter_mut().find(|t| t["function"]["name"] == "replay") {
        let f = &mut tool["function"];
        let modes = [("capture", allow_capture), ("usb", allow_usb)]
            .into_iter()
            .filter_map(|(mode, ok)| ok.then_some(mode))
            .collect::<Vec<_>>();
        if modes.is_empty() {
            f["parameters"]["properties"]
                .as_object_mut()
                .unwrap()
                .remove("observed");
            f["parameters"]["required"] = json!(["profile", "frames"]);
            f["description"] =
                json!("Offline only. Supply up to eight complete ordered reply sets. No commands.");
        } else {
            f["parameters"]["properties"]["observed"]["enum"] = json!(modes);
        }
    }
    if practice {
        super::practice::scope_practice_tools(tools);
    } else if let Some(tool) = tools.iter_mut().find(|t| t["function"]["name"] == "sample") {
        let f = &mut tool["function"];
        f["description"] = json!("Read filtered percentage candidates once. No arguments.");
        f["parameters"]["properties"] = json!({});
    }
}

pub(super) fn schema(guide: &str) -> Value {
    json!({"profile":profile_schema(),
        "guide":guide,
        "offsetBase":"ID at byte 0. Prefix follows ID. All fields must fit the selected input/feature report.",
        "reports":"source is report 0. Use source.reports[] for reports 1..7 on the same VID:PID and usagePage:usage. Reference every report. batteries[].report defaults to 0. Override report inside status or a flag for split data. replay takes frames[].hex in profile order.",
        "query":"Use documented battery/status requests or the exact stable request observed in at least two controlled USB query/reply pairs. With live.usb, require two complete fixed-query cycles in first-use order, no interruptions, each <=1400 ms. analysis.cycles, analysis.dependencies and analysis.flows are hints only. Verify both branches twice and session continuation within each trace. For parameters require three complete runs varying every copied byte, one matching the full template. No parameters on initialization. For query.sequence require three consecutive pairs with matching byte echoes (two independent pairs if sessionPolls=2). Checksum covers [start,offset). Match query.bytes[0] and total length including ID to inspect.reports outputIds/outputLength or featureIds/featureLength. Include a nonempty response prefix excluding ID. timeoutMs defaults to 500. Unique queries together get 1400 ms. Identical queries can share distinct input replies. No automatic transmission.",
        "confirmation":"Validate, replay and propose. A query needs manual desktop review before a one-time test. Then inspect status or audit. Never request approval through tool arguments.",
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
        "kind":"Use inspect.componentKind if selected. One kind per profile. A shared keyboard and mouse receiver may use other when both levels share one collection. Device kind cannot grant access to additional reports.",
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
    if part_kind(args).is_err()
        || map.keys().any(|k| params["properties"].get(k).is_none())
        || params["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| !map.contains_key(k.as_str().unwrap()))
    {
        return false;
    }
    if matches!(name, "capture" | "usbCapture")
        && map
            .get("label")
            .is_some_and(|v| !v.as_str().is_some_and(super::usb_analysis::valid_label))
    {
        return false;
    }
    match name {
        "cycleLab" => {
            args.get("profile").is_none_or(Value::is_object)
                && args
                    .get("mode")
                    .is_none_or(|v| v == "dynamic" || v == "session")
        }
        "usbCapture" => match map.get("action").map(Value::as_str) {
            None | Some(Some("start" | "watch")) => map.get("durationMs").is_none_or(|v| {
                v.as_u64().is_some_and(|ms| {
                    (2000..=u64::from(crate::hid::custom::USB_MAX_MS)).contains(&ms)
                })
            }),
            Some(Some("status" | "stop" | "analyze")) => map.len() == 1,
            _ => false,
        },
        "capture" | "selectReports" => {
            map.get("count")
                .is_none_or(|v| matches!(v.as_u64(), Some(1..=3)))
                && map.get("reports").is_none_or(|v| {
                    v.as_array().is_some_and(|ids| {
                        (1..=8).contains(&ids.len())
                            && ids.iter().enumerate().all(|(i, n)| {
                                matches!(n.as_u64(), Some(0..=255)) && !ids[..i].contains(n)
                            })
                    })
                })
        }
        "sample" => map
            .get("actions")
            .is_none_or(super::practice::valid_actions),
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
                        && map.get("reportIndices").is_none_or(|indices| {
                            indices.as_array().is_some_and(|list| {
                                list.len() == v.len()
                                    && list[0] == args["report"]
                                    && list.iter().all(|id| id.as_u64().is_some_and(|n| n <= 255))
                            })
                        })
                        && map.get("components").map_or(v.len() == 1, |names| {
                            names.as_array().is_some_and(|ns| ns.len() == v.len())
                        })
                        && map.get("fields").is_none_or(|fields| {
                            let allowed = &params["properties"]["fields"]["items"]["properties"];
                            map.contains_key("components")
                                && fields.as_array().is_some_and(|list| {
                                    list.len() == v.len()
                                        && list.iter().all(|f| {
                                            f.as_object().is_some_and(|o| {
                                                o.keys().all(|k| allowed.get(k).is_some())
                                            })
                                        })
                                })
                        })
                })
        }
        "calibration" => {
            map.is_empty()
                || (map.len() == 1 && args["library"].is_object())
                || (map.len() == 2
                    && args["profile"].is_object()
                    && args["frames"]
                        .as_array()
                        .is_some_and(|v| (1..=256).contains(&v.len())))
        }
        "compose" => args["components"]
            .as_array()
            .is_some_and(|v| (1..=8).contains(&v.len())),
        "replay" => {
            args["profile"].is_object()
                && match (args.get("observed"), args.get("frames")) {
                    (Some(source), None) => matches!(source.as_str(), Some("capture" | "usb")),
                    (None, Some(frames)) => frames.is_array(),
                    _ => false,
                }
        }
        _ => map.is_empty(),
    }
}
