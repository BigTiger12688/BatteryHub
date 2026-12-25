//! Prepare standard support profiles or stage a reviewed library file, offline.
use batteryhub::hid::custom::{command, portable_profile, validate_library};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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
    #[serde(default)]
    references: Vec<String>,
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
    full: Option<bool>,
    muted: Option<bool>,
}

fn ids(profile: &Value) -> String {
    let src = &profile["source"];
    format!(
        "{:04X}:{:04X}",
        src["vid"].as_u64().unwrap(),
        src["pid"].as_u64().unwrap()
    )
}

// Only values the profile decoder can emit count towards coverage.
// Human review still checks free text, units and independent observations.
fn check_level(part: &Value, value: &str, reference: &str) -> bool {
    let scale = part["scale"].as_str().unwrap_or("percent");
    let reference = reference.trim();
    match scale {
        "percent" | "estimate" => {
            let prefix = if scale == "estimate" { "~" } else { "" };
            let Some(n) = value
                .strip_prefix(prefix)
                .and_then(|s| s.strip_suffix('%'))
                .and_then(|s| s.parse::<u8>().ok())
            else {
                return false;
            };
            n <= 100
                && value == format!("{prefix}{n}%")
                && (reference == format!("{n}%")
                    || reference == format!("{n}")
                    || reference == value)
        }
        "bars" => {
            let max = part["max"].as_u64().unwrap() - part["min"].as_u64().unwrap();
            let Some(n) = value.split('/').next().and_then(|s| s.parse::<u64>().ok()) else {
                return false;
            };
            n <= max && value == format!("{n}/{max}") && reference == value
        }
        "state" => {
            let declared = |label: &str| {
                part["states"].as_array().is_some_and(|states| {
                    states.iter().any(|s| {
                        s["label"]
                            .as_str()
                            .is_some_and(|v| v.eq_ignore_ascii_case(label))
                    })
                })
            };
            declared(value)
                && !matches!(value, "Unknown" | "Offline")
                && [
                    "Empty", "Critical", "Low", "Normal", "Medium", "High", "Full",
                ]
                .contains(&value)
                && value.eq_ignore_ascii_case(reference)
        }
        _ => false,
    }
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
    let Some(release @ 1..=65534) = report.samples.first().and_then(|s| s.release) else {
        return Err("No valid hardware release".into());
    };
    let parts = src["batteries"].as_array();
    let n = parts.map_or(1, Vec::len);
    if !(2..=32).contains(&report.samples.len())
        || report.samples.iter().any(|s| {
            s.release != Some(release)
                || s.verdict != "match"
                || s.failure.is_some()
                || s.cells.len() != n
                || if n == 1 {
                    s.reference.trim().is_empty() || !s.references.is_empty()
                } else {
                    s.references.len() != n || s.references.iter().any(|r| r.trim().is_empty())
                }
        })
    {
        return Err("Require 2–32 matched samples with references for each part of the same hardware revision".into());
    }
    for i in 0..n {
        let part = parts.map_or(src, |parts| &parts[i]);
        let mut levels = std::collections::BTreeSet::new();
        let mut modes = std::collections::BTreeSet::new();
        let mut seen = [[false; 2]; 4];
        let fields = ["online", "charge", "full", "mute"];
        for s in &report.samples {
            let c = &s.cells[i];
            let reference = if n == 1 {
                &s.reference
            } else {
                &s.references[i]
            };
            let status = c.status.as_deref().unwrap_or("");
            if let Some(states) = part["status"]["states"].as_array() {
                modes.insert(status);
                if !states.iter().any(|entry| entry["label"] == status)
                    || (status == "charging") != c.charging
                    || (status == "full") != c.full.unwrap_or(false)
                {
                    return Err(format!("Part {} status contradicts the mapping", i + 1));
                }
            } else if !status.is_empty() {
                return Err(format!("Part {} has no status field", i + 1));
            }
            if c.charging && part.get("charge").is_none() && status != "charging"
                || c.muted == Some(true) && part.get("mute").is_none()
            {
                return Err(format!("Part {} flag is not configured", i + 1));
            }
            seen[0][usize::from(c.online)] = true;
            if !c.online {
                if !reference.trim().eq_ignore_ascii_case("offline")
                    || c.value.is_some()
                    || c.charging
                    || c.full == Some(true)
                    || c.muted == Some(true)
                    || !matches!(status, "" | "offline")
                {
                    return Err(format!("Part {} inconsistent offline reading", i + 1));
                }
                continue;
            }
            if status == "sleeping"
                && c.value.is_none()
                && part.get("status").is_some()
                && reference.trim().eq_ignore_ascii_case("sleeping")
            {
                continue;
            }
            if !matches!(status, "" | "normal" | "charging" | "full")
                || (status == "charging" && !c.charging)
                || (status == "full" && c.full != Some(true))
            {
                return Err(format!("Part {} unverified status", i + 1));
            }
            let Some(v) = &c.value else {
                return Err(format!("Part {} missing level", i + 1));
            };
            if !check_level(part, v, reference) {
                return Err(format!(
                    "Part {} level or reference contradicts the profile",
                    i + 1
                ));
            }
            levels.insert(v);
            for (idx, flag) in [Some(c.charging), c.full, c.muted].into_iter().enumerate() {
                if let Some(value) = flag {
                    seen[idx + 1][usize::from(value)] = true;
                }
            }
        }
        if let Some(states) = part["status"]["states"].as_array() {
            for state in states {
                let label = state["label"].as_str().unwrap_or("");
                if !matches!(label, "unknown" | "error") && !modes.contains(label) {
                    return Err(format!("Part {} needs an observation for {label}", i + 1));
                }
            }
        }
        if levels.len() < 2 {
            return Err(format!("Part {} needs two distinct levels", i + 1));
        }
        for (field, observed) in fields.into_iter().zip(seen) {
            if part.get(field).is_some() && observed != [true, true] {
                return Err(format!("Part {} needs both states of {field}", i + 1));
            }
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
    let name = p["name"].as_str().ok_or("Missing name")?;
    doc["updated"] = json!(chrono::Utc::now().date_naive().to_string());
    doc["changes"] = json!({"zh":format!("新增 {name} · {} · #{issue}",ids(p)),
        "en":format!("Added {name} · {} · #{issue}",ids(p))});
    let formatted = portable_profile(&json!({"profile":p}))?;
    let profile: Value =
        serde_json::from_str(formatted["json"].as_str().ok_or("Profile export failed")?)
            .map_err(|e| e.to_string())?;
    doc["rules"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":id,"release":release,"profile":profile,
        "review":{"issue":issue,"samples":report.samples.len(),"fingerprint":report.fingerprint}}));
    let output = encode(&doc);
    validate_library(&output)?;
    Ok(output)
}

// One hardware ID or profile per line keeps review diffs independent of library size.
fn encode(doc: &Value) -> Vec<u8> {
    let fields = doc
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| {
            let text = match key.as_str() {
                "rules" => format!(
                    "[\n{}\n  ]",
                    value
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| format!("    {r}"))
                        .collect::<Vec<_>>()
                        .join(",\n")
                ),
                _ => value.to_string(),
            };
            format!("  {}: {text}", json!(key))
        })
        .collect::<Vec<_>>();
    format!("{{\n{}\n}}\n", fields.join(",\n")).into_bytes()
}

// Bind approval to the exact staged library AND the individual test observations.
// Raw feedback is never exported to the public library.
fn approval(bytes: &[u8], feedback: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(Sha256::digest(bytes));
    h.update(Sha256::digest(feedback));
    format!("{:x}", h.finalize())
}
// Offline only. The workflow supplies a repository template and replay fixtures.
// Return only canonical profile data and the two files needed for a draft PR.
fn bot(issue: u32) -> Result<(), Box<dyn std::error::Error>> {
    let input: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let profile = input["profile"].to_string();
    let checked = command("trialProfile", json!({"json":profile}))?;
    let exported = portable_profile(&json!({"profile":checked["profile"]}))?;
    let raw = exported["json"].as_str().ok_or("Missing export")?;
    let play = command(
        "lab",
        json!({"json":raw, "packets":input["packets"], "expected":input["expected"]}),
    )?;
    if play["isolated"] != true
        || play["enabled"] != true
        || play["profile"] != checked["profile"]
        || input["expected"]
            .as_array()
            .is_none_or(|a| a.len() < 3 || !a.contains(&json!(-1)))
    {
        return Err("Trial replay failed".into());
    }
    let mut output = json!({"fingerprint":checked["fingerprint"],"json":raw});
    if let Some(report) = input.get("report") {
        let base = batteryhub::library_files::source(std::path::Path::new("device-library"))?;
        let review = serde_json::from_value::<Report>(report.clone())
            .map_err(|_| "Invalid report".to_string())
            .and_then(|r| stage(issue, &checked, &r, &base));
        match review {
            Ok(bytes) => {
                let mut doc: Value = serde_json::from_slice(&bytes)?;
                output["rule"] = doc["rules"].as_array_mut().unwrap().pop().unwrap();
                doc.as_object_mut().unwrap().remove("rules");
                output["metadata"] = doc;
            }
            Err(reason) => output["reason"] = json!(reason),
        }
    }
    println!("{output}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args == ["validate-library"] {
        let bytes = batteryhub::library_files::source(std::path::Path::new("device-library"))?;
        let count = validate_library(&bytes)?;
        println!("Validated {count} library entries");
        return Ok(());
    }
    if let [action, number] = args.as_slice()
        && action == "bot"
    {
        return bot(number.parse::<std::num::NonZeroU32>()?.get());
    }
    if !matches!(
        (args.first().map(String::as_str), args.len()),
        (Some("prepare"), 3) | (Some("stage"), 4) | (Some("include"), 5)
    ) {
        return Err("prepare ISSUE PROFILE.json | stage ISSUE PROFILE.json REPORT.json | include ISSUE PROFILE.json REPORT.json REVIEW_SHA256".into());
    }
    let issue = args[1].parse::<std::num::NonZeroU32>()?.get();
    let profile = fs::read_to_string(&args[2])?;
    let checked = command("trialProfile", json!({"json":profile}))?;
    let hash = checked["fingerprint"].as_str().unwrap();
    let folder = PathBuf::from("target/device-trials");
    let library = PathBuf::from("device-library/metadata.json");
    let mut review = None;
    let (name, bytes) = if args[0] == "prepare" {
        (
            format!("BatteryHub-{issue}-{}.json", &hash[..16]),
            portable_profile(&json!({"profile":checked["profile"]}))?["json"]
                .as_str()
                .unwrap()
                .as_bytes()
                .to_vec(),
        )
    } else {
        let input = fs::read_to_string(&args[3])?;
        let raw = input.trim_start_matches('\u{feff}').trim();
        let data = raw
            .strip_prefix("```json")
            .and_then(|s| s.strip_suffix("```"))
            .unwrap_or(raw);
        let report: Report = serde_json::from_str(data)?;
        let root = library.parent().unwrap();
        let base = batteryhub::library_files::source(root)?;
        let out = stage(issue, &checked, &report, &base)?;
        let digest = approval(&out, input.as_bytes());
        let path = folder.join(format!("library-{issue}-{digest}.json"));
        if args[0] == "include" {
            if args[4] != digest
                || fs::read(&path)? != out
                || batteryhub::library_files::source(root)? != base
            {
                return Err("Review is stale. Stage again and inspect the diff.".into());
            }
            let temp = library.with_extension(format!("{}.tmp", std::process::id()));
            let mut f = fs::File::create_new(&temp)?;
            let mut meta: Value = serde_json::from_slice(&fs::read(&library)?)?;
            let doc: Value = serde_json::from_slice(&out)?;
            for key in ["changes", "version", "updated"] {
                meta[key] = doc[key].clone();
            }
            let added = doc["rules"].as_array().unwrap().last().unwrap();
            let dest = root
                .join("rules")
                .join(format!("{}.json", added["id"].as_str().unwrap()));
            f.write_all(&serde_json::to_vec_pretty(&meta)?)?;
            f.sync_all()?;
            drop(f);
            let mut rule = fs::File::create_new(&dest)?;
            if let Err(e) = rule
                .write_all(&serde_json::to_vec_pretty(added)?)
                .and_then(|_| rule.sync_all())
                .and_then(|_| fs::rename(&temp, &library))
            {
                drop(rule);
                let _ = fs::remove_file(&dest);
                let _ = fs::remove_file(&temp);
                return Err(e.into());
            }
            println!("Included issue #{issue} locally. Inspect git diff before committing.");
            return Ok(());
        }
        println!(
            "Issue #{issue} · {} samples · release {:04X}",
            report.samples.len(),
            report.samples[0].release.unwrap()
        );
        let doc: Value = serde_json::from_slice(&out)?;
        println!(
            "{}",
            serde_json::to_string_pretty(doc["rules"].as_array().unwrap().last().unwrap())?
        );
        review = Some(digest);
        (
            path.file_name().unwrap().to_string_lossy().into_owned(),
            out,
        )
    };
    fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    if !path.exists() {
        fs::File::create_new(&path)?.write_all(&bytes)?;
    } else if fs::read(&path)? != bytes {
        return Err("Output already exists with different contents. Review it first.".into());
    }
    if let Some(digest) = review {
        println!("Review SHA256 {digest}")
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
    fn multi_part_reviews_check_each_unit_and_flag_independently() {
        let profile = json!({"name":"Field kit","kind":"other","intervalSec":30,
        "source":{"type":"input","vid":4660,"pid":43981,"usagePage":65280,"usage":7,
            "reportId":7,"length":12,"batteries":[
            {"name":"Base","offset":1,"min":0,"max":4,"mask":7,"scale":"bars","online":{"offset":5,"mask":1}},
            {"name":"Spare","offset":3,"min":0,"max":1,"mask":1,"scale":"state",
              "states":[{"raw":0,"label":"normal"},{"raw":1,"label":"low"}],"mute":{"offset":5,"mask":2}}
        ]}});
        let candidate = command("trialProfile", json!({"profile":profile})).unwrap();
        let sample = |a: Option<&str>, b: &str, m: bool| {
            json!({"verdict":"match","release":3,
            "references":[a.unwrap_or("offline"),b],"cells":[
                {"value":a,"online":a.is_some(),"charging":false},
                {"value":b,"online":true,"charging":false,"muted":m}
            ]})
        };
        let mut report: Report = serde_json::from_value(
            json!({"trial":1,"issue":7,"version":"dev","device":"1234:ABCD",
            "fingerprint":candidate["fingerprint"],"samples":[sample(Some("1/4"),"Low",false),
                sample(Some("3/4"),"Normal",true),sample(None,"Normal",true)]}),
        )
        .unwrap();
        let run = |r: &Report| stage(7, &candidate, r, br#"{"schema":1,"version":1,"rules":[]}"#);
        assert!(run(&report).is_ok());
        report.samples[2].references[0] = "1/4".into();
        assert!(run(&report).is_err());
        report.samples[2].references[0] = "Offline".into();
        report.samples[0].references[0] = "3/4".into();
        assert!(run(&report).is_err());
        report.samples[0].references[0] = "1/4".into();
        report.samples[0].cells[1].muted = Some(true);
        assert!(run(&report).is_err());
        report.samples[0].cells[1].muted = Some(false);
        report.samples[0].cells[1].value = Some("15%".into());
        assert!(run(&report).is_err());
        report.samples[0].cells[1].value = Some("Low".into());
        report.samples.pop();
        assert!(run(&report).is_err());
    }

    #[test]
    fn arbitrary_text_cannot_attest_units_or_offline_readings() {
        for invalid in ["ok", "76% charging", "3/4", "72%%", "unknown", "72% 45%"] {
            assert!(!check_level(&json!({}), "72%", invalid));
        }
        let bars = json!({"scale":"bars","min":0,"max":4});
        assert!(!check_level(&bars, "2/4", "50%"));
        assert!(!check_level(&bars, "2/4", "ok"));
        let states = json!({"scale":"state","states":[{"label":"low"}]});
        assert!(!check_level(&states, "Low", "high"));
        assert!(check_level(&states, "Low", "low"));
    }

    #[test]
    fn stage_a_query_and_bind_review_to_each_observation() {
        let mut p: Value =
            serde_json::from_str(include_str!("../docs/custom-device.example.json")).unwrap();
        p["source"]["query"] = json!({"type":"output","bytes":[8,9,1,2]});
        let candidate = command("trialProfile", json!({"json":p.to_string()})).unwrap();
        let sample = |v: &str, c: bool| json!({"reference":v,"release":258,"verdict":"match","cells":[{"online":true,"value":v,"charging":c}]});
        let r:Report=serde_json::from_value(json!({"trial":1,"issue":3,"version":"dev","device":"1234:ABCD","fingerprint":candidate["fingerprint"],"samples":[sample("72%",true),sample("76%",false)]})).unwrap();
        let base = batteryhub::library_files::bundled();
        let bytes = stage(3, &candidate, &r, base).unwrap();
        assert_eq!(
            validate_library(&bytes).unwrap(),
            validate_library(base).unwrap() + 1
        );
        assert_ne!(approval(&bytes, b"first"), approval(&bytes, b"changed"));
        assert_ne!(approval(&bytes, b"first"), approval(base, b"first"));
        let mut altered: Value = serde_json::from_slice(&bytes).unwrap();
        altered["rules"].as_array_mut().unwrap().last_mut().unwrap()["profile"]["name"] =
            json!("edited");
        assert!(validate_library(&encode(&altered)).is_err());
    }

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
