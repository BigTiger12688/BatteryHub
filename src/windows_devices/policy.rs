//! Local AI interface. Discovery opens no devices. Only a named, enabled,
//! installed route can be probed. A proposed policy never changes live state.
use super::{aap, sessions};
use crate::hid::{custom, system};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn schema() -> Value {
    json!({"name":"monitorPolicy","description":"Inspect Windows session policies and bridge interface counts. Omit rule for inventory. Patch returns a validated importable personal file without activation. probe=true requests a one-shot read using the installed rule only. Do not loop probes.",
    "inputSchema":{"type":"object","additionalProperties":false,"required":["task"],"properties":{
        "task":{"type":"string","const":"local:system"},
        "rule":{"type":"string","maxLength":80},
        "probe":{"type":"boolean"},
        "patch":{"type":"object","additionalProperties":false,"minProperties":1,"properties":{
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
}
pub(crate) fn invoke(args: Value) -> Result<Value, String> {
    let Request { rule, patch, probe } = serde_json::from_value(args).map_err(|e| e.to_string())?;
    let mut result = json!({"interfaces":aap::diagnostics(),"hardwareRead":false,"applied":false,
        "adaptivePoll":crate::monitor::Settings::load_current().adaptive_poll});
    let known=system::windows_sources().iter().filter_map(|&(_,id)|{
        let src=system::source(id)?;
        let listen=src.supports_listen();
        Some((id,json!({"rule":id,"transport":src.transport,"listenSupported":listen,"enabled":!custom::native::deleted(id),"polling":src.polling?})))
    }).collect::<std::collections::BTreeMap<_,_>>();
    let Some(id) = rule else {
        if patch.is_some() || probe {
            return Err("Specify one rule".into());
        }
        result["rules"] = json!(known.into_values().collect::<Vec<_>>());
        return Ok(result);
    };
    result["current"] = known
        .get(id.as_str())
        .ok_or("Unknown session rule")?
        .clone();
    if let Some(patch) = patch {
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
        let exported = custom::command("ruleFile", json!({"rule":id}))?;
        let mut file: Value =
            serde_json::from_str(exported["json"].as_str().ok_or("Missing rule")?)
                .map_err(|e| e.to_string())?;
        let flows = file["config"]["flows"]
            .as_array_mut()
            .ok_or("Missing flows")?;
        for f in flows {
            let policy = f["system"]["polling"]
                .as_object_mut()
                .ok_or("Missing policy")?;
            policy.extend(patch.clone());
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
