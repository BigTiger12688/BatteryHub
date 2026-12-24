//! Local AI interface. Discovery opens no devices. Only a named, enabled,
//! installed route can be probed. A proposed policy never changes live state.
use super::{aap, sessions};
use crate::hid::{custom, system};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn power_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["mode","idleIntervalSec"],
        "description":"Only background queries while idle. Never request faster than the device interval. Preserve the user's choice.",
        "properties":{"mode":{"enum":["adaptive","fixed","normal"]},"idleIntervalSec":{"type":"integer","minimum":3,"maximum":120}}})
}

pub(crate) fn schema() -> Value {
    json!({"name":"monitorPolicy","description":"Inspect battery monitoring. Omit rule for Windows routes and personal IDs. diagnostics=true reads saved communication statistics without probing. rule accepts library ID, VID:PID or custom:<id>. patch.powerPolicy previews a validated file without activation. Other patch fields and one-shot probe are for Windows session rules only. Do not loop probes.",
    "inputSchema":{"type":"object","additionalProperties":false,"required":["task"],"properties":{
        "task":{"type":"string","const":"local:system"},
        "rule":{"type":"string","maxLength":80},
        "probe":{"type":"boolean"},
        "diagnostics":{"type":"boolean"},
        "patch":{"type":"object","additionalProperties":false,"minProperties":1,"properties":{
            "powerPolicy":power_schema(),
            "listen":{"type":"boolean"},"interval":{"type":"integer","minimum":5,"maximum":65535},
            "retry":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"integer","minimum":5,"maximum":65535}},
            "expiry":{"type":"integer","minimum":1,"maximum":65535},"clearOnFailure":{"type":"boolean"},
            "freshnessSec":{"type":"integer","minimum":0,"maximum":65535}
        }}
    }}})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    rule: Option<String>,
    patch: Option<serde_json::Map<String, Value>>,
    #[serde(default)]
    probe: bool,
    #[serde(default)]
    diagnostics: bool,
}
pub(crate) fn invoke(args: Value) -> Result<Value, String> {
    let Request {
        rule,
        patch,
        probe,
        diagnostics,
    } = serde_json::from_value(args).map_err(|e| e.to_string())?;
    if rule
        .as_ref()
        .is_some_and(|id| id.is_empty() || id.len() > 80)
    {
        return Err("Expected one rule ID".into());
    }
    let library = crate::update::library::assistant_snapshot()?;
    custom::native::refresh_for_assistant()?;
    let mut result = json!({"libraryVersion":library.version,"interfaces":aap::diagnostics(),"hardwareRead":false,"applied":false,
        "adaptivePoll":crate::monitor::Settings::load_current().adaptive_poll});
    if diagnostics {
        result["diagnostics"] = crate::energy::all();
    }
    let known=system::windows_sources().iter().filter_map(|&(_,id)|{
        let src=system::source(id)?;
        let listen=src.supports_listen();
        Some((id,json!({"rule":id,"powerPolicy":custom::native::power_policy(id).unwrap_or_default(),"transport":src.transport,"listenSupported":listen,"enabled":!custom::native::deleted(id),"polling":src.polling?})))
    }).collect::<std::collections::BTreeMap<_,_>>();
    let Some(id) = rule else {
        if patch.is_some() || probe {
            return Err("Specify one rule".into());
        }
        result["rules"] = json!(known.into_values().collect::<Vec<_>>());
        result["personal"] = custom::personal_policies()?;
        return Ok(result);
    };
    let session = known.get(id.as_str());
    let personal = id.strip_prefix("custom:");
    if let Some(rule) = session {
        result["current"] = rule.clone();
    } else {
        if probe {
            return Err("Only Windows sessions support probe".into());
        }
        if personal.is_none() {
            result["current"] = custom::native::policy_info(&id)?;
        }
    }
    if let Some(mut patch) = patch {
        let fields = schema();
        if probe
            || patch.is_empty()
            || patch.iter().any(|(k, v)| {
                v.is_null()
                    || fields["inputSchema"]["properties"]["patch"]["properties"]
                        .get(k)
                        .is_none()
            })
        {
            return Err("Preview accepts only polling fields, without a probe".into());
        }
        let power = patch.remove("powerPolicy");
        if !patch.is_empty() && session.is_none() {
            return Err("Only powerPolicy is available for this rule".into());
        }
        if let Some(key) = personal {
            return custom::personal_policy_preview(key, power, result);
        }
        let exported = custom::command("ruleFile", json!({"rule":id}))?;
        let mut file: Value =
            serde_json::from_str(exported["json"].as_str().ok_or("Missing rule")?)
                .map_err(|e| e.to_string())?;
        if let Some(power) = power {
            file["powerPolicy"] = power;
        }
        if !patch.is_empty() {
            let flows = file["config"]["flows"]
                .as_array_mut()
                .ok_or("Missing flows")?;
            for f in flows {
                let policy = f["system"]["polling"]
                    .as_object_mut()
                    .ok_or("Missing policy")?;
                policy.extend(patch.clone());
            }
        }
        let preview = custom::command(
            "rulePreview",
            json!({"rule":id,"revision":exported["revision"],"file":file}),
        )?;
        let encoded = preview["imported"].to_string();
        if encoded.len() > 65536 {
            return Err("Rule too large".into());
        }
        result["filename"] = exported["filename"].clone();
        result["json"] = Value::String(encoded);
        result["identical"] = preview["identical"].clone();
    } else if let Some(key) = personal {
        return custom::personal_policy_preview(key, None, result);
    } else if probe {
        if custom::native::deleted(&id) {
            return Err("Disabled rule".into());
        }
        result["results"] = sessions::probe(&id)?;
        result["hardwareRead"] = Value::Bool(result["results"].as_array().is_some_and(|a| {
            a.iter()
                .any(|v| v["samples"].as_array().is_some_and(|a| !a.is_empty()))
        }));
    }
    Ok(result)
}
