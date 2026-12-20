fn main() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows"),
        "BatteryHub requires Windows"
    );
    tauri_build::build()
}
