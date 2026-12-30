#[path = "scripts/library_files.rs"]
mod files;
// Only routing metadata goes into the executable. Discovery plans must be
// available before we know which product to open, so leave those in files.
fn route(row: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let mut head = row.clone();
    if let Some(c) = head.get_mut("compat").and_then(Value::as_object_mut)
        && c.remove("previous").is_some()
    {
        c.insert("archived".into(), json!(true));
    }
    let Some(mut config) = head["config"].as_object().cloned() else {
        return Value::Null;
    };
    let plans = config.remove("flows");
    let flows = plans
        .as_ref()
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if row.get("poll").is_some()
        || !flows.is_empty()
            && (config.contains_key("radio")
                || config.contains_key("wireless")
                || flows.iter().any(|f| {
                    [
                        "system",
                        "bus",
                        "slotTable",
                        "signature",
                        "prefer",
                        "address",
                    ]
                    .iter()
                    .any(|k| f.get(k).is_some())
                }))
    {
        return Value::Null;
    }
    head["config"] = Value::Object(config);
    let mut collections = serde_json::Map::new();
    if let Some(Value::Object(templates)) = head.as_object_mut().unwrap().remove("templates") {
        for (name, wire) in templates {
            collections.insert(name, wire["collection"].clone());
        }
    }
    let id = row["product"]
        .as_str()
        .or(row["id"].as_str())
        .unwrap_or_default();
    let labels = files::search_names(&row["config"], row["name"].as_str().unwrap_or_default(), id);
    json!([head, flows.len(), collections, labels])
}
fn prepare_library() -> std::io::Result<()> {
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    println!("cargo:rerun-if-changed=device-library");
    println!("cargo:rerun-if-changed=scripts/library_files.rs");
    let root = Path::new("device-library");
    let paths = files::paths(root)?;
    let bytes = files::assemble(root, &paths)?;
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let rules = doc["rules"].as_array().unwrap();
    assert!(bytes.len() <= files::MAX_DOCUMENT);
    for (r, path) in rules
        .iter()
        .zip(paths.iter().filter(|p| p.starts_with("rules/")))
    {
        let key = r["product"].as_str().or(r["id"].as_str()).unwrap();
        assert_eq!(
            path,
            &format!("rules/{}.json", key.replace(':', "-").replace('*', "any"))
        );
    }
    println!(
        "cargo:rustc-env=BATTERYHUB_CATALOG_HASH={}",
        files::digest(&bytes)
    );
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let behavior: std::collections::BTreeMap<_, _> = rules
        .iter()
        .map(|r| {
            let id = r["product"].as_str().or(r["id"].as_str()).unwrap();
            let id = if r.get("profile").is_some() {
                format!("official-{id}")
            } else {
                id.to_string()
            };
            (id, files::behavior_hash(r.clone()))
        })
        .collect();
    fs::write(out.join("library.behavior"), serde_json::to_vec(&behavior)?)?;
    let routes = rules.iter().map(route).collect::<Vec<_>>();
    fs::write(out.join("library.routes"), serde_json::to_vec(&routes)?)?;
    println!("cargo:rustc-env=BATTERYHUB_CATALOG_LENGTH={}", bytes.len());
    println!(
        "cargo:rustc-env=BATTERYHUB_CATALOG_VERSION={}",
        doc["version"]
    );
    fs::write(out.join("library.index"), paths.join("\n"))?;
    let hashes = paths
        .iter()
        .map(|name| files::read_part(&root.join(name)).map(|part| files::digest(part.as_bytes())))
        .collect::<std::io::Result<Vec<_>>>()?;
    fs::write(out.join("library.hashes"), hashes.join("\n"))?;
    let stage = files::cargo_profile(&out)
        .expect("Cargo build directory")
        .join("device-library");
    fs::create_dir_all(stage.join("rules"))?;
    // An incremental build may still have the previous metadata filename.
    let old = stage.join("library.json");
    if old.is_file() && fs::read(&old)? == fs::read(root.join("metadata.json"))? {
        fs::remove_file(old)?;
    }
    for p in paths {
        let dest = stage.join(&p);
        let data = fs::read(root.join(p))?;
        if fs::read(&dest).ok().as_ref() != Some(&data) {
            fs::write(dest, data)?;
        }
    }
    Ok(())
}
// Keep the editable table row-oriented. In the executable, keep related
// strings close together so ZIP can reuse them within its 32 KiB window.
fn prepare_labels() -> std::io::Result<()> {
    use std::{fs, path::PathBuf};
    println!("cargo:rerun-if-changed=src/lang/labels.tsv");
    let source = fs::read_to_string("src/lang/labels.tsv")?;
    let mut lines = source.lines();
    let header = lines.next().expect("missing language header");
    let mut columns = vec![String::new(); header.split('\t').count()];
    for (row, line) in lines.enumerate() {
        let mut cells = line.split('\t');
        for column in &mut columns {
            let cell = cells
                .next()
                .unwrap_or_else(|| panic!("missing field on line {}", row + 2));
            column.push_str(cell);
            column.push('\n');
        }
        assert!(cells.next().is_none(), "extra field on line {}", row + 2);
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("labels.header"), header)?;
    let mut offsets = vec![0];
    for column in &columns {
        offsets.push(offsets.last().unwrap() + column.len());
    }
    fs::write(out.join("labels.offsets"), format!("&{offsets:?}"))?;
    fs::write(out.join("labels.columns"), columns.concat())
}

fn main() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows"),
        "BatteryHub requires Windows"
    );
    // Recompile the PE resources even when only the icon artwork changed.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    for (name, path) in [
        ("BATTERYHUB_UPDATE_PUBLIC_KEY", "keys/software.pub"),
        ("BATTERYHUB_LIBRARY_PUBLIC_KEY", "keys/library.pub"),
    ] {
        println!("cargo:rerun-if-changed={path}");
        println!("cargo:rerun-if-env-changed={name}");
        if let Some(hex) = std::env::var(name)
            .ok()
            .or_else(|| std::fs::read_to_string(path).ok())
        {
            let key = hex.trim();
            assert!(
                key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid update verifier {name}"
            );
            println!("cargo:rustc-env={name}={key}");
        }
    }
    prepare_labels().expect("invalid language table");
    prepare_library().expect("invalid device library");
    println!("cargo:rerun-if-changed=windows-app.manifest");
    let windows =
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to build Windows resources")
}
