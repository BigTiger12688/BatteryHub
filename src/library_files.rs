//! The executable embeds a filename index and digest, not a second device library.
//! A signed-update payload and the first-run cache use exactly the same encoding.
#[path = "../scripts/library_files.rs"]
mod files;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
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
fn load(dir: &Path, cache: &Path) -> io::Result<Vec<u8>> {
    let valid = |bytes: &[u8]| files::digest(bytes) == HASH;
    if cache.metadata().is_ok_and(|m| m.len() <= 8 * 1024 * 1024)
        && let Ok(bytes) = fs::read(cache)
        && valid(&bytes)
    {
        return Ok(bytes);
    }
    let paths = INDEX.lines().map(str::to_owned).collect::<Vec<_>>();
    let bytes = files::assemble(dir, &paths)?;
    if !valid(&bytes) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Read-only CLI tools and tests must never create a user's application profile.
    // The monitor creates it when it saves its own settings.
    if cache.parent().is_some_and(Path::is_dir) {
        use std::io::Write;
        let stage = cache.with_extension(format!("{}.tmp", std::process::id()));
        if let Ok(mut f) = fs::File::create_new(&stage) {
            let ok = f.write_all(&bytes).is_ok();
            drop(f);
            if !ok || fs::rename(&stage, cache).is_err() {
                let _ = fs::remove_file(&stage);
            }
        }
    }
    Ok(bytes)
}
pub fn verify() -> io::Result<()> {
    if BUNDLED.get().is_none() {
        let cache = crate::monitor::data_dir().join("device-library.bin");
        let bytes = load(&root()?, &cache)?;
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
fn installed_files_and_warm_cache_match_the_binary_index() {
    let dir = root().unwrap();
    let cache = std::env::temp_dir().join(format!("batteryhub-index-{}.bin", std::process::id()));
    let _ = fs::remove_file(&cache);
    let start = std::time::Instant::now();
    let one = load(&dir, &cache).unwrap();
    let cold = start.elapsed();
    let missing = cache.with_extension("absent");
    assert_eq!(load(&dir, &missing.join("cache.bin")).unwrap(), one);
    assert!(!missing.exists());
    let start = std::time::Instant::now();
    assert_eq!(
        load(&dir.join("deliberately-unavailable"), &cache).unwrap(),
        one
    );
    eprintln!(
        "{} files | cold {:?} | cache {:?}",
        INDEX.lines().count(),
        cold,
        start.elapsed()
    );
    fs::write(&cache, b"invalid").unwrap();
    assert_eq!(load(&dir, &cache).unwrap(), one);
    fs::remove_file(&cache).unwrap();
}
