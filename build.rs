// Produce the Explorer icon at build time. No binary assets or image toolkit
// are needed to rebuild this package from source.
fn main() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows"),
        "BatteryHub requires a Windows target"
    );
    use std::path::PathBuf;
    println!("cargo:rerun-if-changed=build.rs");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("BatteryHub.ico");
    let mut ico = vec![0, 0, 1, 0, 3, 0];
    let sizes = [16u32, 32, 64];
    let mut offset = 6 + 16 * sizes.len() as u32;
    for n in sizes {
        let length = 40 + 4 * n * n + 4 * n * n.div_ceil(32);
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(length.to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += length;
    }
    for n in sizes {
        for word in [40, n, n * 2, 0x00200001, 0, 4 * n * n, 0, 0, 0, 0] {
            ico.extend(word.to_le_bytes())
        }
        for row in (0..n).rev() {
            for col in 0..n {
                let x = (col as f32 + 0.5) / n as f32;
                let y = (row as f32 + 0.5) / n as f32;
                let dx = (0.24 - x.min(1.0 - x)).max(0.0);
                let dy = (0.24 - y.min(1.0 - y)).max(0.0);
                let bolt = if y < 0.46 {
                    y > 0.14 && x >= 0.69 - 0.75 * y && x < 0.73 - 0.43 * y
                } else if y < 0.55 {
                    (0.28..0.72).contains(&x)
                } else {
                    y < 0.86 && x >= 0.70 - 0.43 * y && x < 1.10 - 0.77 * y
                };
                ico.extend(if dx * dx + dy * dy > 0.0576 {
                    [0, 0, 0, 0]
                } else if bolt {
                    [255, 255, 255, 255]
                } else {
                    [235, 115, 16, 255]
                });
            }
        }
        ico.resize(ico.len() + (4 * n * n.div_ceil(32)) as usize, 0);
    }
    std::fs::write(&output, &ico).unwrap();
    tauri_winres::WindowsResource::new()
        .set_icon(output.to_str().unwrap())
        .set("ProductName", "BatteryHub")
        .set("FileDescription", "BatteryHub • Rust")
        .set("OriginalFilename", "BatteryHub.exe")
        .set(
            "LegalCopyright",
            "GPL-3.0-or-later • BatteryHub contributors",
        )
        .compile()
        .expect("Windows SDK resource compiler");
}
