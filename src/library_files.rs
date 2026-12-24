//! The executable embeds a filename index and digest, not a second device library.
//! Read the rule files once per process. Only the in-memory image is shared.
#[path = "../scripts/library_files.rs"]
pub(crate) mod files;
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
const INDEX: &str = include_str!(concat!(env!("OUT_DIR"), "/library.index"));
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
pub fn verify() -> io::Result<()> {
    static READER: Mutex<()> = Mutex::new(());
    if BUNDLED.get().is_some() {
        return Ok(());
    }
    let _guard = READER.lock().unwrap_or_else(|e| e.into_inner());
    if BUNDLED.get().is_none() {
        let bytes = load(&root()?)?;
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
