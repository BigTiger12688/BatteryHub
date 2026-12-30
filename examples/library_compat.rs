//! Offline device-library preflight. Build in the *receiving* application
//! checkout, pass the candidate data directory as the argument. Keep this
//! example self-contained so it can also run against older client sources.
//! No device enumeration, profile import, network, signing or activation.
use batteryhub::{hid::custom::validate_library, library_files};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, env, path::Path, process::ExitCode};

type Entries<'a> = BTreeMap<String, &'a RawValue>;
type Check = Result<(), String>;

struct Catalog<'a> {
    bytes: &'a [u8],
    version: u32,
    rules: Entries<'a>,
    has_models: bool,
    metadata: Entries<'a>,
}

impl<'a> Catalog<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Identity {
            product: Option<String>,
            id: Option<String>,
        }
        #[derive(Deserialize)]
        struct Document<'d> {
            version: u32,
            #[serde(borrow)]
            rules: Vec<&'d RawValue>,
        }
        let Document {
            version,
            rules: rows,
        } = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let mut metadata: Entries<'a> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        metadata.remove("rules");
        let mut rules = Entries::new();
        let mut has_models = false;
        for row in rows {
            let entry: Identity = serde_json::from_str(row.get()).map_err(|e| e.to_string())?;
            has_models |= entry.product.is_some();
            let id = entry.product.or(entry.id).ok_or("missing rule ID")?;
            if rules.insert(id.clone(), row).is_some() {
                return Err(format!("duplicate rule ID {id}"));
            }
        }
        Ok(Self {
            bytes,
            version,
            rules,
            has_models,
            metadata,
        })
    }

    fn describe(&self) -> Value {
        json!({"version":self.version, "rules":self.rules.len(),
            "sha256":format!("{:x}",Sha256::digest(self.bytes))})
    }

    // validate_library also supports partial profile documents. A full
    // signed update must carry the native model bindings as well.
    fn validate(&self) -> Check {
        let count = validate_library(self.bytes)?;
        if !self.has_models || count != self.rules.len() {
            return Err("incomplete device library".into());
        }
        Ok(())
    }

    // Keep the payloads as raw JSON. Re-encoding protocol fields could
    // change a trial fingerprint or round numbers on older clients.
    fn with_changes(&self, next: &Self, ids: &[&str]) -> Check {
        let mut entries = self
            .rules
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect::<BTreeMap<_, _>>();
        for &id in ids {
            if let Some(&rule) = next.rules.get(id) {
                entries.insert(id, rule);
            } else {
                entries.remove(id);
            }
        }
        let mut doc = serde_json::to_vec(&next.metadata).map_err(|e| e.to_string())?;
        doc.pop();
        doc.extend_from_slice(b",\"rules\":[");
        for (i, row) in entries.values().enumerate() {
            if i > 0 {
                doc.push(b',');
            }
            doc.extend_from_slice(row.get().as_bytes());
        }
        doc.extend_from_slice(b"]}\n");
        Catalog::read(&doc)?.validate()
    }
}

// A rejection can depend on a combination of rules. Only report a
// standalone blocker after reproducing it alone. Always recheck the
// survivors together, and never silently strip them from a real update.
fn explain(changes: &[&str], mut verify: impl FnMut(&[&str]) -> Check) -> Value {
    if let Err(reason) = verify(&[]) {
        return json!({"metadataOrBaselineError":reason});
    }
    let mut blockers = BTreeMap::new();
    let mut pending = vec![changes];
    while let Some(ids) = pending.pop() {
        if ids.is_empty() {
            continue;
        }
        if let Err(error) = verify(ids) {
            if let [id] = ids {
                blockers.insert(*id, error);
            } else {
                let (a, b) = ids.split_at(ids.len() / 2);
                pending.extend([b, a]);
            }
        }
    }
    let rest = changes
        .iter()
        .copied()
        .filter(|id| !blockers.contains_key(id))
        .collect::<Vec<_>>();
    let error = verify(&rest).err();
    json!({"rejectedAlone":blockers,"remainingChanges":rest.len(),
        "remainingTogether":error.is_none(), "combinationError":error})
}

fn same_rule(a: &RawValue, b: &RawValue) -> bool {
    // The digest still covers every byte. Ignore whitespace and object-key
    // order only in the list of changes, and keep array order significant.
    a.get() == b.get()
        || matches!(
            (serde_json::from_str::<Value>(a.get()), serde_json::from_str::<Value>(b.get())),
            (Ok(a),Ok(b)) if a == b
        )
}

fn compare(base: &Catalog<'_>, next: &Catalog<'_>, diagnose: bool) -> (Value, bool) {
    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut removed = Vec::new();
    for (id, row) in &next.rules {
        match base.rules.get(id) {
            None => added.push(id.as_str()),
            Some(old) if !same_rule(old, row) => modified.push(id.as_str()),
            _ => {}
        }
    }
    for id in base.rules.keys() {
        if !next.rules.contains_key(id) {
            removed.push(id.as_str());
        }
    }
    let validation = next.validate();
    let mut report = json!({
        "client": env!("CARGO_PKG_VERSION"),
        "bundled":base.describe(),
        "candidate":next.describe(),
        "added":added, "modified":modified, "removed":removed,
        "rulesCompatible":validation.is_ok(),
        "versionIncreased":next.version>base.version,
        "validationError":validation.as_ref().err(),
    });
    if diagnose && validation.is_err() {
        let changes: Vec<_> = added.into_iter().chain(modified).chain(removed).collect();
        let mut probes = 0;
        report["diagnosis"] = explain(&changes, |batch| {
            probes += 1;
            if probes % 25 == 0 {
                eprintln!("Checked {probes} in-memory combinations");
            }
            base.with_changes(next, batch)
        });
    }
    (report, validation.is_ok())
}

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let usage = "library_compat CANDIDATE_DIRECTORY [--explain] [--require-newer]";
    let (dir, flags) = args.split_first().ok_or(usage)?;
    let mut diagnose = false;
    let mut require_newer = false;
    for flag in flags {
        if flag == "--explain" && !diagnose {
            diagnose = true;
        } else if flag == "--require-newer" && !require_newer {
            require_newer = true;
        } else {
            return Err(usage.into());
        }
    }
    library_files::verify()?;
    let base = Catalog::read(library_files::bundled())?;
    base.validate()?;
    let bytes = library_files::source(Path::new(dir))?;
    let next = Catalog::read(&bytes)?;
    let (report, compatible) = compare(&base, &next, diagnose);
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(if !compatible {
        ExitCode::from(2)
    } else if require_newer && next.version <= base.version {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_and_duplicate_rule_ids_never_disappear_from_a_diff() {
        for doc in [
            r#"{"version":1,"rules":[{}]}"#,
            r#"{"version":1,"rules":[{"id":"a"},{"product":"a"}]}"#,
            r#"{"version":1,"rules":[],"rules":[]}"#,
        ] {
            assert!(Catalog::read(doc.as_bytes()).is_err(), "{doc}");
        }
    }

    #[test]
    fn whole_update_is_checked_and_identical_versions_are_reported() {
        let bytes = library_files::bundled();
        let bundled = Catalog::read(bytes).unwrap();
        let (report, valid) = compare(&bundled, &bundled, true);
        assert!(valid, "{report}");
        assert_eq!(report["versionIncreased"], false);
        assert_eq!(report["added"], json!([]));
        assert!(report.get("diagnosis").is_none());
        assert!(bundled.with_changes(&bundled, &[]).is_ok());
        let partial = Catalog::read(br#"{"version":2,"schema":1,"rules":[]}"#).unwrap();
        assert!(partial.validate().is_err());
    }

    #[test]
    fn formatting_does_not_hide_a_change_in_command_order() {
        let value = |s: &str| RawValue::from_string(s.to_string()).unwrap();
        let first = value(r#"{"id":"r","steps":[1,2]}"#);
        assert!(same_rule(&first, &value(r#"{"steps":[1, 2], "id":"r"}"#)));
        assert!(!same_rule(&first, &value(r#"{"steps":[2, 1], "id":"r"}"#)));
    }

    #[test]
    fn describes_a_versioned_single_rule_rename_without_switching_catalogs() {
        let bytes = library_files::bundled();
        let bundled = Catalog::read(bytes).unwrap();
        let mut doc: Value = serde_json::from_slice(bytes).unwrap();
        doc["version"] = json!(bundled.version + 1);
        let row = doc["rules"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["adapter"] == "Receiver")
            .unwrap();
        let id = row["id"].clone();
        row["name"] = json!("Test receiver");
        let edited = serde_json::to_vec(&doc).unwrap();
        let next = Catalog::read(&edited).unwrap();
        let (report, compatible) = compare(&bundled, &next, false);
        assert!(compatible, "{}", report["validationError"]);
        assert_eq!(report["versionIncreased"], true);
        assert_eq!(report["added"], json!([]));
        assert_eq!(report["removed"], json!([]));
        assert_eq!(report["modified"], json!([id]));
        assert_eq!(library_files::bundled(), bytes);
    }

    #[test]
    fn metadata_errors_are_not_attributed_to_individual_devices() {
        let r = explain(&["a", "b"], |_| Err("metadata".into()));
        assert_eq!(r, json!({"metadataOrBaselineError":"metadata"}));
    }

    #[test]
    fn stand_alone_rejection_and_interactions_are_distinct() {
        let r = explain(&["a", "b", "c", "d"], |group| {
            if group.contains(&"b") {
                return Err("b".into());
            }
            if group.contains(&"a") && group.contains(&"d") {
                return Err("a+d".into());
            }
            Ok(())
        });
        assert_eq!(r["rejectedAlone"], json!({"b":"b"}));
        assert_eq!(r["remainingChanges"], 3);
        assert_eq!(r["remainingTogether"], false);
        assert_eq!(r["combinationError"], "a+d");
        let r = explain(&["a", "b", "c", "d"], |g| {
            if g.contains(&"c") {
                Err("c".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(r["remainingTogether"], true);
        assert_eq!(r["rejectedAlone"], json!({"c":"c"}));
    }
}
