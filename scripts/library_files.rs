//! Source and installed layout. No directory scans on the hot path.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub const MAX_DOCUMENT: usize = 8 * 1024 * 1024;

/// Only names attached to this product, never arbitrary protocol strings or
/// a global receiver dictionary. This projection is not a device binding.
pub fn search_names(config: &serde_json::Value, name: &str, id: &str) -> Vec<String> {
    use serde_json::Value;
    fn entries(v: &Value) -> &[Value] {
        v.as_array().map_or(&[], Vec::as_slice)
    }
    // System providers are indexed just like HID rules. Prefer concrete
    // model names over brand fragments, service identifiers and exclusions.
    fn audio_names(f: &Value, push: &mut impl FnMut(&Value)) {
        let src = &f["system"];
        let audio = &src["audio"];
        let codec = audio["codec"].as_str().unwrap_or("");
        let allow = |s: &str| {
            s.len() <= 192
                && s.contains(audio["mustContain"].as_str().unwrap_or(""))
                && !entries(&audio["excludeNames"])
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|n| s.contains(n))
        };
        match (src["transport"].as_str(), codec) {
            (Some("rfcomm"), "bhpBattery" | "gaiaBattery") => {
                if let Some(ids) = audio["modelIds"].as_object() {
                    for s in ids.keys().filter(|s| allow(s)) {
                        push(&Value::String(s.to_owned()));
                    }
                }
            }
            (Some("gatt"), "addressedGatt") | (Some("rfcomm"), _)
                if audio["exact"] == true || codec == "addressedGatt" =>
            {
                for v in entries(&src["names"]) {
                    if v.as_str().is_some_and(allow) {
                        push(v)
                    }
                }
            }
            (Some("rfcomm"), "scaled") if audio["prefixMatch"] != true => {
                let names = entries(&src["names"]);
                let Some(brand) = f["name"].as_str().filter(|b| {
                    !b.is_empty()
                        && b.len() <= 64
                        && names
                            .iter()
                            .filter_map(Value::as_str)
                            .any(|n| n.eq_ignore_ascii_case(b))
                }) else {
                    return;
                };
                for s in names.iter().filter_map(Value::as_str) {
                    if allow(s)
                        && s.bytes().any(|c| c.is_ascii_digit())
                        && s.bytes().any(|c| c.is_ascii_alphabetic())
                        && !s.to_ascii_lowercase().contains(&brand.to_ascii_lowercase())
                    {
                        push(&Value::String(format!("{brand} {s}")));
                    }
                }
            }
            _ => {}
        }
    }
    let mut names = Vec::<String>::new();
    let mut push = |v: &Value| {
        if let Some(s) = v.as_str().map(str::trim)
            && !s.is_empty()
            && s.len() <= 192
            && !s.chars().any(char::is_control)
            && !s.eq_ignore_ascii_case(name)
            && names.len() < 64
            && !names.iter().any(|old| old.eq_ignore_ascii_case(s))
        {
            names.push(s.to_string());
        }
    };
    let pid = id
        .split_once(':')
        .and_then(|(_, pid)| u16::from_str_radix(pid, 16).ok())
        .map(u64::from);
    let own = |model: &Value| model[0].as_u64().is_some_and(|n| Some(n) == pid);
    for f in entries(&config["flows"]) {
        push(&f["name"]);
        if f["system"]["audio"].is_object() {
            audio_names(f, &mut push);
        } else if f["system"]["transport"] == "gatt" {
            for name in entries(&f["system"]["names"]) {
                push(name);
            }
        }
        push(&f["requireName"]);
        push(&f["nameIf"][1]);
        for pair in entries(&f["aliases"]) {
            push(&pair[1]);
            push(&pair[0]);
        }
        for model in entries(&f["models"])
            .iter()
            .chain(entries(&f["directory"]["entries"]))
        {
            push(&model[2]);
        }
        for models in [
            &f["signature"]["names"],
            &f["slotTable"]["models"],
            &f["identityNames"],
        ] {
            for model in entries(models) {
                push(&model[1]);
            }
        }
        // A negotiated receiver can identify another PID. A fixed cable
        // cannot, even though it carries the same fallback dictionary.
        for model in entries(&f["models16"]) {
            if !f["identify"].is_null() || own(model) {
                push(&model[1]);
            }
        }
        for model in entries(&f["bus"]["models"]) {
            if own(model) || model[0].as_u64() == Some(0) {
                push(&model[1]);
            }
        }
    }
    let radio = &config["radio"];
    // Some protocols repeat the entire vendor table on each row.
    // Only take the name at this PID. Never promote a sibling to a direct hit.
    if let Some((_, pid)) = id.split_once(':') {
        push(&radio["names"][pid]);
        for endpoint in entries(&config["endpoints"]) {
            for model in entries(&endpoint["names"]) {
                if own(model) {
                    push(&model[1]);
                }
            }
        }
    }
    for x in entries(&radio["channels"])
        .iter()
        .chain(entries(&config["wireless"]["routes"]))
        .chain(entries(&config["wireless"]["slots"]["parts"]))
        .chain(entries(&config["endpoints"]))
    {
        push(&x["name"]);
        push(&x["brand"]);
    }
    names
}

// Cargo can put both OUT_DIR and test executables under build/<crate>/<hash>/out.
// Older toolchains use build/<crate>-<hash>/out.
pub fn cargo_profile(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|p| p.ends_with("build"))?.parent()
}

pub fn behavior_hash(mut row: serde_json::Value) -> String {
    if let Some(obj) = row.as_object_mut() {
        obj.remove("compat");
        obj.remove("name");
    }
    digest(row.to_string().as_bytes())
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn paths(root: &Path) -> io::Result<Vec<String>> {
    let mut paths = vec!["metadata.json".to_owned()];
    {
        let kind = "rules";
        let mut files = Vec::new();
        for entry in fs::read_dir(root.join(kind))? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            if !name.ends_with(".json") {
                continue;
            }
            if !entry.file_type()?.is_file()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            files.push(format!("{kind}/{name}"));
        }
        files.sort();
        paths.extend(files);
    }
    Ok(paths)
}
// Signed downloads store trimmed JSON. Bundled files may have CRLF and
// indentation. Hash the exact same canonical bytes in both layouts.
pub fn read_part(path: &Path) -> io::Result<String> {
    use io::Read;
    const LIMIT: u64 = 128 * 1024;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = String::with_capacity(meta.len() as usize);
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut data)?;
    if data.len() > LIMIT as usize {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut normalized = String::with_capacity(data.len());
    for line in data.trim().lines() {
        if !normalized.is_empty() {
            normalized.push('\n');
        }
        normalized.push_str(line.trim());
    }
    Ok(normalized)
}
pub fn assemble(root: &Path, paths: &[String]) -> io::Result<Vec<u8>> {
    if paths.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Limit aggregate allocation while the parallel workers are reading an
    // installed directory. A corrupt cache must not bypass the document budget.
    use std::sync::atomic::{AtomicUsize, Ordering};
    let remaining = AtomicUsize::new(MAX_DOCUMENT);
    let read = |name: &String| -> io::Result<String> {
        let doc = read_part(&root.join(name))?;
        let mut available = remaining.load(Ordering::Relaxed);
        loop {
            let next = available
                .checked_sub(doc.len())
                .ok_or(io::ErrorKind::InvalidData)?;
            match remaining.compare_exchange_weak(
                available,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(current) => available = current,
            }
        }
        Ok(doc)
    };
    let chunk = paths.len().div_ceil(6).max(1);
    let docs = std::thread::scope(|scope| {
        let mut jobs = vec![];
        for part in paths.chunks(chunk) {
            jobs.push(scope.spawn(move || part.iter().map(read).collect::<io::Result<Vec<_>>>()));
        }
        let mut result = Vec::new();
        for job in jobs {
            result.extend(job.join().unwrap()?);
        }
        Ok::<_, io::Error>(result)
    })?;
    let header = docs[0]
        .strip_suffix('}')
        .ok_or(io::ErrorKind::InvalidData)?;
    let rules = &docs[1..];
    let prefix = ",\"rules\":[";
    let suffix = "]}\n";
    let capacity = header.len()
        + prefix.len()
        + suffix.len()
        + rules.len().saturating_sub(1)
        + rules.iter().map(String::len).sum::<usize>();
    if capacity > MAX_DOCUMENT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut result = String::with_capacity(capacity);
    result.push_str(header);
    result.push_str(prefix);
    for (i, rule) in rules.iter().enumerate() {
        if i > 0 {
            result.push(',');
        }
        result.push_str(rule);
    }
    result.push_str(suffix);
    Ok(result.into_bytes())
}
