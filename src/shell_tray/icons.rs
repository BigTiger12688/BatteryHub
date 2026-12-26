//! Each shape is drawn on a 16-unit grid without depending on installed fonts.
//! Windows can downsample the native bitmap at every scale through 400%.
use super::{Image, Meter, Severity};
use batteryhub::DeviceIcon;
mod device;

pub(crate) fn symbol(kind: &str) -> DeviceIcon {
    match kind {
        "mouse" => DeviceIcon::Mouse,
        "keyboard" => DeviceIcon::Keyboard,
        "headset" | "headphones" | "earbuds" => DeviceIcon::Headset,
        "gamepad" | "controller" => DeviceIcon::Gamepad,
        "microphone" | "mic" => DeviceIcon::Microphone,
        "phone" | "smartphone" => DeviceIcon::Phone,
        "speaker" => DeviceIcon::Speaker,
        "laptop" => DeviceIcon::Laptop,
        "tablet" => DeviceIcon::Tablet,
        _ => DeviceIcon::Battery,
    }
}

pub(super) const NATIVE_SIDE: usize = 64;
type Rgb = [u8; 3];
const DARK: Rgb = [15, 21, 32];
const LIGHT: Rgb = [252, 253, 255];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Face {
    Classic(Meter),
    Battery(Meter, Rgb),
    Ring(Meter, Rgb),
    Number(Meter, Rgb),
    Device(Meter, Rgb, DeviceIcon),
    Glyph(Rgb, DeviceIcon),
}

// The composition editor owns its background and foreground colours. Keep
// the exact selected ink, including white and black, for these layers.
pub(super) use device::glyph;

pub(super) fn warning_ink(severity: Severity) -> Option<Rgb> {
    match severity {
        Severity::Emergency => Some([244, 63, 94]),
        Severity::Critical => Some([255, 126, 44]),
        Severity::Low => Some([251, 197, 44]),
        Severity::Normal => None,
    }
}

pub(super) fn accent(color: &str) -> Rgb {
    let value = color
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .unwrap_or(0x22c55e);
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}

pub(super) fn contrast(rgb: Rgb) -> Rgb {
    let [r, g, b] = rgb.map(|c| {
        let v = c as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    if 0.2126 * r + 0.7152 * g + 0.0722 * b >= 0.19 {
        DARK
    } else {
        LIGHT
    }
}

// Very light or very dark custom colours otherwise disappear against
// Explorer. Keep the hue when moving them away from the taskbar surface.
pub(super) fn visible_ink(ink: Rgb, light: bool) -> Rgb {
    let [r, g, b] = ink.map(f32::from);
    let brightness = 0.299 * r + 0.587 * g + 0.114 * b;
    if light && brightness > 172. {
        ink.map(|c| (f32::from(c) * 172. / brightness).round() as u8)
    } else if !light && brightness < 106. {
        ink.map(|c| (255. - f32::from(255 - c) * 149. / (255. - brightness)).round() as u8)
    } else {
        ink
    }
}

impl Face {
    pub(super) fn new(
        meter: Meter,
        style: &str,
        color: &str,
        named: bool,
        symbol: Option<DeviceIcon>,
    ) -> Self {
        let ink = warning_ink(meter.severity).unwrap_or_else(|| {
            if meter.pct.is_none() {
                [148, 163, 184]
            } else {
                accent(color)
            }
        });
        match style {
            "device" => symbol.map_or(Self::Classic(meter), |kind| Self::Device(meter, ink, kind)),
            "glyph" => symbol.map_or(Self::Classic(meter), |kind| Self::Glyph(ink, kind)),
            "ring" => Self::Ring(meter, ink),
            // A named level has only an internal sorting weight. Never print
            // that number as a measured percentage.
            "number" if !named => Self::Number(meter, ink),
            "number" | "battery" => Self::Battery(meter, ink),
            _ => Self::Classic(meter),
        }
    }

    pub(super) fn on_light(self, light: bool) -> Painted {
        Painted(self, light)
    }
}

pub(super) struct Painted(Face, bool);

pub(super) fn foreground(light: bool) -> Rgb {
    if light { [34, 42, 54] } else { [246, 248, 252] }
}

pub(super) fn rail(light: bool) -> Rgb {
    if light {
        [179, 190, 202]
    } else {
        [91, 102, 118]
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    let dx = (x.abs() - w + r).max(0.);
    let dy = (y.abs() - h + r).max(0.);
    dx * dx + dy * dy <= r * r
}

impl Painted {
    pub(super) fn image(self, side: usize) -> Image<'static> {
        let Self(face, light) = self;
        let main = foreground(light);
        let track = if light {
            [188, 199, 211]
        } else {
            [81, 92, 108]
        };
        match face {
            Face::Classic(meter) => meter.image(side),
            Face::Device(meter, ink, kind) => {
                device::image(side, meter, visible_ink(ink, light), kind, light)
            }
            Face::Glyph(ink, kind) => glyph(side, side, visible_ink(ink, light), kind, false),
            Face::Battery(meter, ink) => {
                let ink = visible_ink(ink, light);
                let width = 9.5 * f32::from(meter.pct.unwrap_or_default()) / 100.;
                rasterize(side, |x, y| {
                    let x = x + 0.95;
                    if rounded(x - 8., y, 0.73, 2., 0.73)
                        || (rounded(x, y, 6.96, 5., 1.95) && !rounded(x, y, 5.62, 3.66, 0.8))
                    {
                        return Some(main);
                    }
                    if meter.pct.is_none() {
                        return rounded(x, y, 2.4, 0.74, 0.74).then_some(track);
                    }
                    if meter.pct == Some(0) {
                        return rounded(x, y, 0.74, 2.75, 0.74).then_some(ink);
                    }
                    let fill = width.max(1.5);
                    rounded(x + 4.75 - fill / 2., y, fill / 2., 2.75, 0.74).then_some(ink)
                })
            }
            Face::Ring(meter, ink) => {
                let ink = visible_ink(ink, light);
                let angle = f32::from(meter.pct.unwrap_or_default()) * std::f32::consts::TAU / 100.;
                let (u, v) = angle.sin_cos();
                rasterize(side, |x, y| {
                    if (5.1..7.62).contains(&x.hypot(y)) {
                        let progress = meter.pct.is_some()
                            && (x.atan2(-y).rem_euclid(std::f32::consts::TAU) < angle
                                || x.hypot(y + 6.36) <= 1.26
                                || (x - 6.36 * u).hypot(y + 6.36 * v) <= 1.26);
                        return Some(if progress { ink } else { track });
                    }
                    let warning = meter.severity != Severity::Normal
                        && (rounded(x, y + 1.3, 1., 2.25, 1.) || x.hypot(y - 2.55) <= 1.);
                    let unknown = meter.pct.is_none() && rounded(x, y, 3., 0.88, 0.88);
                    (warning || unknown).then_some(if unknown { track } else { main })
                })
            }
            Face::Number(meter, ink) => {
                let paper = contrast(ink);
                rasterize(side, |x, y| {
                    rounded(x, y, 7.96, 7.48, 3.65)
                        .then(|| if digit(meter.pct, x, y) { paper } else { ink })
                })
            }
        }
    }
}
fn rasterize(side: usize, pixel: impl Fn(f32, f32) -> Option<Rgb>) -> Image<'static> {
    rasterize_box(side, side, pixel)
}

fn rasterize_box(
    width: usize,
    height: usize,
    pixel: impl Fn(f32, f32) -> Option<Rgb>,
) -> Image<'static> {
    // Keep the native icon's 4x4 antialiasing. Large editor previews have
    // many more physical pixels per stroke, and redraw during every drag.
    if width.max(height) > 128 {
        supersample::<2>(width, height, pixel)
    } else {
        supersample::<4>(width, height, pixel)
    }
}

fn supersample<const N: usize>(
    width: usize,
    height: usize,
    pixel: impl Fn(f32, f32) -> Option<Rgb>,
) -> Image<'static> {
    let mut pixels = Vec::with_capacity(width * height * 4);
    let axis =
        |coord: usize, side: usize| (coord as f32 + 0.5) * (16. / N as f32) / side as f32 - 8.;
    let count = (N * N) as u16;
    for row in 0..height {
        for col in 0..width {
            let mut sum = [0u16; 3];
            let mut hits = 0u16;
            for j in 0..N {
                for i in 0..N {
                    if let Some(rgb) = pixel(axis(col * N + i, width), axis(row * N + j, height)) {
                        for k in 0..3 {
                            sum[k] += u16::from(rgb[k]);
                        }
                        hits += 1;
                    }
                }
            }
            pixels.extend(sum.map(|v| (v / hits.max(1)) as u8));
            pixels.push(((hits * 255 + count / 2) / count) as u8);
        }
    }
    Image::new_owned(pixels, width as u32, height as u32)
}

// Rounded, proportional strokes, sampled at the same resolution as the shell.
// Avoid both installed font dependencies and a blocky bitmap at high DPI.
fn digit(percent: Option<u8>, x: f32, y: f32) -> bool {
    let Some(pct) = percent else {
        return rounded(x, y, 4.2, 0.97, 0.97);
    };
    if y.abs() > 4.85 {
        return false;
    }
    let (number, x) = match pct {
        100 if x < -3.25 => (1, x + 5.0),
        100 if x < 1.5 => (0, (x + 1.) * 1.38),
        100 => (0, (x - 4.) * 1.38),
        0..=9 => (pct, x),
        _ if x < 0. => (pct / 10, x + 3.45),
        _ => (pct % 10, x - 3.45),
    };
    let line = |ax: f32, ay: f32, bx: f32, by: f32| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        (x - ax - t * dx).hypot(y - ay - t * dy) <= 0.84
    };
    let bowl = |y: f32| rounded(x, y, 2.92, 2.8, 2.58) && !rounded(x, y, 1.3, 1.2, 1.17);
    match number {
        0 => rounded(x, y, 2.94, 4.8, 2.8) && !rounded(x, y, 1.26, 3.2, 1.26),
        1 => line(0., -3.96, 0., 3.96) || line(-1.46, -2.64, 0., -3.96),
        2 => {
            (bowl(y + 2.) && (y < -2. || (x >= 1.5 && y <= -0.75)))
                || line(1.84, -1.07, -2.12, 3.92)
                || line(-2.12, 3.92, 2.12, 3.92)
        }
        3 => {
            (bowl(y + 2.) && (x >= 0. || y < -3.12))
                || (bowl(y - 2.) && (x >= 0. || y > 3.12))
                || line(-0.55, 0., 0.4, 0.)
        }
        4 => {
            line(1., -3.96, -2.32, 1.44)
                || line(-2.32, 1.44, 2.28, 1.44)
                || line(1.1, -3.96, 1.1, 3.96)
        }
        5 => {
            line(-1.76, -3.92, 1.9, -3.92)
                || line(-1.76, -3.92, -2., -0.52)
                || line(-2., -0.52, 0., -0.52)
                || (bowl(y - 2.) && (x >= 0. || y > 3.))
        }
        6 => bowl(y - 2.) || (bowl(y + 2.) && (x <= 0. || y < -3.1)),
        7 => line(-2.08, -3.92, 2.08, -3.92) || line(2.08, -3.92, -1.24, 3.96),
        8 => bowl(y - 2.) || bowl(y + 2.),
        _ => bowl(y + 2.) || (bowl(y - 2.) && (x >= 0. || y > 3.1)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_tray::{DEFAULT_LEVELS, SIDE, preview_meters};
    use std::collections::HashSet;

    #[test]
    fn device_marks_remain_distinct_at_16_px_with_a_live_or_unknown_reading() {
        let kinds = [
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
        assert_eq!(symbol("unknown"), DeviceIcon::Battery);
        for pct in [Some(76), None] {
            let mut marks = HashSet::new();
            for kind in kinds {
                let meter = Meter::from_level(pct, DEFAULT_LEVELS);
                let pixels = Face::new(meter, "device", "#22c55e", false, Some(symbol(kind)))
                    .on_light(true)
                    .image(16);
                let upper = &pixels.rgba()[..16 * 13 * 4];
                assert!(marks.insert(upper.to_vec()), "indistinct device {kind}");
                let coverage = upper.chunks_exact(4).filter(|px| px[3] > 128).count();
                assert!((38..=115).contains(&coverage), "{kind}: {coverage} pixels");
                let gap = pixels.rgba()[4 * (14 * 16 + 10) + 3];
                assert_eq!(gap == 0, pct.is_none(), "dashed track for {kind}");
            }
        }
        let sample = |kind| preview_meters(DEFAULT_LEVELS, "device", "#22c55e", Some(76), kind);
        assert_eq!(sample(None), sample(Some("mouse")));
        assert_ne!(sample(None), sample(Some("microphone")));
    }

    #[test]
    fn device_rail_stays_separate_at_common_display_scales() {
        for side in [16, 20, 24, 28, 32, 40, 48, 64] {
            for pct in [None, Some(0), Some(1), Some(62), Some(100)] {
                for kind in [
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
                ] {
                    let image = Face::new(
                        Meter::from_level(pct, DEFAULT_LEVELS),
                        "device",
                        "#58a6ff",
                        false,
                        Some(symbol(kind)),
                    )
                    .on_light(false)
                    .image(side);
                    let rows: Vec<_> = image
                        .rgba()
                        .chunks_exact(side * 4)
                        .map(|row| row.chunks_exact(4).any(|p| p[3] != 0))
                        .collect();
                    let gap = (side * 12 / 16)..(side * 14 / 16);
                    assert!(rows[..gap.start].iter().any(|&v| v));
                    assert!(rows[gap.end..].iter().any(|&v| v));
                    assert!(rows[gap].iter().all(|&v| !v), "{kind} {side}px at {pct:?}");
                }
            }
        }
    }

    #[test]
    fn the_device_meter_tracks_charge_without_distorting_the_symbol() {
        let mut last = 0;
        let mut body = Vec::new();
        for pct in [21, 31, 50, 75, 100] {
            let pixels = preview_meters(
                DEFAULT_LEVELS,
                "device",
                "#22c55e",
                Some(pct),
                Some("keyboard"),
            );
            let (top, bottom) = pixels[0].split_at(SIDE * 26 * 4);
            if body.is_empty() {
                body.extend_from_slice(top);
            }
            assert_eq!(top, body);
            let count = bottom
                .chunks_exact(4)
                .filter(|px| px[..3] == [34, 197, 94])
                .count();
            assert!(count > last);
            last = count;
        }
    }

    #[test]
    fn number_face_has_unique_legible_glyphs_at_100_percent_scale() {
        let mut glyphs = HashSet::new();
        for pct in (0..=100).map(Some).chain([None]) {
            let glyph: Vec<_> = (-8..8)
                .flat_map(|y| (-8..8).map(move |x| digit(pct, x as f32 + 0.5, y as f32 + 0.5)))
                .collect();
            assert!(
                glyph.iter().filter(|p| **p).count() >= 16,
                "thin glyph {pct:?}"
            );
            assert!(glyphs.insert(glyph), "duplicate glyph {pct:?}");
        }
    }

    #[test]
    fn styles_render_in_custom_colors_and_preserve_all_warning_stages() {
        let mut samples = HashSet::new();
        for style in ["classic", "battery", "number", "ring", "device", "glyph"] {
            let sample = preview_meters(DEFAULT_LEVELS, style, "#12fe56", Some(76), None);
            assert_eq!(sample.len(), 1);
            assert_eq!(sample[0].len(), SIDE * SIDE * 4);
            assert!(samples.insert(sample[0].clone()));
            if style != "classic" {
                assert!(sample[0].chunks_exact(4).any(|p| p == [18, 254, 86, 255]));
            }
            let thresholds = preview_meters(DEFAULT_LEVELS, style, "#12fe56", None, None);
            assert_eq!(thresholds.into_iter().collect::<HashSet<_>>().len(), 3);
            let meter = Meter::from_level(Some(100), DEFAULT_LEVELS);
            let native = Face::new(meter, style, "#abcdee", false, Some(DeviceIcon::Mouse))
                .on_light(true)
                .image(NATIVE_SIDE);
            assert_eq!(native.rgba().len(), 4 * NATIVE_SIDE * NATIVE_SIDE);
        }
        assert_eq!(contrast(accent("#000000")), LIGHT);
        assert_eq!(contrast(accent("#ffffff")), DARK);
        assert_eq!(accent("#gggggg"), [34, 197, 94]);
        assert_eq!(visible_ink([255; 3], true), [172; 3]);
        assert_eq!(visible_ink([0; 3], false), [106; 3]);
    }
}
