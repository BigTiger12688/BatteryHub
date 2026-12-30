//! Pixel checks run on synthetic readings only. The optional gallery is a
//! test artifact, never part of the application or the release archives.
use super::{DeviceIcon, Face, Meter, Signal, emblem, symbol};
use crate::shell_tray::DEFAULT_LEVELS;
use base64::prelude::*;
use std::collections::HashSet;

pub(super) const SIZES: [usize; 8] = [16, 20, 24, 28, 32, 36, 40, 48];
pub(super) const KINDS: [&str; 10] = [
    "mouse",
    "keyboard",
    "microphone",
    "headset",
    "gamepad",
    "phone",
    "speaker",
    "laptop",
    "tablet",
    "battery",
];

pub(super) fn report(path: std::ffi::OsString, pixels: &[u8]) {
    let mut all = Vec::new();
    let mut offset = 0;
    for side in SIZES {
        for light in [true, false] {
            for style in ["halo", "device"] {
                let len = 7 * KINDS.len() * side * side * 4;
                all.extend_from_slice(&pixels[offset..offset + len]);
                offset += len;
                for pct in [20, 10, 5, 0] {
                    for kind in KINDS {
                        let image = Face::new(
                            Meter::from_level(Some(pct), DEFAULT_LEVELS),
                            style,
                            "#22c55e",
                            false,
                            Some(symbol(kind)),
                        )
                        .on_light(light)
                        .image(side);
                        all.extend_from_slice(image.rgba());
                    }
                }
            }
        }
    }
    assert_eq!(offset, pixels.len());
    let html = include_str!("quality.html")
        .replace("__KINDS__", &serde_json::to_string(&KINDS).unwrap())
        .replace("__SIZES__", &serde_json::to_string(&SIZES).unwrap())
        .replace("__PIXELS__", &BASE64_STANDARD.encode(all));
    std::fs::write(path, html).unwrap();
}

#[test]
fn optical_marks_keep_solid_cores_and_distinct_states() {
    for side in SIZES {
        let inner = side - 2 * crate::shell_tray::canvas::halo_inset(side, 1000);
        for (w, h) in [(inner, inner), (side, (side * 3 + 2) / 4)] {
            for name in KINDS {
                let mut seen = HashSet::new();
                for signal in [
                    Signal::Normal,
                    Signal::Charging,
                    Signal::Full,
                    Signal::Offline,
                    Signal::Held,
                    Signal::Sleeping,
                ] {
                    let body = emblem(w, h, [22, 26, 34], symbol(name), signal, true);
                    let pixels = body.rgba();
                    let solid = pixels.chunks_exact(4).filter(|p| p[3] >= 220).count();
                    assert!(
                        solid >= (w * h) / 18,
                        "weak {name} {w}x{h} {signal:?}: {solid}"
                    );
                    assert!(
                        seen.insert(pixels.to_vec()),
                        "duplicate {name} {side} {signal:?}"
                    );
                    if signal == Signal::Normal
                        && matches!(name, "mouse" | "keyboard" | "phone" | "headset" | "laptop")
                    {
                        for row in pixels.chunks_exact(4 * w) {
                            for x in 0..w / 2 {
                                assert!(
                                    row[4 * x + 3].abs_diff(row[4 * (w - 1 - x) + 3]) <= 16,
                                    "off-centre {name} {w}x{h}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn keyboard_keys_never_touch_the_frame() {
    for side in SIZES {
        let inner = side - 2 * crate::shell_tray::canvas::halo_inset(side, 1000);
        for (w, h) in [(inner, inner), (side, (side * 3 + 2) / 4)] {
            let body = emblem(w, h, [0; 3], DeviceIcon::Keyboard, Signal::Normal, true);
            let mut ink: Vec<_> = body.rgba().chunks_exact(4).map(|p| p[3] >= 128).collect();
            // Four-connected components: one frame, at least three keys,
            // and a separate space bar. A fused key removes a component.
            let mut groups = 0;
            for i in 0..w * h {
                if !ink[i] {
                    continue;
                }
                groups += 1;
                let mut stack = vec![i];
                while let Some(p) = stack.pop() {
                    if !std::mem::take(&mut ink[p]) {
                        continue;
                    }
                    if p % w > 0 {
                        stack.push(p - 1);
                    }
                    if p % w + 1 < w {
                        stack.push(p + 1);
                    }
                    if p >= w {
                        stack.push(p - w);
                    }
                    if p + w < w * h {
                        stack.push(p + w);
                    }
                }
            }
            assert!(groups >= 5, "{w}x{h}: {groups} components");
        }
    }
}

#[test]
fn transparent_rails_and_warning_colours_remain_legible() {
    for side in SIZES {
        for light in [false, true] {
            for style in ["device", "halo", "glyph"] {
                let mut distinct = HashSet::new();
                for name in KINDS {
                    let img = Face::new(
                        Meter::from_level(Some(5), DEFAULT_LEVELS),
                        style,
                        "#999999",
                        false,
                        Some(symbol(name)),
                    )
                    .on_light(light)
                    .image(side);
                    assert!(distinct.insert(img.rgba().to_vec()));
                    let px = img.rgba().chunks_exact(4);
                    assert!(px.clone().any(|p| p[3] == 0));
                    assert!(
                        px.clone()
                            .any(|p| p[3] >= 190 && p[0] > p[1].saturating_add(40)),
                        "{style} {name} {side}"
                    );
                }
            }
        }
    }
}
