fn main() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows"),
        "BatteryHub requires Windows"
    );
    // Recompile the PE resources even when only the icon artwork changed.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
