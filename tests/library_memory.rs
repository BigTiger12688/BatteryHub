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
