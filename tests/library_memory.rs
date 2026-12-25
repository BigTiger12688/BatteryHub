//! cargo test --locked --test library_memory -- --ignored --nocapture
//! Requested Rust heap bytes only, excluding allocator slack and OS caches.
use batteryhub::{hid::custom::command, library_files, update::library};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

struct Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Meter = Meter;

// SAFETY: The allocator forwards layouts and pointers unmodified to System.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            PEAK.fetch_max(
                LIVE.fetch_add(layout.size(), Relaxed) + layout.size(),
                Relaxed,
            );
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[test]
#[ignore = "isolated library allocation benchmark"]
fn library_memory() {
    const CHILD: &str = "BATTERYHUB_MEMORY_TEST_DIR";
    let Some(dir) = std::env::var_os(CHILD) else {
        let dir =
            std::env::temp_dir().join(format!("batteryhub-memory-{}", getrandom::u64().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "library_memory",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, &dir)
            .env("LOCALAPPDATA", &dir)
            .status()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(status.success());
        return;
    };
    assert_eq!(std::env::var_os("LOCALAPPDATA"), Some(dir));
    let initial = LIVE.load(Relaxed);
    let mut start = Instant::now();
    let mut sample = |label: &str| {
        let live = LIVE.load(Relaxed);
        let peak = PEAK.swap(live, Relaxed);
        println!(
            "{label}: live={} KiB, phase peak={} KiB, elapsed={:?}",
            live.saturating_sub(initial) / 1024,
            peak.saturating_sub(initial) / 1024,
            start.elapsed()
        );
        start = Instant::now();
    };
    library_files::verify_startup().unwrap();
    sample("verified");
    let status = library::load().unwrap();
    sample("loaded");
    let rows = command("ruleIndex", json!({})).unwrap();
    let ids: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect();
    assert!(status.count > 0);
    assert_eq!(ids.len(), status.count);
    drop(rows);
    sample("index + ids");
    let first = json!({"rule":ids[0]});
    let expected = command("ruleFile", first.clone()).unwrap();
    sample("first export");
    for _ in 0..100 {
        assert_eq!(expected, command("ruleFile", first.clone()).unwrap());
    }
    sample("100 cached exports");
    for id in &ids {
        command("ruleFile", json!({"rule":id})).unwrap();
    }
    println!("exported {} rules", ids.len());
    drop(ids);
    sample("all exports");
}

// Run the real CLI bridge next to a sparse install. Never modify an actual
// installation, the shared Cargo staging area or the user's recovery data.
#[test]
fn sparse_install_lists_every_rule_and_reads_only_the_selected_file() {
    const CHILD: &str = "BATTERYHUB_SPARSE_TEST";
    if let Ok(id) = std::env::var(CHILD) {
        let exe = std::env::current_exe().unwrap();
        let root = exe.parent().unwrap();
        assert!(root.starts_with(std::env::temp_dir()) && root.join("isolated").exists());
        let dependency = root
            .join("device-library")
            .join(std::fs::read_to_string(root.join("dependency")).unwrap());
        let backup = std::fs::read(&dependency).unwrap();
        std::fs::write(&dependency, b"{}").unwrap();
        assert!(library_files::verify_startup().is_err());
        std::fs::write(&dependency, backup).unwrap();
        let tasks: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(library_files::verify_startup))
            .collect();
        for task in tasks {
            task.join().unwrap().unwrap();
        }
        let status = library::load().unwrap();
        let rows = command("ruleIndex", json!({})).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), status.count);
        let file = root.join("picked");
        let target = root
            .join("device-library")
            .join(std::fs::read_to_string(root.join("relative")).unwrap());
        let export = || command("ruleFile", json!({"rule":id}));
        assert!(export().is_err());
        std::fs::write(&target, b"{}").unwrap();
        assert!(export().is_err());
        std::fs::copy(file, &target).unwrap();
        let result = export().unwrap();
        std::fs::remove_file(&target).unwrap();
        assert_eq!(export().unwrap(), result);
        assert!(library_files::verify().is_err());
        return;
    }
    let dir = std::env::temp_dir().join(format!("batteryhub-sparse-{}", getrandom::u64().unwrap()));
    let lib = dir.join("device-library");
    std::fs::create_dir_all(lib.join("rules")).unwrap();
    std::fs::write(dir.join("isolated"), []).unwrap();
    let files = include_str!(concat!(env!("OUT_DIR"), "/library.index"));
    let routes: Vec<serde_json::Value> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/library.routes"))).unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("device-library");
    std::fs::copy(source.join("metadata.json"), lib.join("metadata.json")).unwrap();
    let mut id = None;
    for (name, row) in files.lines().skip(1).zip(&routes) {
        if row.is_null() {
            if !dir.join("dependency").exists() {
                std::fs::write(dir.join("dependency"), name).unwrap();
            }
            std::fs::copy(source.join(name), lib.join(name)).unwrap();
        } else if id.is_none() && row[1].as_u64().unwrap() > 0 && row[0]["id"].is_string() {
            id = row[0]["id"].as_str();
            std::fs::copy(source.join(name), dir.join("picked")).unwrap();
            std::fs::write(dir.join("relative"), name).unwrap();
        }
    }
    let exe = dir.join("isolated.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let status = std::process::Command::new(exe)
        .args([
            "--exact",
            "sparse_install_lists_every_rule_and_reads_only_the_selected_file",
        ])
        .env("LOCALAPPDATA", &dir)
        .env(CHILD, id.unwrap())
        .status()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(status.success());
}
