//! The editor, notification area and taskbar all rasterize the same logical
//! layout. Pixels here are straight RGBA; only the Windows window compositor
//! converts to premultiplied BGRA.
mod chart;
mod vector;

use super::{Severity, artwork, dock, icons};
use batteryhub::{
    DeviceIcon,
    monitor::{IconLayer, IconLayout},
};
use std::{f32::consts::TAU, sync::Arc};

type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Composition {
    pub layout: Arc<IconLayout>,
    pub image: Option<Arc<str>>,
    pub icon: DeviceIcon,
    pub name: String,
    pub reading: String,
    pub available: bool,
    pub pct: Option<u8>,
    pub severity: Severity,
    pub charts: std::collections::BTreeMap<u16, Vec<batteryhub::history::ChartPoint>>,
}

#[derive(Clone, Copy)]
struct Region {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Region {
    fn wide(self) -> Self {
        let w = self.w.min((self.h * 4 + 1) / 3);
        let h = self.h.min((self.w * 3 + 2) / 4);
        Self {
            x: self.x + (self.w - w) / 2,
            y: self.y + (self.h - h) / 2,
            w,
            h,
        }
    }

    fn square(self) -> Self {
        let side = self.w.min(self.h);
        Self {
            x: self.x + (self.w - side) / 2,
            y: self.y + (self.h - side) / 2,
            w: side,
            h: side,
        }
    }
}

struct Canvas {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    light: bool,
}

impl Canvas {
    fn ink(&self, layer: &IconLayer, area: Region, severity: Severity) -> Rgb {
        let warning = icons::warning_ink(severity).filter(|_| layer.warning);
        let ink = warning.unwrap_or_else(|| icons::accent(&layer.color));
        match layer.tone.as_deref() {
            Some("adaptive") => icons::visible_ink(ink, self.light),
            Some("foreground") if warning.is_none() => icons::foreground(self.light),
            Some("contrast") if warning.is_none() => {
                // Sample before compositing this layer. A translucent backing
                // also admits the taskbar behind the icon.
                let idx = 4 * ((area.y + area.h / 2) * self.width + area.x + area.w / 2);
                let p = &self.pixels[idx..idx + 4];
                let taskbar = if self.light { [244; 3] } else { [32; 3] };
                icons::contrast(mix(taskbar, [p[0], p[1], p[2]], f32::from(p[3]) / 255.))
            }
            _ => ink,
        }
    }

    fn region(&self, layout: &IconLayout, item: &IconLayer) -> Region {
        // Round shared edges, not widths, so adjacent layers stay flush at
        // fractional DPI and on the small notification icon.
        let axis = |start: u16, size: u16, logical: u16, pixels: usize| {
            let logical = usize::from(logical);
            let edge = |v: usize| (v.min(logical) * pixels + logical / 2) / logical;
            let start = usize::from(start);
            (edge(start), edge(start + usize::from(size)) - edge(start))
        };
        let (x, w) = axis(item.x, item.w, layout.width, self.width);
        let (y, h) = axis(item.y, item.h, layout.height, self.height);
        Region { x, y, w, h }
    }

    fn paint(&mut self, area: Region, opacity: u8, sample: impl Fn(usize, usize) -> [u8; 4]) {
        let opacity = u32::from(opacity.min(100));
        for y in 0..area.h {
            let start = 4 * ((area.y + y) * self.width + area.x);
            let row = &mut self.pixels[start..start + 4 * area.w];
            for (x, dest) in row.chunks_exact_mut(4).enumerate() {
                let src = sample(x, y);
                let alpha = (u32::from(src[3]) * opacity + 50) / 100;
                if alpha == 0 {
                    continue;
                }
                if alpha == 255 || dest[3] == 0 {
                    dest[..3].copy_from_slice(&src[..3]);
                    dest[3] = alpha as u8;
                    continue;
                }
                // Source over, retaining the full alpha product until the
                // final division to preserve colour at translucent edges.
                let front = alpha * 255;
                let back = u32::from(dest[3]) * (255 - alpha);
                let total = front + back;
                for c in 0..3 {
                    dest[c] = ((u32::from(src[c]) * front + u32::from(dest[c]) * back + total / 2)
                        / total) as u8;
                }
                dest[3] = ((total + 127) / 255) as u8;
            }
        }
    }
}

fn pixel([r, g, b]: Rgb, coverage: f32) -> [u8; 4] {
    [r, g, b, (coverage.clamp(0., 1.) * 255.).round() as u8]
}

fn mix(track: Rgb, fill: Rgb, t: f32) -> Rgb {
    if t <= 0. {
        return track;
    }
    if t >= 1. {
        return fill;
    }
    std::array::from_fn(|i| (f32::from(track[i]) * (1. - t) + f32::from(fill[i]) * t).round() as u8)
}

fn gauge_pixel(track: Rgb, opacity: f32, ink: Rgb, t: f32, coverage: f32) -> [u8; 4] {
    let fill = t.clamp(0., 1.);
    let alpha = fill + (1. - fill) * opacity;
    if alpha <= 0. {
        return [0; 4];
    }
    // Interpolate the two coverages, then convert back to straight RGBA.
    // A transparent track must not tint the antialiased end of the fill.
    pixel(
        mix(track, ink, fill / alpha),
        coverage.clamp(0., 1.) * alpha,
    )
}

impl Composition {
    #[cfg(test)]
    pub(super) fn render(&self, width: u32, height: u32) -> Vec<u8> {
        self.render_on(width, height, false)
    }

    pub(crate) fn render_on(&self, width: u32, height: u32, light: bool) -> Vec<u8> {
        if !(1..=4096).contains(&width)
            || !(1..=1024).contains(&height)
            || width * height > 2_097_152
            || self.layout.width == 0
            || self.layout.height == 0
        {
            return Vec::new();
        }
        let mut canvas = Canvas {
            pixels: vec![0; (width * height * 4) as usize],
            width: width as usize,
            height: height as usize,
            light,
        };
        let scale = (width as f32 / f32::from(self.layout.width))
            .min(height as f32 / f32::from(self.layout.height));
        for item in self.layout.items.iter().take(24) {
            let area = canvas.region(&self.layout, item);
            if item.opacity == 0 || area.w == 0 || area.h == 0 {
                continue;
            }
            self.layer(&mut canvas, item, area, scale);
        }
        canvas.pixels
    }

    fn layer(&self, canvas: &mut Canvas, item: &IconLayer, area: Region, scale: f32) {
        let kind = item.kind.as_str();
        let ink = match (self.available, kind, item.tone.as_deref()) {
            (false, "icon", Some("foreground")) => icons::IDLE_SYMBOL,
            (false, "icon", Some("adaptive")) => {
                icons::visible_ink(icons::IDLE_ACCENT, canvas.light)
            }
            _ => canvas.ink(item, area, self.severity),
        };
        let track = |light| {
            if item.track_auto == Some(true) {
                icons::rail(light)
            } else {
                icons::accent(&item.track)
            }
        };
        let opacity = f32::from(item.track_opacity.unwrap_or(100)) / 100.;
        let progress = f32::from(self.pct.unwrap_or(0).min(100)) / 100.;
        let size = (f32::from(item.size) * scale).max(1.);
        match kind {
            "history" => {
                if let Some(style) = &item.chart {
                    let points = self
                        .charts
                        .get(&style.hours)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    canvas.chart(area, item, style, points, ink, scale);
                }
            }
            "icon" | "image" => {
                let area = match item.icon_fit.as_deref() {
                    Some("stretch") => area,
                    Some("wide") => area.wide(),
                    _ => area.square(),
                };
                let image = if kind == "image" {
                    let Some(image) = self
                        .image
                        .as_deref()
                        .and_then(|s| artwork::layer(s, area.w))
                    else {
                        return;
                    };
                    image
                } else {
                    icons::glyph(
                        area.w,
                        area.h,
                        ink,
                        item.icon.unwrap_or(self.icon),
                        item.icon_fit.as_deref() == Some("wide"),
                    )
                };
                let pixels = image.rgba();
                canvas.paint(area, item.opacity, |x, y| {
                    let i = 4 * (y * area.w + x);
                    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
                });
            }
            "name" | "reading" | "text" => {
                let value = match kind {
                    "reading" if !item.percent => {
                        self.reading.strip_suffix('%').unwrap_or(&self.reading)
                    }
                    "reading" => &self.reading,
                    "name" => &self.name,
                    _ => &item.text,
                };
                if value.is_empty() {
                    return;
                }
                let fitted = if item.fit_text == Some(true) {
                    super::lettering::fitted(
                        value,
                        area.w,
                        area.h,
                        super::lettering::Style {
                            family: &item.font,
                            bold: item.bold,
                            size: size.round() as usize,
                            align: &item.align,
                        },
                    )
                } else {
                    None
                };
                let mask = fitted.unwrap_or_else(|| {
                    dock::text_mask(
                        "",
                        value,
                        area.w as i32,
                        area.h as i32,
                        size.round() as i32,
                        0,
                        &item.font,
                        if item.bold { 700 } else { 400 },
                        &item.align,
                    )
                });
                if mask.len() == area.w * area.h {
                    let [r, g, b] = ink;
                    canvas.paint(area, item.opacity, |x, y| [r, g, b, mask[y * area.w + x]]);
                }
            }
            "shape" | "bar" => {
                if let Some(g) = &item.geometry {
                    return canvas.shape(area, item, g, ink, scale);
                }
                let track = track(canvas.light);
                let (cx, cy) = (area.w as f32 * 0.5, area.h as f32 * 0.5);
                let radius = (f32::from(item.radius) * scale).min(cx.min(cy));
                let signals = item.track_auto == Some(true) && kind == "bar";
                let end = if signals && progress > 0. {
                    (progress * area.w as f32).max((area.w as f32 / 14.).max(1.))
                } else {
                    progress * area.w as f32
                };
                // Keep the native device rail's three dots for missing
                // readings and its single warning dot for a measured zero.
                // A wide battery interior gets a dash or a vertical stroke.
                if signals && self.pct.unwrap_or_default() == 0 {
                    let empty = self.pct.is_none();
                    let tint = if empty && !self.available {
                        icons::IDLE_SYMBOL
                    } else {
                        ink
                    };
                    let rail = cx >= 3. * cy;
                    let r = if rail { cy * 0.88 } else { cx.min(cy) * 0.20 };
                    let r = r.max(0.72);
                    canvas.paint(area, item.opacity, |x, y| {
                        let x = (x as f32 + 0.5 - cx).abs();
                        let y = (y as f32 + 0.5 - cy).abs();
                        let distance = match (rail, empty) {
                            (true, true) => x.min((x - cx * 4. / 7.).abs()).hypot(y),
                            (true, false) => x.hypot(y),
                            (false, true) => (x - 0.35 * cx).max(0.).hypot(y),
                            (false, false) => x.hypot((y - 0.74 * cy).max(0.)),
                        };
                        pixel(tint, r + 0.5 - distance)
                    });
                    return;
                }
                canvas.paint(area, item.opacity, |x, y| {
                    let dx = (x as f32 + 0.5 - cx).abs() - cx + radius;
                    let dy = (y as f32 + 0.5 - cy).abs() - cy + radius;
                    let coverage = if dx <= 0. || dy <= 0. {
                        1.
                    } else {
                        radius + 0.5 - dx.hypot(dy)
                    };
                    if kind == "bar" {
                        gauge_pixel(track, opacity, ink, end - x as f32, coverage)
                    } else {
                        pixel(ink, coverage)
                    }
                });
            }
            "ring" => {
                let area = area.square();
                let track = track(canvas.light);
                let radius = area.w as f32 * 0.5;
                let inner = radius - size;
                let signals = item.track_auto == Some(true);
                let (sin, cos) = (progress * TAU).sin_cos();
                canvas.paint(area, item.opacity, |x, y| {
                    let dx = x as f32 + 0.5 - radius;
                    let dy = y as f32 + 0.5 - radius;
                    let distance = dx.hypot(dy);
                    if signals && self.pct.is_none() && inner > 1. && distance < inner {
                        let r = (inner * 0.18).max(0.65);
                        let dash = (dx.abs() - inner * 0.43).max(0.).hypot(dy);
                        if dash < r + 0.5 {
                            return pixel(icons::IDLE_SYMBOL, r + 0.5 - dash);
                        }
                    }
                    let outer = radius + 0.5 - distance;
                    let coverage = if inner > 0. {
                        outer.min(distance - inner + 0.5)
                    } else {
                        outer
                    };
                    // Clockwise from twelve o'clock. Two signed half-planes
                    // give antialiased ends without a per-pixel angle lookup.
                    let end = -cos * dx - sin * dy;
                    let t = if signals && self.pct == Some(0) {
                        let half = size.min(radius) * 0.5;
                        half + 0.5 - dx.hypot(dy + radius - half)
                    } else if progress == 0. {
                        0.
                    } else if progress == 1. {
                        1.
                    } else if progress <= 0.5 {
                        dx.min(end) + 0.5
                    } else {
                        dx.max(end) + 0.5
                    };
                    gauge_pixel(track, opacity, ink, t, coverage)
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: &str) -> Composition {
        let mut layout = dock::example_layout(64, 64, kind);
        let item = &mut Arc::make_mut(&mut layout).items[0];
        item.x = 0;
        item.y = 0;
        item.w = 64;
        item.h = 64;
        item.opacity = 100;
        item.color = "#ff0000".into();
        item.track = "#0000ff".into();
        item.size = 8;
        Composition {
            layout,
            image: None,
            icon: DeviceIcon::Mouse,
            name: "Desk".into(),
            reading: "25%".into(),
            available: true,
            pct: Some(25),
            severity: Severity::Normal,
            charts: Default::default(),
        }
    }

    fn first(c: &mut Composition) -> &mut IconLayer {
        &mut Arc::make_mut(&mut c.layout).items[0]
    }

    fn at(pixels: &[u8], x: usize, y: usize) -> &[u8] {
        let offset = (64 * y + x) * 4;
        &pixels[offset..offset + 4]
    }

    #[test]
    fn history_modes_respect_breaks_charge_color_and_missing_samples() {
        use batteryhub::{history::ChartPoint, monitor::ChartStyle};
        let mut c = sample("history");
        first(&mut c).chart = Some(ChartStyle {
            hours: 24,
            mode: "line".into(),
            auto: false,
            grid: false,
            dots: false,
            charging: "#00ff00".into(),
            width: 3,
        });
        let empty = c.render(64, 64);
        assert!(at(&empty, 32, 32)[3] > 0);
        assert_eq!(at(&empty, 10, 32), [0; 4]);
        let values = [
            (0, 40, false, false),
            (2400, 25, false, false),
            (7600, 25, true, true),
            (10000, 65, true, false),
        ];
        let points = values
            .iter()
            .map(|&(at, percent, charging, gap)| ChartPoint {
                at,
                percent,
                charging,
                gap,
            })
            .collect();
        c.charts.insert(24, points);
        let mut results = std::collections::HashSet::new();
        for mode in ["line", "area", "step", "bars"] {
            first(&mut c).chart.as_mut().unwrap().mode = mode.to_owned();
            assert!(c.layout.valid(false));
            let pixels = c.render(64, 64);
            assert!(pixels.chunks_exact(4).any(|p| p == [255, 0, 0, 255]));
            assert!(pixels.chunks_exact(4).any(|p| p == [0, 255, 0, 255]));
            for x in 24..40 {
                assert!(
                    (0..64).all(|y| at(&pixels, x, y) == [0; 4]),
                    "bridged gap in {mode}"
                );
            }
            assert!(results.insert(pixels));
            for side in [16, 20, 24, 28, 32, 96, 128] {
                assert!(c.render(side, side).chunks_exact(4).any(|p| p[3] > 80));
            }
        }
        first(&mut c).chart.as_mut().unwrap().hours = 6;
        assert_eq!(c.render(64, 64), empty);
    }

    #[test]
    fn shape_catalog_has_distinct_visible_symbols_and_handles_fractional_dpi() {
        use batteryhub::monitor::{Geometry, shapes};
        let mut c = sample("shape");
        let mut images = std::collections::HashSet::new();
        for (kind, spec) in shapes() {
            let item = first(&mut c);
            item.w = 58;
            item.h = 42;
            item.radius = 5;
            item.geometry = Some(Geometry {
                kind: kind.clone(),
                width: if spec.open { 5 } else { 0 },
                ..Default::default()
            });
            assert!(c.layout.valid(false), "{kind}");
            assert!(images.insert(c.render(64, 64)), "duplicate shape {kind}");
            for side in [16, 20, 24, 32, 64, 80, 96] {
                let pixels = c.render(side, side);
                assert!(
                    pixels.chunks_exact(4).any(|p| p[3] > 64),
                    "{kind} at {side}px"
                );
                assert_eq!(&pixels[pixels.len() - 4..], &[0; 4]);
            }
        }
    }

    #[test]
    fn custom_polygons_rotate_and_strokes_preserve_holes_colour_and_opacity() {
        use batteryhub::monitor::Geometry;
        let mut c = sample("shape");
        first(&mut c).geometry = Some(Geometry {
            kind: "custom".into(),
            vertices: Some(vec![[0, 0], [100, 0], [0, 100]]),
            width: 6,
            stroke: "#0033ff".into(),
            ..Default::default()
        });
        let data = c.render(64, 64);
        assert_eq!(at(&data, 15, 3), [0, 51, 255, 255]);
        assert_eq!(at(&data, 15, 15), [255, 0, 0, 255]);
        assert_eq!(at(&data, 48, 48), [0; 4]);
        let layer = first(&mut c);
        layer.opacity = 60;
        let g = layer.geometry.as_mut().unwrap();
        g.turn = 2;
        g.hollow = true;
        let data = c.render(64, 64);
        assert_eq!(at(&data, 15, 3), [0; 4]);
        assert_eq!(at(&data, 48, 48), [0; 4]);
        assert_eq!(at(&data, 48, 61), [255, 0, 0, 153]);
    }

    #[test]
    fn dimensions_are_bounded_before_allocation_and_blank_drafts_are_transparent() {
        let mut c = sample("image");
        for (w, h) in [(0, 8), (64, 0), (1, 1025), (4096, 1024), (u32::MAX, 2)] {
            assert!(c.render(w, h).is_empty());
        }
        assert_eq!(c.render(64, 64), vec![0; 64 * 64 * 4]);
        Arc::make_mut(&mut c.layout).items.clear();
        assert_eq!(c.render(2560, 384).len(), 2560 * 384 * 4);
        assert_eq!(c.render(16, 16), vec![0; 16 * 16 * 4]);
    }

    #[test]
    fn ordered_layers_use_straight_alpha_and_fractional_dpi_edges_match() {
        let mut c = sample("shape");
        first(&mut c).opacity = 50;
        let mut blue = c.layout.items[0].clone();
        blue.id = "second".into();
        blue.x = 27;
        blue.w = 37;
        blue.color = "#0000ff".into();
        Arc::make_mut(&mut c.layout).items.push(blue);
        let rgba = c.render(64, 64);
        assert_eq!(at(&rgba, 26, 32), [255, 0, 0, 128]);
        assert_eq!(at(&rgba, 27, 32), [85, 0, 170, 192]);
        first(&mut c).w = 27;
        for side in [16, 20, 24, 32, 64, 80, 96, 112, 128] {
            assert!(c.render(side, side).chunks_exact(4).all(|p| p[3] == 128));
        }
    }

    #[test]
    fn transparent_uploaded_art_is_centered_without_offline_or_warning_overlays() {
        let mut c = sample("image");
        c.image = Some("aabbcc80".repeat(64 * 64).into());
        c.severity = Severity::Emergency;
        c.pct = None;
        let item = first(&mut c);
        item.h = 32;
        item.warning = true;
        item.opacity = 50;
        let rgba = c.render(64, 64);
        assert_eq!(at(&rgba, 15, 16), [0; 4]);
        assert_eq!(at(&rgba, 16, 16), [170, 187, 204, 64]);
        assert_eq!(at(&rgba, 40, 24), [170, 187, 204, 64]);
        assert_eq!(at(&rgba, 48, 16), [0; 4]);
    }

    #[test]
    fn adaptive_colors_and_contrast_apply_per_layer_without_recoloring_literal_ink() {
        let mut c = sample("shape");
        assert_eq!(c.render(64, 64), c.render_on(64, 64, true));
        first(&mut c).tone = Some("foreground".into());
        for light in [true, false] {
            let pixels = c.render_on(64, 64, light);
            assert_eq!(&at(&pixels, 30, 30)[..3], &icons::foreground(light));
        }
        first(&mut c).color = "#ffffff".into();
        first(&mut c).tone = Some("adaptive".into());
        assert_eq!(at(&c.render_on(64, 64, true), 30, 30), [129, 129, 129, 255]);
        assert_eq!(at(&c.render(64, 64), 30, 30), [255; 4]);
        let mut overlay = first(&mut c).clone();
        overlay.id = "contrast".into();
        overlay.w = 32;
        overlay.tone = Some("contrast".into());
        first(&mut c).tone = None;
        Arc::make_mut(&mut c.layout).items.push(overlay);
        for (base, expected) in [
            ("#ffffff", [15, 21, 32, 255]),
            ("#000000", [252, 253, 255, 255]),
        ] {
            first(&mut c).color = base.into();
            for light in [true, false] {
                assert_eq!(at(&c.render_on(64, 64, light), 15, 32), expected);
            }
        }
        first(&mut c).opacity = 5;
        assert_ne!(
            at(&c.render_on(64, 64, true), 15, 32),
            at(&c.render(64, 64), 15, 32)
        );
        first(&mut c).opacity = 100;
        first(&mut c).warning = true;
        c.severity = Severity::Low;
        assert_eq!(at(&c.render(64, 64), 40, 32), [251, 197, 44, 255]);
        assert_eq!(at(&c.render(64, 64), 15, 32), [15, 21, 32, 255]);
    }

    #[test]
    fn translucent_tracks_preserve_fill_alpha_at_the_join_and_follow_the_shell() {
        let mut c = sample("bar");
        first(&mut c).track_opacity = Some(0);
        c.pct = Some(40);
        let pixels = c.render(64, 64);
        assert_eq!(at(&pixels, 24, 32), [255, 0, 0, 255]);
        assert_eq!(at(&pixels, 25, 32), [255, 0, 0, 153]);
        assert_eq!(at(&pixels, 26, 32), [0; 4]);
        first(&mut c).track_opacity = Some(25);
        first(&mut c).track_auto = Some(true);
        for light in [true, false] {
            let pixels = c.render_on(64, 64, light);
            assert_eq!(at(&pixels, 26, 32)[3], 64);
            assert_eq!(&at(&pixels, 26, 32)[..3], &icons::rail(light));
            assert_eq!(at(&pixels, 24, 32), [255, 0, 0, 255]);
        }
        first(&mut c).kind = "ring".into();
        let ring = c.render(64, 64);
        assert_eq!(at(&ring, 51, 12), [255, 0, 0, 255]);
        assert_eq!(at(&ring, 12, 12)[3], 64);
    }

    #[test]
    fn splitting_the_device_preset_preserves_the_mark_and_its_clearance() {
        let mut c = sample("icon");
        let mark = first(&mut c);
        mark.h = 48;
        mark.tone = Some("foreground".into());
        mark.icon_fit = Some("wide".into());
        let mut bar = sample("bar").layout.items[0].clone();
        bar.id = "rail".into();
        (bar.x, bar.y, bar.w, bar.h, bar.radius) = (4, 56, 56, 8, 4);
        bar.track_auto = Some(true);
        Arc::make_mut(&mut c.layout).items.push(bar);
        let meter = crate::shell_tray::Meter {
            pct: c.pct,
            severity: c.severity,
        };
        for kind in [
            "mouse",
            "keyboard",
            "microphone",
            "headset",
            "gamepad",
            "speaker",
            "phone",
            "laptop",
            "tablet",
            "battery",
        ] {
            c.icon = icons::symbol(kind);
            for light in [true, false] {
                let face = icons::Face::Device(meter, [255, 0, 0], c.icon);
                for side in [16, 20, 24, 28, 32, 40, 48, 64] {
                    let pixels = c.render_on(side, side, light);
                    let live = face.on_light(light).image(side as usize);
                    let top = (side * side * 3) as usize;
                    let gap = (side * ((side * 7 + 4) / 8) * 4) as usize;
                    assert!(pixels[..top] == live.rgba()[..top], "{kind} at {side}");
                    assert!(
                        pixels[top..gap].iter().all(|b| *b == 0),
                        "{kind} gap at {side}"
                    );
                    assert!(pixels[gap..].chunks_exact(4).any(|px| px[3] > 127));
                }
            }
        }
    }

    #[test]
    fn unavailable_samples_differ_from_zero_and_keep_literal_artwork() {
        for tone in ["foreground", "adaptive"] {
            let mut c = sample("icon");
            first(&mut c).tone = Some(tone.into());
            let normal = c.render(64, 64);
            c.pct = None;
            assert_eq!(normal, c.render(64, 64), "online named level");
            c.available = false;
            assert_ne!(normal, c.render(64, 64));
            first(&mut c).tone = None;
            let literal = c.render(64, 64);
            c.available = true;
            assert_eq!(literal, c.render(64, 64));
        }
        for (kind, height) in [("bar", 8), ("bar", 40), ("ring", 64)] {
            let mut c = sample(kind);
            first(&mut c).track_auto = Some(true);
            first(&mut c).h = height;
            for side in [16, 20, 24, 32, 48, 64] {
                let mut results = std::collections::HashSet::new();
                for pct in [None, Some(0), Some(1), Some(100)] {
                    c.pct = pct;
                    c.available = pct.is_some();
                    let px = c.render(side, side);
                    assert!(px.chunks_exact(4).any(|p| p[3] > 0));
                    assert!(results.insert(px), "{kind} {height} {side} {pct:?}");
                }
            }
        }
    }

    #[test]
    fn progress_is_clockwise_and_unknown_levels_leave_only_the_track() {
        let mut c = sample("ring");
        let rgba = c.render(64, 64);
        assert_eq!(at(&rgba, 51, 12), [255, 0, 0, 255]);
        assert_eq!(at(&rgba, 51, 51), [0, 0, 255, 255]);
        assert_eq!(at(&rgba, 12, 12), [0, 0, 255, 255]);
        assert_eq!(at(&rgba, 32, 32), [0; 4]);
        c.pct = Some(75);
        let rgba = c.render(64, 64);
        assert_eq!(at(&rgba, 12, 51), [255, 0, 0, 255]);
        assert_eq!(at(&rgba, 12, 12), [0, 0, 255, 255]);
        c.pct = None;
        assert_eq!(at(&c.render(64, 64), 51, 12), [0, 0, 255, 255]);
        first(&mut c).kind = "bar".into();
        first(&mut c).radius = 8;
        assert_eq!(at(&c.render(64, 64), 12, 12), [0, 0, 255, 255]);
        c.pct = Some(25);
        let rgba = c.render(64, 64);
        assert_eq!(at(&rgba, 15, 32), [255, 0, 0, 255]);
        assert_eq!(at(&rgba, 16, 32), [0, 0, 255, 255]);
        assert_eq!(at(&rgba, 0, 0), [0; 4]);
    }

    #[test]
    fn glyph_override_and_opt_in_warning_colours_are_independent() {
        let mut c = sample("icon");
        c.severity = Severity::Critical;
        first(&mut c).color = "#ffffff".into();
        let mouse = c.render(64, 64);
        assert!(mouse.chunks_exact(4).any(|p| p == [255; 4]));
        let zoom = c.render(192, 192);
        assert!(zoom.chunks_exact(4).any(|p| (1..255).contains(&p[3])));
        assert!(zoom.chunks_exact(4).any(|p| p == [255; 4]));
        first(&mut c).icon = Some(DeviceIcon::Keyboard);
        let keyboard = c.render(64, 64);
        assert_ne!(keyboard, mouse);
        first(&mut c).warning = true;
        let warning = c.render(64, 64);
        assert!(warning.chunks_exact(4).any(|p| p == [255, 126, 44, 255]));
        assert!(
            warning
                .chunks_exact(4)
                .zip(keyboard.chunks_exact(4))
                .all(|(a, b)| a[3] == b[3])
        );
    }

    #[test]
    fn gdi_renders_aligned_text_and_only_strips_an_actual_percent_suffix() {
        let mut c = sample("reading");
        first(&mut c).size = 16;
        first(&mut c).align = "left".into();
        let full = c.render(64, 64);
        first(&mut c).percent = false;
        let digits = c.render(64, 64);
        assert_ne!(digits, full);
        first(&mut c).kind = "text".into();
        first(&mut c).text = "25".into();
        assert_eq!(digits, c.render(64, 64));
        first(&mut c).align = "right".into();
        let aligned = c.render(64, 64);
        let first_x = |pixels: &[u8]| {
            pixels
                .chunks_exact(4)
                .enumerate()
                .filter_map(|(i, p)| (p[3] > 0).then_some(i % 64))
                .min()
                .unwrap()
        };
        assert!(first_x(&aligned) > first_x(&digits));
        first(&mut c).kind = "reading".into();
        c.reading = "Low".into();
        c.pct = None;
        let level = c.render(64, 64);
        first(&mut c).percent = true;
        assert_eq!(level, c.render(64, 64));
        first(&mut c).kind = "name".into();
        assert_ne!(level, c.render(64, 64));
    }
}
