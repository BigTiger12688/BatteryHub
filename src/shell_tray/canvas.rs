//! The editor, notification area and taskbar all rasterize the same logical
//! layout. Pixels here are straight RGBA; only the Windows window compositor
//! converts to premultiplied BGRA.
mod chart;
mod gauge;
pub(super) use gauge::{HALO_WIDTH, device_rail};
mod vector;

use super::{Severity, artwork, dock, icons, optical};
use batteryhub::{
    DeviceIcon,
    monitor::{IconLayer, IconLayout},
};
use std::sync::Arc;

type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Composition {
    pub layout: Arc<IconLayout>,
    pub image: Option<Arc<str>>,
    pub icon: DeviceIcon,
    pub name: String,
    pub reading: String,
    pub available: bool,
    pub(crate) signal: icons::Signal,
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

    fn contains_centre(self, area: Self) -> bool {
        (self.x..self.x + self.w).contains(&(area.x + area.w / 2))
            && (self.y..self.y + self.h).contains(&(area.y + area.h / 2))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RingMetrics {
    pub symbol_color: Option<Rgb>,
    pub digit_color: Option<Rgb>,
    pub width: u8,
    pub stroke: u8,
    pub rounded: bool,
    pub weight: u8,
    pub symbol: u8,
    pub track: u8,
}

impl Default for RingMetrics {
    fn default() -> Self {
        Self {
            symbol_color: None,
            digit_color: None,
            width: HALO_WIDTH,
            stroke: 100,
            rounded: true,
            weight: 100,
            symbol: 100,
            track: 25,
        }
    }
}

impl RingMetrics {
    pub(crate) fn with_colors(mut self, symbol: Option<&str>, digits: Option<&str>) -> Self {
        self.symbol_color = symbol.map(icons::accent);
        self.digit_color = digits.map(icons::accent);
        self
    }

    pub(super) fn symbol_ink(self, meter: super::Meter, ink: Rgb, light: bool) -> Rgb {
        if meter.severity != Severity::Normal {
            ink
        } else if meter.pct.is_none() {
            icons::IDLE_SYMBOL
        } else {
            self.symbol_color.map_or_else(
                || icons::foreground(light),
                |c| icons::visible_ink(c, light),
            )
        }
    }

    pub(crate) fn from_settings(s: &batteryhub::monitor::Settings, dock: bool) -> Self {
        if dock {
            // Keep custom percentages from the original 7-unit control exact
            // until the user chooses an absolute width.
            let legacy = s.dock_ring_width.is_none() && s.dock_ring_weight != 100;
            Self {
                symbol_color: None,
                digit_color: None,
                weight: if legacy { s.dock_ring_weight } else { 100 },
                stroke: s.dock_symbol_weight,
                rounded: s.dock_rounded_icons,
                symbol: s.dock_ring_symbol,
                track: s.dock_ring_track,
                width: s
                    .dock_ring_width
                    .unwrap_or(if legacy { 7 } else { HALO_WIDTH }),
            }
        } else {
            Self {
                width: s.tray_ring_width,
                stroke: s.tray_symbol_weight,
                rounded: s.tray_rounded_icons,
                ..Self::default()
            }
        }
    }
}

// Keep the traditional 7-unit clearance for non-optical layouts.
// Moving the pen control must not change the size of the symbol.
pub(super) fn halo_inset(side: usize, margin: usize) -> usize {
    let inset = (side * margin + 3200) / 6400;
    let clearance = (side * 7).div_ceil(64) + 1;
    let inset = if margin >= 1000 {
        inset.max(clearance)
    } else {
        inset
    };
    inset.min(side.saturating_sub(1) / 2)
}

// Use the same source-over compositing as two editable layers. At
// fractional DPI the antialiased ring can enter a corner of the icon box.
pub(super) fn halo(
    side: usize,
    meter: super::Meter,
    ink: Rgb,
    kind: DeviceIcon,
    light: bool,
    signal: icons::Signal,
    metrics: RingMetrics,
) -> super::Image<'static> {
    let mut canvas = Canvas {
        pixels: vec![0; side * side * 4],
        width: side,
        height: side,
        light,
    };
    let full = Region {
        x: 0,
        y: 0,
        w: side,
        h: side,
    };
    canvas.paint(
        full,
        100,
        gauge::device_ring(side, f32::from(metrics.width), meter, ink, light, metrics),
    );
    // A 16px ring has 2.5px nominal insets. Unequal rounding would
    // make an off-centre 11px symbol.
    let margin = (6400 - 44 * usize::from(metrics.symbol.min(110))) / 2;
    let compact = optical::supported(side) && metrics.rounded && metrics.symbol == 100;
    let start = if compact {
        optical::inset(side)
    } else {
        halo_inset(side, margin)
    };
    let size = side - 2 * start;
    let main = metrics.symbol_ink(meter, ink, light);
    let body = if compact {
        icons::rounded_preset(
            side,
            (size, size),
            main,
            kind,
            signal,
            light,
            metrics.stroke,
        )
    } else {
        icons::emblem(
            size,
            size,
            main,
            kind,
            signal,
            light,
            (metrics.stroke, metrics.rounded),
        )
    };
    canvas.paint(
        Region {
            x: start,
            y: start,
            w: size,
            h: size,
        },
        100,
        |x, y| {
            let i = (y * size + x) * 4;
            let p = body.rgba();
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        },
    );
    super::Image::new_owned(canvas.pixels, side as u32, side as u32)
}

impl Canvas {
    fn backing(&self, area: Region) -> Rgb {
        // Sample before compositing this layer. A translucent backing
        // also admits the taskbar behind the icon.
        let idx = 4 * ((area.y + area.h / 2) * self.width + area.x + area.w / 2);
        let p = &self.pixels[idx..idx + 4];
        let taskbar = if self.light { [244; 3] } else { [32; 3] };
        mix(taskbar, [p[0], p[1], p[2]], f32::from(p[3]) / 255.)
    }

    fn ink(&self, layer: &IconLayer, area: Region, severity: Severity) -> Rgb {
        let warning = icons::warning_ink(severity).filter(|_| layer.warning);
        if let Some(tint) = warning {
            if matches!(layer.kind.as_str(), "reading" | "name" | "text") {
                return icons::alert_text(severity, self.backing(area));
            }
            if matches!(layer.tone.as_deref(), Some("adaptive" | "foreground")) {
                return icons::warning_stroke(severity, self.light).unwrap_or(tint);
            }
        }
        let ink = warning.unwrap_or_else(|| icons::accent(&layer.color));
        match layer.tone.as_deref() {
            Some("adaptive") => icons::visible_ink(ink, self.light),
            Some("foreground") if warning.is_none() => icons::foreground(self.light),
            Some("contrast") if warning.is_none() => icons::contrast(self.backing(area)),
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
            for (x, dest) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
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
                let mut area = match item.icon_fit.as_deref() {
                    Some("stretch") => area,
                    Some("wide") => area.wide(),
                    _ => area.square(),
                };
                // Share the preset pen only for unmodified symbol bounds.
                let preset = if kind == "icon"
                    && !item.pixel
                    && item.rounded_icon == Some(true)
                    && canvas.width == canvas.height
                    && (self.layout.width, self.layout.height) == (64, 64)
                {
                    if optical::supported(canvas.width)
                        && self
                            .layout
                            .items
                            .iter()
                            .any(|ring| gauge::compact_pair(ring, item))
                    {
                        let inset = optical::inset(canvas.width);
                        let inner = canvas.width - 2 * inset;
                        area = Region {
                            x: inset,
                            y: inset,
                            w: inner,
                            h: inner,
                        };
                        Some(self.signal)
                    } else if item.icon_fit.as_deref() == Some("wide")
                        && matches!(item.tone.as_deref(), Some("foreground" | "adaptive"))
                        && (item.x, item.y, item.w, item.h) == (0, 0, 64, 48)
                        && self.layout.items.iter().any(|g| {
                            g.kind == "bar"
                                && g.track_auto == Some(true)
                                && g.opacity > 0
                                && g.tone.as_deref() == Some("adaptive")
                        })
                    {
                        Some(self.signal)
                    } else if (item.x, item.y, item.w, item.h) == (0, 0, 64, 64)
                        && item.icon_fit.is_none()
                        && item.tone.as_deref() == Some("adaptive")
                    {
                        Some(icons::Signal::Normal)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let image = if let Some(signal) = preset {
                    icons::rounded_preset(
                        canvas.width,
                        (area.w, area.h),
                        ink,
                        item.icon.unwrap_or(self.icon),
                        signal,
                        canvas.light,
                        item.icon_weight.unwrap_or(100),
                    )
                } else if kind == "image" {
                    let Some(image) = self
                        .image
                        .as_deref()
                        .and_then(|s| artwork::layer(s, area.w))
                    else {
                        return;
                    };
                    image
                } else if item.pixel {
                    icons::pixel::tinted(area.w, area.h, item.icon.unwrap_or(self.icon), ink)
                } else if matches!(item.tone.as_deref(), Some("foreground" | "adaptive"))
                    && self.layout.items.iter().any(|g| {
                        g.track_auto == Some(true)
                            && g.tone.as_deref() == Some("adaptive")
                            && g.opacity > 0
                            && ((g.kind == "bar" && item.icon_fit.as_deref() == Some("wide"))
                                || (g.kind == "ring" && gauge::centred_icon(g, item)))
                    })
                {
                    // Preserve the logical centre for the stock, full-canvas
                    // ring. Independently placed layers keep their own edges.
                    if self.layout.width == self.layout.height
                        && canvas.width == canvas.height
                        && item.w == item.h
                        && u32::from(item.x) * 2 + u32::from(item.w) == u32::from(self.layout.width)
                        && item.x == item.y
                        && self.layout.items.iter().any(|ring| {
                            ring.kind == "ring"
                                && ring.w == self.layout.width
                                && gauge::centred_icon(ring, item)
                        })
                    {
                        let inset = halo_inset(
                            canvas.width,
                            usize::from(item.x) * 6400 / usize::from(self.layout.width).max(1),
                        );
                        let side = canvas.width - 2 * inset;
                        area = Region {
                            x: inset,
                            y: inset,
                            w: side,
                            h: side,
                        };
                    }
                    icons::emblem(
                        area.w,
                        area.h,
                        ink,
                        item.icon.unwrap_or(self.icon),
                        self.signal,
                        canvas.light,
                        (
                            item.icon_weight.unwrap_or(100),
                            item.rounded_icon.unwrap_or(false),
                        ),
                    )
                } else if item.rounded_icon == Some(true)
                    || item.icon_weight.is_some_and(|w| w != 100)
                {
                    icons::emblem(
                        area.w,
                        area.h,
                        ink,
                        item.icon.unwrap_or(self.icon),
                        icons::Signal::Normal,
                        canvas.light,
                        (
                            item.icon_weight.unwrap_or(100),
                            item.rounded_icon.unwrap_or(false),
                        ),
                    )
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
                let style = super::lettering::Style {
                    family: &item.font,
                    bold: item.bold,
                    size: size.round() as usize,
                    align: &item.align,
                };
                let tiny = canvas.width <= 24 && canvas.height <= 24;
                let fitted_tray = item.fit_text == Some(true) && canvas.width == canvas.height;
                let compact = if kind == "reading" && (tiny || fitted_tray) {
                    super::lettering::compact(value, area.w, area.h, canvas.width, &style)
                } else {
                    None
                };
                let fitted = compact.or_else(|| {
                    if item.fit_text == Some(true) {
                        super::lettering::fitted(value, area.w, area.h, style)
                    } else {
                        None
                    }
                });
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
            "bar" | "ring" => self.gauge(canvas, item, area, ink, scale),
            "shape" => {
                if let Some(g) = &item.geometry {
                    return canvas.shape(area, item, g, ink, scale);
                }
                let (cx, cy) = (area.w as f32 * 0.5, area.h as f32 * 0.5);
                let radius = (f32::from(item.radius) * scale).min(cx.min(cy));
                canvas.paint(area, item.opacity, |x, y| {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    pixel(ink, gauge::rounded_coverage(dx, dy, cx, cy, radius))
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
            signal: icons::Signal::Normal,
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

    fn custom_ring() -> Composition {
        let mut c = sample("shape");
        let layers = &mut Arc::make_mut(&mut c.layout).items;
        let shape = &mut layers[0];
        shape.radius = 32;
        shape.color = "#172435".into();
        let mut ring = shape.clone();
        ring.id = "gauge".into();
        ring.kind = "ring".into();
        ring.x = 1;
        ring.y = 1;
        ring.w = 62;
        ring.h = 62;
        ring.size = 5;
        ring.color = "#523c96".into();
        ring.track = "#485366".into();
        let mut value = shape.clone();
        value.id = "value".into();
        value.kind = "reading".into();
        value.x = 6;
        value.y = 12;
        value.w = 52;
        value.h = 40;
        value.size = 29;
        value.color = "#f5f8ff".into();
        value.percent = false;
        layers.extend([ring, value]);
        c
    }

    #[test]
    fn number_plate_and_fitted_reading_keep_matching_clear_digits_across_dpi() {
        use crate::shell_tray::Meter;
        // The stock editable number template is a 56x54 reading on a 64x64 plate.
        let mut c = sample("reading");
        let item = first(&mut c);
        item.x = 4;
        item.y = 5;
        item.w = 56;
        item.h = 54;
        item.size = 62;
        item.percent = false;
        item.fit_text = Some(true);
        let ink = [88, 166, 255];
        let paper = icons::contrast(ink);
        for side in [16, 20, 24, 28, 32, 40, 48, 64] {
            let mut seen = std::collections::HashSet::new();
            for pct in 0..=100 {
                c.reading = format!("{pct}%");
                c.pct = Some(pct);
                let template = c.render(side as u32, side as u32);
                let mask: Vec<_> = template.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
                assert!(
                    seen.insert(mask.iter().map(|a| *a >= 128).collect::<Vec<_>>()),
                    "ambiguous {pct} at {side}px"
                );
                let meter = Meter {
                    pct: Some(pct),
                    severity: Severity::Normal,
                };
                let tray = icons::Face::Number(meter, ink).on_light(true).image(side);
                let mut used = vec![false; side];
                for (i, &alpha) in mask.iter().enumerate() {
                    if alpha == 0 {
                        continue;
                    }
                    let (x, y) = (i % side, i / side);
                    used[x] = true;
                    assert!(
                        x > 0 && x + 1 < side && y >= side / 6 && y < side - side / 6,
                        "clipped {pct} at {side}px ({x},{y})"
                    );
                    let a = u32::from(alpha);
                    let expected =
                        (a * u32::from(paper[0]) + (255 - a) * u32::from(ink[0]) + 127) / 255;
                    assert_eq!(
                        tray.rgba()[4 * i],
                        expected as u8,
                        "{pct} at {side}px ({x},{y})"
                    );
                }
                let groups = used.chunk_by(|a, b| a == b).filter(|cols| cols[0]).count();
                assert_eq!(
                    groups,
                    pct.to_string().len(),
                    "touching digits at {pct} on {side}px"
                );
                if side == 16 && pct == 54 {
                    assert!(!used[1] && !used[14]);
                    assert!(
                        mask.iter().any(|&a| (32..224).contains(&a)),
                        "jagged corners"
                    );
                }
            }
        }
    }

    #[test]
    fn notification_ring_keeps_distinct_sharp_values_and_status_at_fractional_dpi() {
        let mut c = custom_ring();
        for side in [16, 20, 24] {
            let mut seen = std::collections::HashSet::new();
            for value in 0..103 {
                c.available = value <= 100;
                c.pct = c.available.then_some(value);
                c.reading = match value {
                    101 => "×".into(),
                    102 => "—".into(),
                    n => format!("{n}%"),
                };
                let image = c.render(side, side);
                let white = image
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[0] >= 220)
                    .collect::<Vec<_>>();
                let strokes = white.iter().filter(|&&ink| ink).count();
                assert!(strokes >= 8, "{side} px, {}: {strokes}", c.reading);
                if value == 100 {
                    assert!(strokes >= 24);
                    let rows = white
                        .chunks_exact(side as usize)
                        .filter(|row| row.contains(&true))
                        .count();
                    assert!(rows >= 7);
                }
                assert!(seen.insert(white), "duplicate {} at {side} px", c.reading);
                assert_eq!(c.render_on(side, side, true), image);
            }
        }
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
                bridge: false,
            })
            .collect();
        c.charts.insert(24, points);
        let mut results = std::collections::HashSet::new();
        for mode in ["line", "area", "step", "bars"] {
            first(&mut c).chart.as_mut().unwrap().mode = mode.to_owned();
            assert!(c.layout.valid(false));
            let pixels = c.render(64, 64);
            assert!(pixels.as_chunks::<4>().0.contains(&[255, 0, 0, 255]));
            assert!(pixels.as_chunks::<4>().0.contains(&[0, 255, 0, 255]));
            for x in 24..40 {
                assert!(
                    (0..64).all(|y| at(&pixels, x, y) == [0; 4]),
                    "bridged gap in {mode}"
                );
            }
            assert!(results.insert(pixels));
            for side in [16, 20, 24, 28, 32, 96, 128] {
                assert!(
                    c.render(side, side)
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] > 80)
                );
            }
        }
        first(&mut c).chart.as_mut().unwrap().hours = 6;
        assert_eq!(c.render(64, 64), empty);
    }

    #[test]
    fn history_guides_are_dashed_and_never_fill_missing_or_narrow_spans() {
        use batteryhub::{history::ChartPoint, monitor::ChartStyle};
        let mut c = sample("history");
        first(&mut c).chart = Some(ChartStyle {
            hours: 24,
            mode: "area".into(),
            auto: false,
            grid: false,
            dots: false,
            charging: String::new(),
            width: 2,
        });
        let point = |at, gap, bridge| ChartPoint {
            at,
            percent: 50,
            charging: false,
            gap,
            bridge,
        };
        c.charts.insert(
            24,
            vec![
                point(0, false, false),
                point(6000, true, true),
                point(6200, false, false),
                point(10000, true, false),
            ],
        );
        for mode in ["line", "area", "step", "bars"] {
            first(&mut c).chart.as_mut().unwrap().mode = mode.into();
            let pixels = c.render(64, 64);
            let ink = (6..34).filter(|&x| at(&pixels, x, 32)[3] > 0).count();
            if mode == "bars" {
                assert_eq!(ink, 0);
            } else {
                assert!((1..28).contains(&ink));
                assert!((0..64).all(|x| at(&pixels, x, 44)[3] == 0));
            }
            assert!((46..56).all(|x| at(&pixels, x, 32)[3] == 0));
            assert!(at(&pixels, 38, 32)[3] > 0);
        }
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
                    pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 64),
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
            assert!(
                c.render(side, side)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 128)
            );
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
        assert_eq!(at(&c.render(64, 64), 40, 32), [255, 222, 0, 255]);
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
        mark.warning = true;
        mark.rounded_icon = Some(true);
        mark.icon_fit = Some("wide".into());
        let mut bar = sample("bar").layout.items[0].clone();
        bar.id = "rail".into();
        (bar.x, bar.y, bar.w, bar.h, bar.radius) = (4, 56, 56, 8, 4);
        bar.track_auto = Some(true);
        bar.warning = true;
        bar.tone = Some("adaptive".into());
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
                        pixels[gap..]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(live.rgba()[gap..].as_chunks::<4>().0)
                            .all(|(a, b)| a == b || (a[3] == 0 && b[3] == 0)),
                        "{kind} rail at {side}"
                    );
                    assert!(
                        pixels[top..gap].iter().all(|b| *b == 0),
                        "{kind} gap at {side}"
                    );
                    assert!(
                        pixels[gap..]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|px| px[3] > 127)
                    );
                }
            }
        }
    }

    #[test]
    fn explicit_track_alpha_survives_preset_fast_paths() {
        for kind in ["ring", "bar"] {
            let mut c = sample(kind);
            c.pct = Some(25);
            let layer = first(&mut c);
            layer.size = 4;
            layer.warning = true;
            layer.track_auto = Some(true);
            layer.tone = Some("adaptive".into());
            if kind == "ring" {
                let mut mark = sample("icon").layout.items[0].clone();
                (mark.x, mark.y, mark.w, mark.h) = (10, 10, 44, 44);
                mark.tone = Some("foreground".into());
                mark.warning = true;
                mark.rounded_icon = Some(true);
                Arc::make_mut(&mut c.layout).items.push(mark);
            } else {
                layer.h = 8;
                layer.radius = 4;
            }
            for light in [false, true] {
                for side in [16, 20, 24, 28, 32] {
                    let mut render = |alpha| {
                        first(&mut c).track_opacity = alpha;
                        c.render_on(side, side, light)
                    };
                    let implicit = render(None);
                    assert_eq!(implicit, render(Some(25)));
                    let clear = render(Some(0));
                    let opaque = render(Some(100));
                    let alpha = |pixels: &[u8]| {
                        pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|p| u32::from(p[3]))
                            .sum::<u32>()
                    };
                    assert!(
                        alpha(&clear) < alpha(&implicit) && alpha(&implicit) < alpha(&opaque),
                        "{kind} {side}"
                    );
                }
            }
        }
    }

    #[test]
    fn icon_and_ring_preset_matches_the_editable_layers() {
        let mut c = sample("ring");
        let ring = first(&mut c);
        ring.size = u16::from(gauge::HALO_WIDTH);
        ring.warning = true;
        ring.track_auto = Some(true);
        ring.tone = Some("adaptive".into());
        let mut mark = sample("icon").layout.items[0].clone();
        mark.id = "middle".into();
        (mark.x, mark.y, mark.w, mark.h) = (10, 10, 44, 44);
        mark.tone = Some("foreground".into());
        mark.warning = true;
        mark.rounded_icon = Some(true);
        Arc::make_mut(&mut c.layout).items.push(mark);
        for side in [16, 18, 20, 22, 24, 26, 28, 32, 48, 64] {
            for light in [false, true] {
                use icons::Signal;
                for (pct, signal) in [
                    (None, Signal::Offline),
                    (None, Signal::Sleeping),
                    (None, Signal::Charging),
                    (Some(0), Signal::Normal),
                    (Some(5), Signal::Charging),
                    (Some(62), Signal::Held),
                    (Some(62), Signal::Normal),
                    (Some(100), Signal::Full),
                ] {
                    c.signal = signal;
                    let meter = crate::shell_tray::Meter::from_level(
                        pct,
                        crate::shell_tray::DEFAULT_LEVELS,
                    );
                    c.pct = meter.pct;
                    c.available = pct.is_some();
                    c.severity = meter.severity;
                    let live = icons::Face::new(meter, "halo", "#ff0000", false, Some(c.icon))
                        .on_light(light)
                        .with_signal(side, signal);
                    let split = c.render_on(side as u32, side as u32, light);
                    assert!(
                        split
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(live.rgba().as_chunks::<4>().0)
                            .all(|(a, b)| a == b || (a[3] == 0 && b[3] == 0)),
                        "{side} {light} {pct:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn optical_sizes_match_rounded_layout_without_rewriting_user_layers() {
        let mut c = sample("ring");
        let ring = first(&mut c);
        ring.warning = true;
        ring.track_auto = Some(true);
        ring.tone = Some("adaptive".into());
        let mut mark = sample("icon").layout.items[0].clone();
        mark.tone = Some("foreground".into());
        mark.warning = true;
        mark.rounded_icon = Some(true);
        (mark.x, mark.y, mark.w, mark.h) = (10, 10, 44, 44);
        Arc::make_mut(&mut c.layout).items.push(mark);
        use crate::shell_tray::{DEFAULT_LEVELS, Meter};
        for name in [
            "mouse",
            "headset",
            "keyboard",
            "microphone",
            "gamepad",
            "phone",
            "speaker",
            "tablet",
            "laptop",
            "battery",
        ] {
            c.icon = icons::symbol(name);
            for light in [true, false] {
                for side in optical::SIDES {
                    for width in [3, 4, 5, 7, 10] {
                        first(&mut c).size = width;
                        for (pct, signal) in [
                            (Some(65), icons::Signal::Normal),
                            (Some(5), icons::Signal::Charging),
                            (None, icons::Signal::Offline),
                        ] {
                            c.signal = signal;
                            let meter = Meter::from_level(pct, DEFAULT_LEVELS);
                            c.pct = meter.pct;
                            c.available = pct.is_some();
                            c.severity = meter.severity;
                            let live =
                                icons::Face::new(meter, "halo", "#ff0000", false, Some(c.icon))
                                    .on_light(light)
                                    .with_metrics(
                                        side,
                                        signal,
                                        RingMetrics {
                                            width: width as u8,
                                            ..Default::default()
                                        },
                                    );
                            for (w, h) in [(44, 44), (45, 44), (44, 43)] {
                                let mark = &mut Arc::make_mut(&mut c.layout).items[1];
                                (mark.w, mark.h) = (w, h);
                                assert!(
                                    c.render_on(side as u32, side as u32, light) == live.rgba(),
                                    "{side} {name} {w}x{h} {light} {width} {signal:?}"
                                );
                                assert_eq!((c.layout.items[1].w, c.layout.items[1].h), (w, h));
                            }
                        }
                    }
                }
            }
        }
        let mut moved = c.clone();
        Arc::make_mut(&mut moved.layout).items[1].x = 12;
        assert_ne!(c.render(16, 16), moved.render(16, 16));
        let mut stretched = c.clone();
        Arc::make_mut(&mut stretched.layout).items[1].icon_fit = Some("stretch".into());
        assert_ne!(c.render(16, 16), stretched.render(16, 16));
    }
    fn gauge(segments: u8) -> batteryhub::monitor::GaugeStyle {
        batteryhub::monitor::GaugeStyle {
            vertical: false,
            reverse: false,
            start: 0,
            span: 360,
            segments,
            gap: 30,
            markers: false,
        }
    }

    #[test]
    fn bars_fill_in_all_four_directions_and_do_not_extend_into_the_gaps() {
        let mut c = sample("bar");
        let points = [(7, 32), (56, 32), (32, 56), (32, 7)];
        let mut style = gauge(1);
        for (i, &(x, y)) in points.iter().enumerate() {
            style.vertical = i >= 2;
            style.reverse = i % 2 == 1;
            first(&mut c).gauge = Some(style);
            let pixels = c.render(64, 64);
            assert_eq!(at(&pixels, x, y), [255, 0, 0, 255]);
            assert_eq!(at(&pixels, 63 - x, 63 - y), [0, 0, 255, 255]);
        }
        first(&mut c).gauge = Some(gauge(4));
        c.pct = Some(100);
        for side in [16, 20, 24, 28, 32, 48, 64, 256] {
            let pixels = c.render(side, side);
            let middle = pixels
                .chunks_exact(4 * side as usize)
                .nth(side as usize / 2)
                .unwrap();
            let row: Vec<bool> = middle
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3] >= 128)
                .collect();
            assert!(row[0] && row.last() == Some(&true));
            assert_eq!(
                row.windows(2).filter(|p| p[0] != p[1]).count(),
                6,
                "{side} {row:?}"
            );
        }
    }

    #[test]
    fn half_rings_reverse_in_place_and_have_evenly_spaced_radial_gaps() {
        let mut c = sample("ring");
        c.pct = Some(50);
        let mut style = gauge(1);
        style.start = 270;
        style.span = 180;
        for reverse in [false, true] {
            style.reverse = reverse;
            if reverse {
                style.start = 90;
            }
            first(&mut c).gauge = Some(style);
            let pixels = c.render(64, 64);
            let (red, blue) = if reverse { (51, 12) } else { (12, 51) };
            assert_eq!(at(&pixels, red, 12), [255, 0, 0, 255]);
            assert_eq!(at(&pixels, blue, 12), [0, 0, 255, 255]);
            assert_eq!(at(&pixels, red, 51), [0; 4]);
            assert_eq!(at(&pixels, blue, 51), [0; 4]);
        }
        first(&mut c).gauge = Some(gauge(4));
        let pixels = c.render(64, 64);
        for (x, y) in [(32, 4), (32, 59), (4, 32), (59, 32)] {
            assert_eq!(at(&pixels, x, y), [0; 4], "{x} {y}");
        }
        for (x, y) in [(12, 12), (51, 12), (51, 51), (12, 51)] {
            assert_eq!(at(&pixels, x, y)[3], 255, "{x} {y}");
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
                    assert!(px.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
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
    fn custom_pixel_layers_keep_selected_symbol_ink_alpha_and_bounds() {
        let mut c = sample("icon");
        first(&mut c).pixel = true;
        first(&mut c).icon = Some(DeviceIcon::Microphone);
        first(&mut c).color = "#58ccee".into();
        assert!(c.layout.valid(false));
        let reference = c.render(64, 64);
        assert!(reference.as_chunks::<4>().0.contains(&[88, 204, 238, 255]));
        for (w, h, fit) in [
            (16, 16, None),
            (20, 20, None),
            (64, 48, Some("wide")),
            (102, 37, Some("stretch")),
        ] {
            first(&mut c).icon_fit = fit.map(str::to_owned);
            let image = c.render(w, h);
            assert_eq!(image.len(), (4 * w * h) as usize);
            assert!(
                image
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| matches!(p[3], 0 | 255))
            );
            assert!(image.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        }
        first(&mut c).icon = Some(DeviceIcon::Gamepad);
        assert_ne!(reference, c.render(64, 64));
        first(&mut c).kind = "shape".into();
        first(&mut c).icon_fit = None;
        assert!(!c.layout.valid(false));
    }

    #[test]
    fn glyph_override_and_opt_in_warning_colours_are_independent() {
        let mut c = sample("icon");
        c.severity = Severity::Critical;
        first(&mut c).color = "#ffffff".into();
        let mouse = c.render(64, 64);
        assert!(mouse.as_chunks::<4>().0.contains(&[255; 4]));
        let zoom = c.render(192, 192);
        assert!(
            zoom.as_chunks::<4>()
                .0
                .iter()
                .any(|p| (1..255).contains(&p[3]))
        );
        assert!(zoom.as_chunks::<4>().0.contains(&[255; 4]));
        first(&mut c).icon = Some(DeviceIcon::Keyboard);
        let keyboard = c.render(64, 64);
        assert_ne!(keyboard, mouse);
        first(&mut c).warning = true;
        let warning = c.render(64, 64);
        assert!(warning.as_chunks::<4>().0.contains(&[255, 135, 12, 255]));
        assert!(
            warning
                .as_chunks::<4>()
                .0
                .iter()
                .zip(keyboard.as_chunks::<4>().0.iter())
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
                .as_chunks::<4>()
                .0
                .iter()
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
