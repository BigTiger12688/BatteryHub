//! Local AI interface. Discovery opens no devices. Only a named, enabled,
//! installed route can be probed. A proposed policy never changes live state.
use super::{aap, sessions};
use crate::energy::PowerPolicy;
use crate::hid::{custom, system};
use serde::Deserialize;
use serde_json::{Value, json};

impl PowerPolicy {
    /// Portable files omit default options. Inspection always shows every value.
    pub(crate) fn assistant_view(self) -> Value {
        json!({"mode":self.mode,"idleIntervalSec":self.idle_interval_sec,
            "interaction":self.interaction,"maxDeferralMs":self.max_deferral_ms,"backoffSec":self.backoff_sec,
            "retryMode":self.retry_mode, "lateReplyMs":self.late_reply_ms,"commandGapMs":self.command_gap_ms,
            "preferActivity":self.prefer_activity,"idleWatch":self.idle_watch,
            "chargeWatch":self.charge_watch,
            "firstReplyExtraMs":self.first_reply_extra_ms})
    }

    /// Apply an AI proposal to the current rule before using the import validator.
    pub(crate) fn preview_patch(self, patch: Value) -> Result<Self, String> {
        let Value::Object(fields) = patch else {
            return Err("Expected a powerPolicy object".into());
        };
        if fields.is_empty() {
            return Err("Specify at least one powerPolicy field".into());
        }
        let mut current = self.assistant_view();
        for (key, value) in fields {
            current[key] = value;
        }
        serde_json::from_value(current).map_err(|e| e.to_string())
    }
}

pub(crate) fn power_schema() -> Value {
    let defaults = PowerPolicy::default();
    json!({"type":"object","additionalProperties":false,"required":["mode","idleIntervalSec"],
    "description":"Keep existing choices. Idle scheduling and background HID or Bluetooth interaction are independent. Do not shorten the original device interval.",
    "properties":{
        "mode":{"type":"string","enum":["adaptive","fixed","normal"],"default":defaults.mode},
        "idleIntervalSec":{"type":"integer","minimum":3,"maximum":120,"default":defaults.idle_interval_sec},
        "interaction":{"type":"string","enum":["normal","gentle","passive"],"default":defaults.interaction,
            "description":"Gentle briefly defers optional HID queries during sustained input. Passive suspends active background HID and Bluetooth queries, retaining incoming reports. Query-only devices may stop updating."},
        "maxDeferralMs":{"type":"integer","minimum":100,"maximum":3000,"default":defaults.max_deferral_ms,
            "description":"Maximum input-related delay in milliseconds for gentle mode."},
        "backoffSec":{"type":"integer","minimum":0,"maximum":120,"default":defaults.backoff_sec,
            "description":"Maximum extra delay in seconds after repeated failures. Zero disables this backoff. Separate from Windows session retry."},
        "retryMode":{"type":"string","enum":["adaptive","configured"],"default":defaults.retry_mode,
            "description":"Adaptive can tune repeated HID exchanges. Configured disables learned adjustments. Neither adds commands."},
        "lateReplyMs":{"type":"integer","minimum":0,"maximum":500,"default":defaults.late_reply_ms,
            "description":"Maximum wait for an eligible matching reply before resending, inside the existing budget. Zero disables extra waiting."},
        "commandGapMs":{"type":"integer","minimum":0,"maximum":250,"default":defaults.command_gap_ms,
            "description":"Requested gap after a confirmed directory reply or a validated step in a personal query. Zero uses the mode default. Has no effect on single-stage queries."},
        "preferActivity":{"type":"boolean","default":defaults.prefer_activity,
            "description":"With adaptive polling, mode=adaptive and attributable wireless mouse or keyboard input, reduce optional idle queries. Passive listening continues without extra probes. Quiet input cannot establish sleep."},
        "idleWatch":{"type":"string","enum":["auto","timed","events"],"default":defaults.idle_watch,
            "description":"Requires adaptive polling, mode=adaptive and preferActivity=true. Auto uses available activity and response evidence. Timed keeps periodic checks. Events waits for attributable input or independent reports while idle when reliable. Loss of monitoring or urgent changes can resume checks. Changes without a signal may be detected later."},
        "chargeWatch":{"type":"string","enum":["auto","scheduled"],"default":defaults.charge_watch,
            "description":"In adaptive mode, auto accepts verified charge-only status from native wireless listeners without sending a query. Shared receivers with adaptive polling may bring a planned check forward on a trusted queue hint within the existing budget, subject to sleep, busy input, game and passive protections. Scheduled ignores standalone charge hints for both status updates and early queries. Both keep normal polling and accept complete validated reports and replies."},
        "firstReplyExtraMs":{"type":"integer","minimum":0,"maximum":1000,"default":defaults.first_reply_extra_ms,
            "description":"Allow an eligible HID battery command to reserve up to this many milliseconds of its second wait for the first reply. Zero permits adaptive timing or keeps original timing with retryMode=configured. No extra attempts or time. Single-attempt, manual, urgent and game-protected reads skip this extension."}
    }})
}

pub(crate) fn schema() -> Value {
    let mut patch = power_schema();
    patch.as_object_mut().unwrap().remove("required");
    patch["minProperties"] = json!(1);
    patch["description"] = json!(
        "Only supply fields to change. Other settings are preserved. Does not modify device-local overrides."
    );
    json!({"name":"monitorPolicy","description":"Inspect battery monitoring. Omit rule for Windows routes and personal IDs. rule accepts library ID, VID:PID or custom:<id>. patch.powerPolicy previews a validated file without activation. Other patch fields and one-shot probe are for Windows session rules only. Do not loop probes.",
    "inputSchema":{"type":"object","additionalProperties":false,"required":["task"],"properties":{
        "task":{"type":"string","const":"local:system"},
        "rule":{"type":"string","maxLength":80},
        "probe":{"type":"boolean"},
        "diagnostics":{"type":"boolean","description":concat!(
            "When requested, read the last saved communication statistics without probing. ",
            "Optional devices[].transport shows HID or Bluetooth counters for that run, pause state, interaction, lastDurationMs, lastSuccessMs, timeouts, pending, lateReplies, retriedReads, recoveredReads (gauge received in a retried transaction), suppressedRetries, longReads (at least 1 s), recent events (newest first), and remaining backoffMs as of the checkpoint. ",
            "Optional transport.stages[] separates directory, measurement and other commands. Compare firstTimeouts against firstAttempts, activeTimeouts against activeAttempts and idleTimeouts against idleAttempts. Check firstResponses, lastFirstResponseMs, firstReplyExtraMs (actual time borrowed), gapMs, trial and rollbacks. Explain current.powerPolicy and the evidence for any proposed change. Timing alone cannot establish the cause. ",
            "Optional transport.idleStats counts transmitted batches by trigger (timerReads, wakeReads, priorityReads). watchdogReads is a subset of timerReads. Check idleHolds and coveredPolls separately from passiveReports. eventWait indicates a current wait for events, never proof of hardware sleep. ",
            "Optional devices[].screen covers quietQueries, inputMatches (correlation only), pausedCycles (scheduler cycles), deferred, lastReason (locked/displayOff/disconnected/suspend/inputCorrelation) and firstLiveMs after resume for this session. Missing data means unmeasured."
        )},
        "patch":{"type":"object","additionalProperties":false,"minProperties":1,"properties":{
            "powerPolicy":patch,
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
    let ids = system::active_windows_ids();
    let known = ids.iter().map(String::as_str).filter_map(|id| {
        let src = system::source(id)?;
        let listen = src.supports_listen();
        Some((id,json!({
            "rule":id,
            "powerPolicy":custom::native::power_policy(id).unwrap_or_default().assistant_view(),
            "transport":src.transport, "listenSupported":listen,
            "enabled":!custom::native::deleted(id), "polling":src.polling?
        })))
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
            let current: Option<PowerPolicy> =
                serde_json::from_value(file["powerPolicy"].clone()).map_err(|e| e.to_string())?;
            file["powerPolicy"] = json!(current.unwrap_or_default().preview_patch(power)?);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy::{ChargeWatch, IdleWatch};

    #[test]
    fn charge_watch_patch_preserves_idle_watch_and_can_restore_portable_defaults() {
        let original = PowerPolicy {
            idle_watch: IdleWatch::Events,
            ..Default::default()
        };
        let scheduled = original
            .preview_patch(json!({"chargeWatch":"scheduled"}))
            .unwrap();
        assert_eq!(scheduled.charge_watch, ChargeWatch::Scheduled);
        assert_eq!(scheduled.idle_watch, IdleWatch::Events);
        let restored = scheduled
            .preview_patch(json!({"chargeWatch":"auto"}))
            .unwrap();
        assert_eq!(restored, original);
        assert!(json!(restored).get("chargeWatch").is_none());
        assert_eq!(restored.assistant_view()["chargeWatch"], "auto");
    }
}
