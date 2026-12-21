//! Prepare standard support profiles or stage a reviewed library file, offline.
use batteryhub::hid::custom::{command, validate_library};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, fs, io::Write, path::PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    trial: u8,
    issue: u32,
    version: String,
    device: String,
    fingerprint: String,
    samples: Vec<Sample>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    verdict: String,
    failure: Option<String>,
    #[serde(default)]
    reference: String,
    release: Option<u16>,
    #[serde(default)]
    cells: Vec<Cell>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cell {
    value: Option<String>,
    charging: bool,
    online: bool,
    status: Option<String>,
    #[serde(rename = "full")]
    _full: Option<bool>,
    #[serde(rename = "muted")]
    _muted: Option<bool>,
}

fn ids(profile: &Value) -> String {
    let src = &profile["source"];
    format!(
        "{:04X}:{:04X}",
        src["vid"].as_u64().unwrap(),
        src["pid"].as_u64().unwrap()
    )
}

fn stage(issue: u32, candidate: &Value, report: &Report, base: &[u8]) -> Result<Vec<u8>, String> {
    let p = &candidate["profile"];
    let src = &p["source"];
    if report.trial != 1
        || issue != report.issue
        || report.version.trim().is_empty()
        || report.device != ids(p)
        || candidate["fingerprint"] != report.fingerprint
    {
        return Err("Wrong issue, profile fingerprint or device".into());
    }
    if src.get("query").is_some()
        || src["reports"]
            .as_array()
            .is_some_and(|rs| rs.iter().any(|r| r.get("query").is_some()))
    {
        return Err(
            "Vendor queries require manual Rust review and explicit consent. Library rule refused."
                .into(),
        );
    }
    let Some(release @ 1..=65534) = report.samples.first().and_then(|s| s.release) else {
        return Err("No valid hardware release".into());
    };
    let parts = src["batteries"].as_array();
    let n = parts.map_or(1, Vec::len);
    if !(2..=8).contains(&report.samples.len())
        || report.samples.iter().any(|s| {
            s.release != Some(release)
                || s.verdict != "match"
                || s.failure.is_some()
                || s.reference.trim().is_empty()
                || s.cells.len() != n
                || !s.cells.iter().any(|c| c.online && c.value.is_some())
        })
    {
        return Err("Require 2–8 matched, referenced samples of the same hardware revision".into());
    }
    for i in 0..n {
        let mut levels = std::collections::BTreeSet::new();
        let mut charging = std::collections::BTreeSet::new();
        for s in &report.samples {
            let c = &s.cells[i];
            if !c.online {
                continue;
            }
            if matches!(
                c.status.as_deref(),
                Some("unknown" | "error" | "sleeping" | "offline")
            ) {
                return Err("Unverified component status".into());
            }
            if let Some(v) = &c.value {
                if v.trim().is_empty() || v.len() > 32 {
                    return Err("Invalid component value".into());
                }
                // Check unambiguous single references as well as the user's verdict.
                // Free text, approximate levels and multi-part references need human review.
                if n == 1
                    && let Some(actual) = v.strip_suffix('%').and_then(|v| v.parse::<u8>().ok())
                    && let Ok(known) = s
                        .reference
                        .trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<u8>()
                    && actual != known
                {
                    return Err("Reference percentage does not match the reading".into());
                }
                levels.insert(v);
                charging.insert(c.charging);
            }
        }
        let part = parts.map_or(src, |parts| &parts[i]);
        if levels.len() < 2 || (part.get("charge").is_some() && charging.len() < 2) {
            return Err(format!(
                "Part {} needs different battery levels and any configured charging transition",
                i + 1
            ));
        }
    }
    // Use only the original profile for the rule. Feedback never supplies code,
    // protocol bytes, names or arbitrary file paths.
    validate_library(base)?;
    let mut doc: Value = serde_json::from_slice(base).map_err(|e| e.to_string())?;
    doc["version"] = json!(doc["version"].as_u64().unwrap() + 1);
    let id = format!(
        "issue-{}-{}-{:04x}",
        issue,
        ids(p).replace(':', "-").to_lowercase(),
        release
    );
    doc["rules"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":id,"release":release,"profile":p}));
    let output = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    validate_library(&output)?;
    Ok(output)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if !matches!(
        (args.first().map(String::as_str), args.len()),
        (Some("prepare"), 3) | (Some("stage"), 4)
    ) {
        return Err("prepare ISSUE PROFILE.json | stage ISSUE PROFILE.json REPORT.json".into());
    }
    let issue = args[1].parse::<std::num::NonZeroU32>()?.get();
    let profile = fs::read_to_string(&args[2])?;
    let checked = command("trialProfile", json!({"json":profile}))?;
    let hash = checked["fingerprint"].as_str().unwrap();
    let folder = PathBuf::from("target/device-trials");
    let (name, bytes) = if args[0] == "prepare" {
        (
            format!("BatteryHub-{issue}-{}.json", &hash[..16]),
            serde_json::to_vec(&checked["profile"])?,
        )
    } else {
        let input = fs::read_to_string(&args[3])?;
        let raw = input.trim_start_matches('\u{feff}').trim();
        let data = raw
            .strip_prefix("```json")
            .and_then(|s| s.strip_suffix("```"))
            .unwrap_or(raw);
        let report: Report = serde_json::from_str(data)?;
        let out = stage(
            issue,
            &checked,
            &report,
            &fs::read("device-library/library.json")?,
        )?;
        (format!("library-{issue}-{}.json", &hash[..16]), out)
    };
    fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    if !path.exists() {
        fs::File::create_new(&path)?.write_all(&bytes)?;
    } else if fs::read(&path)? != bytes {
        return Err("Output already exists with different contents. Review it first.".into());
    }
    println!(
        "{} · {} · SHA256 {hash}",
        path.display(),
        ids(&checked["profile"])
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_feedback_can_stage_a_new_library() {
        let candidate = command(
            "trialProfile",
            json!({"json":include_str!("../docs/custom-device.example.json")}),
        )
        .unwrap();
        let base = br#"{"schema":1,"version":11,"rules":[]}"#;
        let sample = |v: &str, c: bool| json!({"reference":v,"release":258,"verdict":"match","cells":[{"online":true,"value":v,"charging":c}]});
        let mut r:Report=serde_json::from_value(json!({"trial":1,"issue":3,"version":"dev","device":"1234:ABCD","fingerprint":candidate["fingerprint"],"samples":[sample("72%",true),sample("76%",false)]})).unwrap();
        let run = |report: &Report| stage(3, &candidate, report, base);
        let staged = run(&r).unwrap();
        assert_eq!(validate_library(&staged).unwrap(), 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&staged).unwrap()["version"],
            12
        );
        assert!(stage(3, &candidate, &r, &staged).is_err());
        assert!(stage(4, &candidate, &r, base).is_err());
        r.samples[1].release = Some(259);
        assert!(run(&r).is_err());
        r.samples[1].release = Some(258);
        r.samples[0].cells[0].charging = false;
        assert!(run(&r).is_err());
        r.samples[0].cells[0].charging = true;
        r.samples[1].reference = "99%".into();
        assert!(run(&r).is_err());
        r.samples[1].reference = "76%".into();
        r.samples[1].verdict = "mismatch".into();
        assert!(run(&r).is_err());
        r.samples[1].verdict = "match".into();
        r.fingerprint.clear();
        assert!(run(&r).is_err());
    }
}
