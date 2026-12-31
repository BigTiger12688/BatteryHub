//! Shapes use a 16-unit grid. Render at the shell's physical icon size
//! so small digits and state marks stay aligned to the pixel grid.
use super::{Image, Meter, Severity};
use batteryhub::DeviceIcon;
mod device;
mod emblem;
mod grid;
pub(crate) use emblem::Signal;
pub(super) use emblem::{emblem, rounded_preset};
pub(super) mod pixel;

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

// A reference raster only for large-format sampling tests.
#[cfg(test)]
pub(super) const REFERENCE_SIDE: usize = 64;
pub(super) const IDLE_SYMBOL: Rgb = [135, 146, 161];
pub(super) const IDLE_ACCENT: Rgb = [148, 163, 184];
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
    Halo(Meter, Rgb, DeviceIcon),
    Glyph(Rgb, DeviceIcon, Severity),
}

// The composition editor owns its background and foreground colours. Keep
// the exact selected ink, including white and black, for these layers.
pub(super) use device::glyph;

pub(super) fn warning_ink(severity: Severity) -> Option<Rgb> {
    match severity {
        Severity::Emergency => Some([255, 72, 89]),
        Severity::Critical => Some([255, 135, 12]),
        Severity::Low => Some([255, 222, 0]),
        Severity::Normal => None,
    }
}

// Tiny warnings need a saturated outline against the taskbar. Pick a
// distinct gold, orange and red on light surfaces instead of dimming yellow.
pub(super) fn warning_stroke(severity: Severity, light: bool) -> Option<Rgb> {
    if !light {
        return warning_ink(severity);
    }
    match severity {
        Severity::Low => Some([163, 120, 0]),
        Severity::Critical => Some([201, 75, 0]),
        Severity::Emergency => Some([207, 12, 44]),
        Severity::Normal => None,
    }
}

fn automatic_ink(ink: Rgb, severity: Severity, light: bool) -> Rgb {
    warning_stroke(severity, light).unwrap_or_else(|| visible_ink(ink, light))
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

fn luminance(rgb: Rgb) -> f32 {
    let [r, g, b] = rgb.map(|c| {
        let v = c as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub(super) fn contrast(rgb: Rgb) -> Rgb {
    if luminance(rgb) >= 0.19 { DARK } else { LIGHT }
}

// A low-battery yellow meant for a solid shape is hard to read as small
// text on a light taskbar. Use the same alert inks for native and editable
// text, then account for a colored or translucent layer under the reading.
pub(super) fn alert_text(severity: Severity, background: Rgb) -> Rgb {
    let light = luminance(background) + 0.05 >= 0.229;
    let ink = match (severity, light) {
        (Severity::Normal, _) => return foreground(light),
        (Severity::Low, true) => [137, 69, 0],
        (Severity::Low, false) => [255, 209, 101],
        (Severity::Critical, true) => [169, 48, 0],
        (Severity::Critical, false) => [255, 166, 107],
        (Severity::Emergency, true) => [173, 26, 48],
        (Severity::Emergency, false) => [255, 135, 151],
    };
    text_on(ink, background)
}

pub(super) fn text_on(ink: Rgb, background: Rgb) -> Rgb {
    let paper = luminance(background) + 0.05;
    let light = paper >= 0.229;
    tune(ink, light, |c| {
        let text = luminance(c) + 0.05;
        if light {
            paper / text >= 4.5
        } else {
            text / paper >= 4.5
        }
    })
}

// The thin track and symbol need contrast with both the taskbar and the
// unfilled rail. Compare linear-light luminance: an arithmetic brightness
// cap leaves saturated green and cyan almost invisible on a pale taskbar.
pub(super) fn visible_ink(ink: Rgb, light: bool) -> Rgb {
    tune(ink, light, |c| {
        if light {
            luminance(c) <= 0.22
        } else {
            luminance(c) >= 0.23
        }
    })
}

// A one-pixel arc can disappear over an opaque plate, even when the
// selected colour is legible on the Windows taskbar itself. Keep the hue
// and move it towards white or black only as far as the stroke requires.
pub(super) fn fine_stroke(ink: Rgb, backing: Rgb) -> Rgb {
    let surface = luminance(backing) + 0.05;
    tune(ink, surface >= 0.229, |candidate| {
        let stroke = luminance(candidate) + 0.05;
        surface.max(stroke) >= 3.8 * surface.min(stroke)
    })
}

fn tune(ink: Rgb, light: bool, legible: impl Fn(Rgb) -> bool) -> Rgb {
    if legible(ink) {
        return ink;
    }
    // Find the smallest mix with black or white that preserves legibility.
    let toward = if light { 0u16 } else { 255 };
    let mix = |a: u16| ink.map(|c| ((u16::from(c) * (255 - a) + toward * a + 127) / 255) as u8);
    let (mut lo, mut hi) = (1, 255);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if legible(mix(mid)) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    mix(lo)
}

impl Face {
    pub(super) fn new(
        meter: Meter,
        style: &str,
        color: &str,
        named: bool,
        symbol: Option<DeviceIcon>,
    ) -> Self {
        // Named levels have a sorting weight but no measurable fraction.
        // A glyph can still use presence to select its foreground.
        let meter = if named && style != "glyph" {
            Meter { pct: None, ..meter }
        } else {
            meter
        };
        let ink = warning_ink(meter.severity).unwrap_or_else(|| {
            if meter.pct.is_none() {
                IDLE_ACCENT
            } else {
                accent(color)
            }
        });
        match style {
            "device" => symbol.map_or(Self::Classic(meter), |kind| Self::Device(meter, ink, kind)),
            "halo" => symbol.map_or(Self::Ring(meter, ink), |kind| Self::Halo(meter, ink, kind)),
            "glyph" => symbol.map_or(Self::Classic(meter), |kind| {
                Self::Glyph(ink, kind, meter.severity)
            }),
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
    if light { [20, 25, 33] } else { [250, 251, 254] }
}

pub(super) fn rail(light: bool) -> Rgb {
    if light { [202, 211, 222] } else { [64, 76, 90] }
}

pub(super) fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    let dx = (x.abs() - w + r).max(0.);
    let dy = (y.abs() - h + r).max(0.);
    dx * dx + dy * dy <= r * r
}

impl Painted {
    #[cfg(test)]
    pub(super) fn image(self, side: usize) -> Image<'static> {
        self.with_signal(side, Signal::Normal)
    }
    #[cfg(test)]
    pub(super) fn with_signal(self, side: usize, signal: Signal) -> Image<'static> {
        self.with_metrics(side, signal, Default::default())
    }
    pub(super) fn with_metrics(
        self,
        side: usize,
        signal: Signal,
        metrics: super::canvas::RingMetrics,
    ) -> Image<'static> {
        let Self(face, light) = self;
        let main = foreground(light);
        let track = rail(light);
        match face {
            Face::Classic(meter) => meter.image(side),
            Face::Device(meter, ink, kind) => device::image(
                side,
                meter,
                automatic_ink(ink, meter.severity, light),
                kind,
                light,
                signal,
                metrics,
            ),
            Face::Halo(meter, ink, kind) => super::canvas::halo(
                side,
                meter,
                automatic_ink(ink, meter.severity, light),
                kind,
                light,
                signal,
                metrics,
            ),
            Face::Glyph(ink, kind, severity) if metrics.rounded => rounded_preset(
                side,
                (side, side),
                automatic_ink(ink, severity, light),
                kind,
                Signal::Normal,
                light,
                metrics.stroke,
            ),
            Face::Glyph(ink, kind, severity) if metrics.stroke != 100 => emblem(
                side,
                side,
                automatic_ink(ink, severity, light),
                kind,
                Signal::Normal,
                light,
                (metrics.stroke, metrics.rounded),
            ),
            Face::Glyph(ink, kind, severity) => {
                glyph(side, side, automatic_ink(ink, severity, light), kind, false)
            }
            Face::Battery(meter, ink) => {
                let ink = automatic_ink(ink, meter.severity, light);
                let width = 10.0 * f32::from(meter.pct.unwrap_or_default()) / 100.;
                rasterize(side, |x, y| {
                    let x = x + 0.95;
                    if rounded(x - 8., y, 0.73, 2.45, 0.73)
                        || (rounded(x, y, 6.96, 6., 1.95) && !rounded(x, y, 5.62, 4.66, 0.8))
                    {
                        return Some(main);
                    }
                    if meter.pct.is_none() {
                        return rounded(x, y, 2.4, 0.74, 0.74).then_some(track);
                    }
                    if meter.pct == Some(0) {
                        return rounded(x, y, 0.74, 3.95, 0.74).then_some(ink);
                    }
                    let fill = width.max(1.5);
                    rounded(x + 5.0 - fill / 2., y, fill / 2., 3.95, 0.74).then_some(ink)
                })
            }
            Face::Ring(meter, ink) => {
                let ink = automatic_ink(ink, meter.severity, light);
                let track = if meter.pct.is_none() {
                    visible_ink(IDLE_SYMBOL, light)
                } else {
                    track
                };
                let angle = f32::from(meter.pct.unwrap_or_default()) * std::f32::consts::TAU / 100.;
                let (u, v) = angle.sin_cos();
                rasterize(side, |x, y| {
                    if (4.95..7.96).contains(&x.hypot(y)) {
                        let progress = meter.pct.is_some()
                            && (x.atan2(-y).rem_euclid(std::f32::consts::TAU) < angle
                                || x.hypot(y + 6.46) <= 1.50
                                || (x - 6.46 * u).hypot(y + 6.46 * v) <= 1.50);
                        return Some(if progress { ink } else { track });
                    }
                    let warning = meter.severity != Severity::Normal
                        && (rounded(x, y + 1.3, 1., 2.25, 1.) || x.hypot(y - 2.55) <= 1.);
                    let unknown = meter.pct.is_none() && rounded(x, y, 3., 0.88, 0.88);
                    (warning || unknown).then_some(main)
                })
            }
            Face::Number(meter, ink) => {
                let paper = metrics
                    .digit_color
                    .filter(|_| meter.pct.is_some() && meter.severity == Severity::Normal)
                    .map_or_else(|| contrast(ink), |c| text_on(c, ink));
                // Round each edge of the editable preset's 56x54 reading
                // independently, including half pixels at fractional DPI.
                let edge = |unit: usize| (side * unit + 32) / 64;
                let (left, top) = (edge(4), edge(5));
                let (width, height) = (edge(60) - left, edge(59) - top);
                let text = meter.pct.map(|n| n.to_string());
                let digits = text.as_deref().and_then(|value| {
                    let style = super::lettering::Style {
                        family: "Segoe UI",
                        bold: true,
                        size: edge(62),
                        align: "center",
                    };
                    super::lettering::compact(value, width, height, side, &style)
                        .or_else(|| super::lettering::fitted(value, width, height, style))
                });
                let plate = rasterize(side, |x, y| {
                    rounded(x, y, 7.96, 7.48, 3.65).then_some(
                        if digits.is_none() && rounded(x, y, 4.2, 0.97, 0.97) {
                            paper
                        } else {
                            ink
                        },
                    )
                });
                let Some(mask) = digits else { return plate };
                let mut pixels = plate.rgba().to_vec();
                for (i, &alpha) in mask.iter().enumerate() {
                    if alpha == 0 {
                        continue;
                    }
                    let index = ((top + i / width) * side + left + i % width) * 4;
                    let a = u32::from(alpha);
                    for c in 0..3 {
                        pixels[index + c] =
                            ((u32::from(paper[c]) * a + u32::from(ink[c]) * (255 - a) + 127) / 255)
                                as u8;
                    }
                }
                Image::new_owned(pixels, side as u32, side as u32)
            }
        }
    }
}
fn rasterize(side: usize, pixel: impl Fn(f32, f32) -> Option<Rgb>) -> Image<'static> {
    rasterize_box(side, side, 16., pixel)
}

pub(super) fn rasterize_box(
    width: usize,
    height: usize,
    units_y: f32,
    pixel: impl Fn(f32, f32) -> Option<Rgb>,
) -> Image<'static> {
    // Keep the native icon's 4x4 antialiasing. Large editor previews have
    // many more physical pixels per stroke, and redraw during every drag.
    if width.max(height) > 128 {
        supersample::<2>(width, height, units_y, pixel)
    } else {
        supersample::<4>(width, height, units_y, pixel)
    }
}

fn supersample<const N: usize>(
    width: usize,
    height: usize,
    units_y: f32,
    pixel: impl Fn(f32, f32) -> Option<Rgb>,
) -> Image<'static> {
    let mut pixels = Vec::with_capacity(width * height * 4);
    let dx = 16. / (width * N) as f32;
    let dy = units_y / (height * N) as f32;
    // Subtract the centre before scaling. Opposite sample points must
    // have precisely opposite signs even for e.g. 40px at 250% DPI.
    let axis = |coord: usize, length: usize, scale: f32| {
        (coord as f32 + 0.5 - (length * N) as f32 * 0.5) * scale
    };
    let offset_y = units_y * 0.5 - 8.;
    let count = (N * N) as u16;
    for row in 0..height {
        for col in 0..width {
            let mut sum = [0u16; 3];
            let mut hits = 0u16;
            for j in 0..N {
                for i in 0..N {
                    if let Some(rgb) = pixel(
                        axis(col * N + i, width, dx),
                        axis(row * N + j, height, dy) + offset_y,
                    ) {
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

#[cfg(test)]
mod quality;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_tray::{DEFAULT_LEVELS, preview_meters};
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
                let coverage = upper
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[3] > 128)
                    .count();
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
                        .map(|row| row.as_chunks::<4>().0.iter().any(|p| p[3] != 0))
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
            let (top, bottom) = pixels[0].split_at(REFERENCE_SIDE * (13 * REFERENCE_SIDE / 16) * 4);
            if body.is_empty() {
                body.extend_from_slice(top);
            }
            assert_eq!(top, body);
            let ink = visible_ink([34, 197, 94], true);
            let count = bottom
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[..3] == ink)
                .count();
            assert!(count > last);
            last = count;
        }
    }

    #[test]
    fn rail_preserves_every_percent_and_custom_warnings_at_shell_sizes() {
        for side in [16, 18, 20, 22, 24, 26, 28, 32, 40, 48, 64] {
            for light in [true, false] {
                let mut rails = HashSet::new();
                let mut bodies = std::collections::BTreeMap::new();
                let mut outline: Option<Vec<u8>> = None;
                for pct in (0..=100).map(Some).chain([None]) {
                    let meter = Meter::from_level(pct, [35, 18, 9]);
                    let image =
                        Face::new(meter, "device", "#8257dc", false, Some(DeviceIcon::Mouse))
                            .on_light(light)
                            .image(side);
                    let (top, rail) = image.rgba().split_at(((side * 7 + 4) / 8) * side * 4);
                    assert!(
                        rails.insert(rail.to_vec()),
                        "{side}px {pct:?} light={light}"
                    );
                    if pct.is_some() {
                        // A warning changes the outline ink but never the silhouette.
                        let mask: Vec<u8> = top.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
                        // Neutral strokes have a 230/255 alpha cap; compare coverage
                        // independently of the warning ink's native opacity.
                        let alpha = if meter.severity == Severity::Normal
                            && crate::shell_tray::optical::supported(side)
                        {
                            230
                        } else {
                            255
                        };
                        let mask: Vec<_> = mask
                            .into_iter()
                            .map(|a| (u16::from(a) * 255 / alpha).min(255) as u8)
                            .collect();
                        let first = outline.get_or_insert_with(|| mask.clone());
                        assert!(
                            mask.iter()
                                .zip(first.iter())
                                .all(|(a, b)| a.abs_diff(*b) <= 2)
                        );
                        assert_eq!(
                            bodies
                                .entry(meter.severity)
                                .or_insert_with(|| top.to_vec())
                                .as_slice(),
                            top
                        );
                    }
                    if let Some(ink) = warning_stroke(meter.severity, light) {
                        assert!(
                            top.as_chunks::<4>()
                                .0
                                .iter()
                                .any(|px| px[..3] == ink && px[3] > 128)
                        );
                        let track = super::foreground(light);
                        for p in rail.as_chunks::<4>().0.iter().filter(|p| p[3] != 0) {
                            for i in 0..3 {
                                assert!(
                                    (ink[i].min(track[i])..=ink[i].max(track[i])).contains(&p[i])
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn named_levels_never_fill_the_tray_with_their_sorting_weight() {
        for style in [
            "classic", "battery", "number", "ring", "device", "halo", "glyph",
        ] {
            let face = |pct| {
                Face::new(
                    Meter {
                        pct: Some(pct),
                        severity: Severity::Low,
                    },
                    style,
                    "#8257dc",
                    true,
                    Some(DeviceIcon::Mouse),
                )
            };
            let a = face(10).on_light(false).image(16);
            let b = face(75).on_light(false).image(16);
            assert_eq!(a.rgba(), b.rgba(), "{style}");
        }
    }

    #[test]
    fn device_progress_across_dpi_and_shell_themes() {
        let path = std::env::var_os("BATTERYHUB_TEST_DEVICE_PROGRESS");
        let mut sheet = Vec::new();
        for side in [16, 20, 24, 28, 32] {
            for light in [false, true] {
                for style in ["device", "halo"] {
                    let mut distinct = HashSet::new();
                    for pct in (0..=100).map(Some).chain([None]) {
                        let meter = Meter::from_level(pct, DEFAULT_LEVELS);
                        let rendered =
                            Face::new(meter, style, "#58a6ff", false, Some(DeviceIcon::Mouse))
                                .on_light(light)
                                .image(side);
                        assert!(
                            distinct.insert(rendered.rgba().to_vec()),
                            "{side} {light} {style} {pct:?}"
                        );
                        if path.is_some() {
                            sheet.extend_from_slice(rendered.rgba());
                        }
                    }
                }
            }
        }
        if let Some(path) = path {
            std::fs::write(path, sheet).unwrap();
        }
    }

    #[test]
    fn physical_device_status_samples() {
        let mut out = Vec::new();
        let report = std::env::var_os("BATTERYHUB_ICON_REPORT");
        let raw = std::env::var_os("BATTERYHUB_TEST_STATUS");
        for side in quality::SIZES {
            for light in [true, false] {
                for style in ["halo", "device"] {
                    for signal in [
                        Signal::Normal,
                        Signal::Charging,
                        Signal::Full,
                        Signal::Sleeping,
                        Signal::Offline,
                        Signal::Held,
                        Signal::Waiting,
                    ] {
                        let pct = match signal {
                            Signal::Sleeping | Signal::Offline | Signal::Waiting => None,
                            Signal::Full => Some(100),
                            _ => Some(65),
                        };
                        let mut icons = HashSet::new();
                        for name in quality::KINDS {
                            let icon = Face::new(
                                Meter::from_level(pct, DEFAULT_LEVELS),
                                style,
                                "#22c55e",
                                false,
                                Some(symbol(name)),
                            )
                            .on_light(light)
                            .with_signal(side, signal);
                            assert!(
                                icons.insert(icon.rgba().to_vec()),
                                "{name} {side} {style} {signal:?}"
                            );
                            if raw.is_some() || report.is_some() {
                                out.extend_from_slice(icon.rgba());
                            }
                        }
                    }
                }
            }
        }
        if let Some(path) = report {
            quality::report(path, &out);
        }
        if let Some(path) = raw {
            std::fs::write(path, out).unwrap();
        }
    }

    #[test]
    fn visual_samples_for_shell_scale_review() {
        let Some(path) = std::env::var_os("BATTERYHUB_TEST_ICON_SHEET") else {
            return;
        };
        let mut rgba = Vec::new();
        let ink = std::env::var("BATTERYHUB_TEST_ICON_COLOR")
            .map_or([84, 59, 160], |color| accent(&color));
        for side in [16, 20, 24, 28, 32, 64] {
            for pct in (0..=100).map(Some).chain([None]) {
                let face = Face::Number(
                    Meter {
                        pct,
                        severity: Severity::Normal,
                    },
                    ink,
                );
                rgba.extend_from_slice(face.on_light(false).image(side).rgba());
            }
            for light in [false, true] {
                let meter = Meter {
                    pct: Some(60),
                    severity: Severity::Normal,
                };
                for style in [
                    "device", "halo", "glyph", "classic", "battery", "ring", "number",
                ] {
                    for name in [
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
                        let face = Face::new(meter, style, "#58a6ff", false, Some(symbol(name)));
                        rgba.extend_from_slice(face.on_light(light).image(side).rgba());
                    }
                }
            }
        }
        std::fs::write(path, rgba).unwrap();
    }

    #[test]
    fn separate_foregrounds_preserve_warning_and_idle_colors() {
        for face in ["halo", "device", "number"] {
            for light in [true, false] {
                for side in [16, 20, 24, 28, 32] {
                    for pct in [Some(76), Some(18), Some(8), Some(2), None] {
                        let meter = Meter::from_level(pct, [20, 10, 5]);
                        let paint = |color| {
                            Face::new(meter, face, "#202040", false, Some(symbol("mouse")))
                                .on_light(light)
                                .with_metrics(
                                    side,
                                    Signal::Normal,
                                    crate::shell_tray::canvas::RingMetrics::default()
                                        .with_colors(color, color),
                                )
                        };
                        let default = paint(None);
                        let chosen = paint(Some("#34d4cf"));
                        assert_eq!(
                            default.rgba() != chosen.rgba(),
                            pct == Some(76),
                            "{face} {side} {pct:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn number_face_has_unique_legible_glyphs_at_100_percent_scale() {
        let mut glyphs = HashSet::new();
        for pct in (0..=100).map(Some).chain([None]) {
            let image = Face::Number(
                Meter {
                    pct,
                    severity: Severity::Normal,
                },
                [0; 3],
            )
            .on_light(false)
            .image(16);
            let glyph: Vec<_> = image
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[0] >= 124)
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
        for style in [
            "classic", "battery", "number", "ring", "device", "halo", "glyph",
        ] {
            let sample = preview_meters(DEFAULT_LEVELS, style, "#12fe56", Some(76), None);
            assert_eq!(sample.len(), 1);
            assert_eq!(sample[0].len(), REFERENCE_SIDE * REFERENCE_SIDE * 4);
            assert!(samples.insert(sample[0].clone()));
            if style != "classic" {
                let rgb = [18, 254, 86];
                let [r, g, b] = if style == "number" {
                    rgb
                } else {
                    visible_ink(rgb, true)
                };
                assert!(sample[0].as_chunks::<4>().0.contains(&[r, g, b, 255]));
            }
            let thresholds = preview_meters(DEFAULT_LEVELS, style, "#12fe56", None, None);
            assert_eq!(thresholds.into_iter().collect::<HashSet<_>>().len(), 3);
            let meter = Meter::from_level(Some(100), DEFAULT_LEVELS);
            let native = Face::new(meter, style, "#abcdee", false, Some(DeviceIcon::Mouse))
                .on_light(true)
                .image(REFERENCE_SIDE);
            assert_eq!(native.rgba().len(), 4 * REFERENCE_SIDE * REFERENCE_SIDE);
        }
        assert_eq!(contrast(accent("#000000")), LIGHT);
        assert_eq!(contrast(accent("#ffffff")), DARK);
        assert_eq!(accent("#gggggg"), [34, 197, 94]);
        assert_eq!(visible_ink([255; 3], true), [129; 3]);
        assert_eq!(visible_ink([0; 3], false), [132; 3]);
        for stage in [Severity::Low, Severity::Critical, Severity::Emergency] {
            let ink = warning_ink(stage).unwrap();
            assert_eq!(visible_ink(ink, false), ink);
        }
    }

    #[test]
    fn small_alert_digits_keep_text_contrast_over_custom_plates() {
        for level in [Severity::Low, Severity::Critical, Severity::Emergency] {
            for r in (0..=255).step_by(17) {
                for g in (0..=255).step_by(17) {
                    for b in (0..=255).step_by(17) {
                        let backing = [r, g, b];
                        let ink = alert_text(level, backing);
                        let x = luminance(ink) + 0.05;
                        let y = luminance(backing) + 0.05;
                        assert!(x.max(y) / x.min(y) >= 4.5, "{ink:?} on {backing:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn automatic_ink_separates_the_fill_from_the_rail_and_taskbar() {
        let ratio = |a, b| {
            let x = luminance(a) + 0.05;
            let y = luminance(b) + 0.05;
            x.max(y) / x.min(y)
        };
        for light in [false, true] {
            let surface = if light { [237, 240, 244] } else { [32, 37, 44] };
            for r in (0..=255).step_by(17) {
                for g in (0..=255).step_by(17) {
                    for b in (0..=255).step_by(17) {
                        let ink = visible_ink([r, g, b], light);
                        assert!(ratio(ink, surface) >= 3.0);
                        assert!(ratio(ink, rail(light)) >= 2.3);
                        assert_eq!(visible_ink(ink, light), ink);
                    }
                }
            }
        }
    }
}
