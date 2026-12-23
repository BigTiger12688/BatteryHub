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
