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
    tauri_build::build()
}
