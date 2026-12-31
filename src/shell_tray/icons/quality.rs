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
    for round in [true, false] {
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
                        let body =
                            emblem(w, h, [22, 26, 34], symbol(name), signal, true, (100, round));
                        let pixels = body.rgba();
                        let solid = pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .filter(|p| p[3] >= 220)
                            .count();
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
}

#[test]
fn keyboard_keys_never_touch_the_frame() {
    for round in [true, false] {
        for side in SIZES {
            let inner = side - 2 * crate::shell_tray::canvas::halo_inset(side, 1000);
            for (w, h) in [(inner, inner), (side, (side * 3 + 2) / 4)] {
                for weight in [70, 85, 100, 115, 130, 150] {
                    let body = emblem(
                        w,
                        h,
                        [0; 3],
                        DeviceIcon::Keyboard,
                        Signal::Normal,
                        true,
                        (weight, round),
                    );
                    let mut ink: Vec<_> = body
                        .rgba()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[3] >= 128)
                        .collect();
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
                    assert!(groups >= 5, "{w}x{h} {weight}%: {groups} components");
                }
            }
        }
    }
}
#[test]
fn rounded_and_classic_shapes_are_distinct_in_live_and_preview_paths() {
    use crate::shell_tray::canvas::RingMetrics;
    for kind in KINDS {
        for style in ["device", "halo", "glyph"] {
            let face = Face::new(
                Meter::from_level(Some(64), DEFAULT_LEVELS),
                style,
                "#228844",
                false,
                Some(symbol(kind)),
            );
            for light in [true, false] {
                let art = |rounded| {
                    face.on_light(light).with_metrics(
                        32,
                        Signal::Normal,
                        RingMetrics {
                            rounded,
                            ..Default::default()
                        },
                    )
                };
                assert_ne!(art(true).rgba(), art(false).rgba(), "{kind} {style}");
                assert_eq!(art(true).rgba(), face.on_light(light).image(32).rgba());
            }
        }
    }
}

#[test]
fn compact_marks_keep_distinct_silhouettes_and_solid_mouse_sides() {
    for (side, expected) in [(16, 8), (20, 10), (24, 12)] {
        let n = side - 2 * crate::shell_tray::canvas::halo_inset(side, 1000);
        let mut shapes = HashSet::new();
        for name in KINDS {
            let image = emblem(
                n,
                n,
                [0; 3],
                symbol(name),
                Signal::Normal,
                true,
                (100, true),
            );
            let alpha: Vec<_> = image
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[3])
                .collect();
            assert!(shapes.insert(alpha.clone()), "{name} at {side}");
            if name == "mouse" {
                let row = &alpha[n * n / 2..n * n / 2 + n];
                let start = (n - expected) / 2;
                assert!(
                    row[start] >= 240 && row[n - 1 - start] >= 240,
                    "faded sides at {side}"
                );
                assert!(row[..start].iter().all(|&a| a == 0));
                assert!(row[start + 2..n - start - 2].iter().all(|&a| a == 0));
            }
        }
    }
}

#[test]
fn fine_halos_keep_their_sweep_and_a_visible_boundary_on_both_themes() {
    use crate::shell_tray::canvas::RingMetrics;
    let mut samples = Vec::new();
    for n in [16, 20, 24] {
        for light in [true, false] {
            for width in [4, 7] {
                let render = |pct| {
                    Face::new(
                        Meter::from_level(Some(pct), DEFAULT_LEVELS),
                        "halo",
                        "#9172ff",
                        false,
                        Some(DeviceIcon::Mouse),
                    )
                    .on_light(light)
                    .with_metrics(
                        n,
                        Signal::Normal,
                        RingMetrics {
                            width,
                            ..Default::default()
                        },
                    )
                };
                let mut frames = HashSet::new();
                for pct in 0..=100 {
                    let image = render(pct);
                    let pixels = image.rgba();
                    assert!(frames.insert(pixels.to_vec()), "same arc {n} {width} {pct}");
                    if pct == 50 {
                        let at = |x: usize| pixels[(n * n / 2 + x) * 4 + 3];
                        assert!(at(0) <= 65 && at(n - 1) >= 240);
                    }
                    if [5, 20, 35, 50, 75, 96].contains(&pct) {
                        samples.extend_from_slice(pixels);
                    }
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("BATTERYHUB_TEST_THIN_RINGS") {
        std::fs::write(path, samples).unwrap();
    }
}

#[test]
fn stroke_controls_keep_the_outer_arc_independent_of_the_device() {
    use crate::shell_tray::canvas::RingMetrics;
    for n in SIZES {
        for kind in KINDS {
            let face = Face::new(
                Meter::from_level(Some(65), DEFAULT_LEVELS),
                "halo",
                "#22c55e",
                false,
                Some(symbol(kind)),
            );
            for light in [true, false] {
                let paint = |width, stroke| {
                    face.on_light(light).with_metrics(
                        n,
                        Signal::Normal,
                        RingMetrics {
                            width,
                            stroke,
                            ..Default::default()
                        },
                    )
                };
                let narrow = paint(7, 70);
                let bold = paint(7, 150);
                let thin = paint(3, 150);
                assert_ne!(narrow.rgba(), bold.rgba(), "{n} {kind}");
                assert_eq!(&narrow.rgba()[..4 * n], &bold.rgba()[..4 * n]);
                assert_ne!(thin.rgba(), bold.rgba());
                let middle = 4 * (n * (n / 2) + n / 4);
                assert_eq!(
                    &thin.rgba()[middle..middle + 2 * n],
                    &bold.rgba()[middle..middle + 2 * n]
                );
            }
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
                    let px = img.rgba().as_chunks::<4>().0.iter();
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

#[test]
fn optical_tray_masks_match_all_weight_controls() {
    use crate::shell_tray::canvas::RingMetrics;
    let mut samples = Vec::new();
    for side in crate::shell_tray::optical::SIDES {
        for light in [true, false] {
            for name in KINDS {
                let face = Face::new(
                    Meter::from_level(Some(65), DEFAULT_LEVELS),
                    "halo",
                    "#22c55e",
                    false,
                    Some(symbol(name)),
                );
                let mut weights = HashSet::new();
                for stroke in 70..=150 {
                    let img = face.on_light(light).with_metrics(
                        side,
                        Signal::Normal,
                        RingMetrics {
                            stroke,
                            width: 4,
                            ..Default::default()
                        },
                    );
                    if stroke == 100 {
                        samples.extend_from_slice(img.rgba());
                    }
                    assert!(
                        weights.insert(img.rgba().to_vec()),
                        "{name} weight {stroke}"
                    );
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("BATTERYHUB_OPTICAL_SAMPLES") {
        std::fs::write(path, samples).unwrap();
    }
}
