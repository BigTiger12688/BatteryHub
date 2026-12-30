//! Bundled independent files with trusted routing headers and per-file digests.
//! Full assembly is reserved for explicit audits, recovery and migration.
#[path = "../scripts/library_files.rs"]
pub(crate) mod files;
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
const INDEX: &str = include_str!(concat!(env!("OUT_DIR"), "/library.index"));
const HASHES: &str = include_str!(concat!(env!("OUT_DIR"), "/library.hashes"));

// Use the same Windows names during admission and on-disk activation.
pub(crate) fn rule_filename(id: &str) -> Result<String, String> {
    let stem = id.replace(':', "-").replace('*', "any");
    let first = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if stem.len() > 80
        || first.is_empty()
        || stem.ends_with('.')
        || !stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && first.as_bytes()[3].is_ascii_digit())
    {
        return Err("设备库规则文件名无效".into());
    }
    Ok(format!("{stem}.json"))
}

fn verified_part(dir: &Path, name: &str, hash: &str) -> io::Result<String> {
    let data = files::read_part(&dir.join(name))?;
    if files::digest(data.as_bytes()) != hash {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}
const HASH: &str = env!("BATTERYHUB_CATALOG_HASH");
static BUNDLED: OnceLock<Vec<u8>> = OnceLock::new();

fn root() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or(io::ErrorKind::NotFound)?;
    let dir = if dir.ends_with("out")
        && let Some(profile) = files::cargo_profile(dir)
    {
        profile
    } else if matches!(
        dir.parent()
            .and_then(Path::file_name)
            .and_then(|v| v.to_str()),
        Some("debug" | "release")
    ) && matches!(
        dir.file_name().and_then(|v| v.to_str()),
        Some("deps" | "examples")
    ) {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    Ok(dir.join("device-library"))
}
fn load(dir: &Path) -> io::Result<Vec<u8>> {
    let paths = INDEX.lines().map(str::to_owned).collect::<Vec<_>>();
    let bytes = files::assemble(dir, &paths)?;
    if files::digest(&bytes) != HASH {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}
// Offset 0 is metadata. Every rule offset is chosen by the trusted build
// index, never by user input or a filename from a portable profile.
static PARTS: std::sync::LazyLock<Vec<(&str, &str)>> =
    std::sync::LazyLock::new(|| INDEX.lines().zip(HASHES.lines()).collect());
fn read_from(
    primary: &Path,
    offset: usize,
    recovery: impl FnOnce() -> PathBuf,
) -> io::Result<String> {
    let &(name, hash) = PARTS.get(offset).ok_or(io::ErrorKind::InvalidInput)?;
    verified_part(primary, name, hash)
        .or_else(|e| verified_part(&recovery(), name, hash).map_err(|_| e))
}
pub(crate) fn behavior() -> &'static std::collections::BTreeMap<String, String> {
    static MAP: std::sync::LazyLock<std::collections::BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_slice(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/library.behavior"
            )))
            .expect("build index")
        });
    &MAP
}
pub(crate) fn original(id: &str) -> Result<Option<String>, String> {
    let path = format!("rules/{}", rule_filename(id)?);
    PARTS
        .binary_search_by_key(&path.as_str(), |p| p.0)
        .ok()
        .map(|i| part(i).map_err(|e| e.to_string()))
        .transpose()
}
pub(crate) fn part(offset: usize) -> io::Result<String> {
    read_from(&root()?, offset, || recovery_root().join(HASH))
}
/// Check the catalog identity without opening unrelated product files.
pub fn verify_startup() -> io::Result<()> {
    crate::hid::custom::prepare_index().map_err(io::Error::other)
}
pub(crate) fn identity() -> (u32, usize, usize, &'static str) {
    let version = env!("BATTERYHUB_CATALOG_VERSION").parse().unwrap();
    #[cfg(test)]
    let version = BUNDLED
        .get()
        .and_then(|v| serde_json::from_slice::<serde_json::Value>(v).ok())
        .and_then(|d| d["version"].as_u64())
        .map_or(version, |v| v as u32);
    (
        version,
        PARTS.len() - 1,
        env!("BATTERYHUB_CATALOG_LENGTH").parse().unwrap(),
        HASH,
    )
}
pub(crate) fn is_bundle(bytes: &[u8]) -> bool {
    let (_, _, size, hash) = identity();
    bytes.len() == size && files::digest(bytes) == hash
}
fn indexed_document(
    metadata: String,
    mut rule: impl FnMut(usize) -> io::Result<std::borrow::Cow<'static, str>>,
) -> io::Result<Vec<u8>> {
    let mut doc = metadata
        .strip_suffix('}')
        .ok_or(io::ErrorKind::InvalidData)?
        .to_string();
    doc.push_str(",\"rules\":[");
    for offset in 1..PARTS.len() {
        if offset > 1 {
            doc.push(',');
        }
        doc.push_str(&rule(offset)?);
    }
    doc.push_str("]}\n");
    Ok(doc.into_bytes())
}
// Temporary input to the typed index. Do not retain both representations.
pub(crate) fn routing() -> io::Result<Vec<u8>> {
    let rows: Vec<&serde_json::value::RawValue> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/library.routes")))?;
    if rows.len() + 1 != PARTS.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    indexed_document(part(0)?, |offset| {
        let r = rows[offset - 1];
        if r.get() == "null" {
            part(offset).map(Into::into)
        } else {
            Ok(r.get().into())
        }
    })
}
fn recovery_root() -> PathBuf {
    crate::monitor::data_dir().join("updates/device-library/bundled")
}

fn read_verified(primary: &Path, recovery: &Path) -> io::Result<Vec<u8>> {
    // A different member can be missing from each directory. Recover using
    // the same per-file checks as a lazy lookup, then verify the whole image.
    load(primary).or_else(|e| {
        let backup = recovery.join(HASH);
        if !backup.is_dir() {
            return Err(e);
        }
        if let Ok(bytes) = load(&backup) {
            return Ok(bytes);
        }
        let read = |offset| read_from(&backup, offset, || primary.to_path_buf());
        let bytes = indexed_document(read(0)?, |offset| read(offset).map(Into::into))?;
        if !is_bundle(&bytes) {
            return Err(e);
        }
        Ok(bytes)
    })
}

// Only the desktop schedules this work, off the UI and polling threads.
// The recovery image is also split into independent files and checked
// against the binary's digest before every use. Never write to Program Files.
pub fn prepare_recovery() -> Result<(), String> {
    let dir = recovery_root();
    // Recovery is published atomically. Validate members as they are
    // requested, not by reading a second complete library on every launch.
    if verified_part(&dir.join(HASH), PARTS[0].0, PARTS[0].1).is_ok() {
        return Ok(());
    }
    let bytes = load(&root().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    crate::update::library::save_bootstrap(&dir, HASH, &bytes)
}

pub fn repair() -> Result<(), String> {
    if verify().is_ok() {
        return Ok(());
    }
    let bytes = crate::update::library::fetch_bootstrap(HASH)?;
    crate::update::library::save_bootstrap(&recovery_root(), HASH, &bytes)?;
    verify().map_err(|e| e.to_string())
}

pub fn verify() -> io::Result<()> {
    static READER: Mutex<()> = Mutex::new(());
    if BUNDLED.get().is_some() {
        return Ok(());
    }
    let _guard = READER.lock().unwrap_or_else(|e| e.into_inner());
    if BUNDLED.get().is_none() {
        let bytes = read_verified(&root()?, &recovery_root())?;
        let _ = BUNDLED.set(bytes);
    }
    Ok(())
}
pub fn bundled() -> &'static [u8] {
    verify().expect("BatteryHub device-library: missing or modified files");
    BUNDLED.get().unwrap()
}
pub fn source(root: &Path) -> io::Result<Vec<u8>> {
    files::assemble(root, &files::paths(root)?)
}

#[test]
fn split_damage_recovers_only_when_each_indexed_member_has_an_exact_copy() {
    let dir = std::env::temp_dir().join(format!("batteryhub-mixed-{}", getrandom::u64().unwrap()));
    let primary = dir.join("primary");
    let backup = dir.join(HASH);
    let bytes = bundled();
    crate::update::library::save_bootstrap(&dir, HASH, bytes).unwrap();
    std::fs::create_dir_all(primary.join("rules")).unwrap();
    let name = PARTS[1].0;
    std::fs::rename(backup.join(name), primary.join(name)).unwrap();
    // Both source directories fail alone. The wrong sibling in the primary
    // must not displace the valid copy from the exact-build backup.
    std::fs::write(primary.join(PARTS[2].0), part(1).unwrap()).unwrap();
    assert!(load(&primary).is_err() && load(&backup).is_err());
    assert_eq!(read_verified(&primary, &dir).unwrap(), bytes);
    std::fs::write(backup.join(name), part(2).unwrap()).unwrap();
    assert_eq!(read_verified(&primary, &dir).unwrap(), bytes);
    std::fs::write(primary.join(name), b"{}").unwrap();
    assert!(read_verified(&primary, &dir).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_rule_recovers_only_from_exact_build() {
    let dir =
        std::env::temp_dir().join(format!("batteryhub-recovery-{}", getrandom::u64().unwrap()));
    let primary = dir.join("absent");
    let bytes = bundled();
    crate::update::library::save_bootstrap(&dir, HASH, bytes).unwrap();
    assert_eq!(read_verified(&primary, &dir).unwrap(), bytes);
    let path = dir.join(HASH).join(INDEX.lines().nth(1).unwrap());
    std::fs::write(&path, b"{}").unwrap();
    assert!(read_verified(&primary, &dir).is_err());
    assert!(crate::update::library::save_bootstrap(&dir, HASH, b"{}").is_err());
    crate::update::library::save_bootstrap(&dir, HASH, bytes).unwrap();
    assert_eq!(read_verified(&primary, &dir).unwrap(), bytes);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Uses signed public device library and isolated app data"]
fn live_bootstrap_repair() {
    let bytes = crate::update::library::fetch_bootstrap(HASH).unwrap();
    assert_eq!(bytes, bundled());
}

#[test]
fn cargo_layouts_share_the_profile_resource_directory() {
    for dir in [
        "target/debug/build/batteryhub-a/out",
        "target/debug/build/batteryhub/a/out",
    ] {
        assert_eq!(
            files::cargo_profile(Path::new(dir)),
            Some(Path::new("target/debug"))
        );
    }
}

#[test]
fn installed_files_and_memory_image_match_the_binary_index() {
    let start = std::time::Instant::now();
    let one = load(&root().unwrap()).unwrap();
    let cold = start.elapsed();
    assert_eq!(bundled(), one);
    let start = std::time::Instant::now();
    assert!(std::ptr::eq(bundled(), bundled()));
    eprintln!(
        "{} files | cold {:?} | memory {:?}",
        INDEX.lines().count(),
        cold,
        start.elapsed()
    );
}

/// Run the real updater in two isolated processes. Only the bundled version
/// number is lowered in this fixture. Network bytes and keys are never mocked.
#[test]
#[ignore = "uses the public signed feed and temporary app data"]
fn published_upgrade_and_restart() {
    use crate::update::library;
    use std::{
        fs,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };
    const PHASE: &str = "BATTERYHUB_TEST_UPGRADE_ROOT";
    if let Some(path) = std::env::var_os(PHASE) {
        let dir = PathBuf::from(path);
        assert_eq!(crate::monitor::data_dir(), dir.join("BatteryHub-Rust"));
        assert!(dir.starts_with(std::env::temp_dir()) && dir.join("fixture").is_file());
        let base = String::from_utf8(load(&root().unwrap()).unwrap()).unwrap();
        let v = serde_json::from_str::<serde_json::Value>(&base).unwrap()["version"]
            .as_u64()
            .unwrap();
        assert!(v > 1);
        let previous = base.replacen(
            &format!("\"version\": {v}"),
            &format!("\"version\": {}", v - 1),
            1,
        );
        assert_ne!(base, previous);
        assert!(BUNDLED.set(previous.into_bytes()).is_ok());
        assert_eq!(u64::from(library::status().version), v - 1);
        if dir.join("restart").exists() {
            let restored = library::load().unwrap();
            assert!(u64::from(restored.version) >= v);
            assert_eq!(restored.version, library::status().version);
            println!(
                "Offline restart loaded {} rules from signed library {}",
                restored.count, restored.version
            );
        } else {
            let available = library::check().unwrap();
            assert!(available.updated && u64::from(available.version) >= v);
            let installed = library::refresh().unwrap();
            assert_eq!(available.version, installed.version);
            assert!(installed.updated);
            assert_eq!(library::status().version, installed.version);
            assert!(!library::refresh().unwrap().updated);
            println!(
                "Updated isolated fixture {} -> {}, repeat check unchanged",
                v - 1,
                installed.version
            );
        }
        return;
    }
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-upgrade-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("fixture"), []).unwrap();
    for restart in [false, true] {
        if restart {
            fs::write(dir.join("restart"), []).unwrap()
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "library_files::published_upgrade_and_restart",
                "--nocapture",
            ])
            .env(PHASE, &dir)
            .env("LOCALAPPDATA", &dir)
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        println!("{out}");
        assert!(
            child.status.success() && out.contains("1 passed"),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn independent_parts_match_signed_bytes_and_reject_changes() {
    let root = root().unwrap();
    assert_eq!(INDEX.lines().count(), HASHES.lines().count());
    for (name, hash) in INDEX.lines().zip(HASHES.lines()) {
        verified_part(&root, name, hash).unwrap();
    }
    let temp = std::env::temp_dir().join(format!("batteryhub-part-{}", getrandom::u64().unwrap()));
    std::fs::create_dir(&temp).unwrap();
    let file = temp.join("sample");
    let hash = files::digest(b"{\n\"key\": \"a  b\"\n}");
    for text in [
        "{\r\n  \"key\": \"a  b\"\r\n}\r\n",
        "{\n\"key\": \"a  b\"\n}",
    ] {
        std::fs::write(&file, text).unwrap();
        verified_part(&temp, "sample", &hash).unwrap();
    }
    std::fs::write(&file, b"{}").unwrap();
    assert!(verified_part(&temp, "sample", &hash).is_err());
    std::fs::write(&file, vec![b' '; 128 * 1024 + 1]).unwrap();
    assert!(files::read_part(&file).is_err());
    assert!(files::assemble(&temp, &[]).is_err());
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn routing_projection_preserves_order_and_never_embeds_request_bodies() {
    use serde_json::Value;
    let rows: Vec<Value> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/library.routes"))).unwrap();
    assert_eq!(rows.len() + 1, PARTS.len());
    let mut eager = 0;
    for (i, row) in rows.iter().enumerate() {
        if row.is_null() {
            eager += 1;
            continue;
        }
        let head = &row[0];
        let id = head["id"].as_str().or(head["product"].as_str()).unwrap();
        assert_eq!(
            PARTS[i + 1].0,
            format!("rules/{}.json", id.replace(':', "-").replace('*', "any"))
        );
        assert!(head.get("templates").is_none() && head["config"].get("flows").is_none());
        assert!(row[2].as_object().unwrap().values().all(Value::is_string));
    }
    eprintln!("{} rules, {eager} discovery dependencies", rows.len());
    assert!(eager < rows.len() / 10);
}
#[test]
fn one_lookup_needs_no_siblings_and_recovers_only_the_expected_content() {
    let tmp = std::env::temp_dir().join(format!("batteryhub-one-{}", getrandom::u64().unwrap()));
    let primary = tmp.join("original");
    let backup = tmp.join("backup");
    for base in [&primary, &backup] {
        std::fs::create_dir_all(base.join("rules")).unwrap();
    }
    let name = PARTS[1].0;
    let value = part(1).unwrap();
    std::fs::write(primary.join(name), &value).unwrap();
    assert_eq!(read_from(&primary, 1, || panic!()).unwrap(), value);
    std::fs::write(primary.join(name), part(2).unwrap()).unwrap();
    assert!(read_from(&primary, 1, || backup.clone()).is_err());
    std::fs::write(backup.join(name), &value).unwrap();
    assert_eq!(read_from(&primary, 1, || backup.clone()).unwrap(), value);
    assert!(part(usize::MAX).is_err());
    std::fs::remove_dir_all(tmp).unwrap();
}
