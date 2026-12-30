//! A device's native taskbar badge. No HWND, WebView or graphics resources
//! live in the snapshot, so it is cheap to compare before repainting.
mod game;
mod pixels;
use super::{
    Meter, Severity,
    canvas::{Composition, RingMetrics},
    composition::{reading, single_line},
    icons::{self, Face, symbol},
};
use batteryhub::{
    Device,
    monitor::{Settings, hardware_warning},
};
pub(crate) use game::Palette as GamePalette;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC,
        CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS,
        DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
        DrawTextW, FW_SEMIBOLD, GdiFlush, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    },
};

type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Charging,
    Full,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Badge {
    face: Face,
    ring: RingMetrics,
    signal: icons::Signal,
    icon_size: Option<i32>,
    game: Option<GamePalette>,
    gauge: game::Gauge,
    game_dock_light: bool,
    pixel: Option<pixels::Skin>,
    composition: Option<Composition>,
    artwork: Option<std::sync::Arc<str>>,
    severity: Severity,
    mark: Option<Mark>,
    current: bool,
    height: i32,
    name: String,
    value: String,
}

impl Badge {
    pub(crate) fn from_monitor(d: &Device, m: &batteryhub::monitor::Monitor) -> Self {
        let mut badge = Self::new(d, &m.settings);
        if let Some(composition) = &mut badge.composition {
            composition.load_charts(m, &d.key);
        }
        badge
    }

    pub(crate) fn new(d: &Device, s: &Settings) -> Self {
        Self::build(d, s, None)
    }

    pub(crate) fn game(d: &Device, m: &batteryhub::monitor::Monitor, palette: GamePalette) -> Self {
        let config = &m.settings.game_overlay;
        let label = match config.style.as_str() {
            "dock" => {
                let mut badge = Self::from_monitor(d, m);
                badge.game_dock_light = palette.light;
                return badge;
            }
            "name" => "name",
            _ => "value",
        };
        let mut badge = Self::build(d, &m.settings, Some(label));
        if config.appearance != "theme" {
            badge.pixel = None;
        }
        badge.gauge = game::Gauge::select(&config.style, d);
        if badge.gauge != game::Gauge::None {
            let mut palette = badge.pixel.map_or(palette, pixels::Skin::palette);
            palette.ink = icons::fine_stroke(palette.ink, palette.paper);
            palette.accent = icons::fine_stroke(palette.accent, palette.paper);
            badge.game = Some(palette);
        } else if badge.pixel.is_none() {
            badge.game = Some(palette);
        }
        badge
    }

    fn build(d: &Device, s: &Settings, game_label: Option<&str>) -> Self {
        let device = s.devices.get(&d.key);
        let pref = device.filter(|_| game_label.is_none());
        let composition = if game_label.is_some() {
            None
        } else {
            Composition::from_device(d, s, true)
        };
        let icon = pref
            .and_then(|p| p.dock_icon)
            .or_else(|| device.and_then(|p| p.display_icon))
            .or(d.icon)
            .unwrap_or_else(|| symbol(&d.kind));
        // One shared appearance for ordinary taskbar badges. Independent artwork
        // and the dedicated game HUD retain their own rendering defaults.
        let shared = game_label.is_none()
            && pref.is_none_or(|p| {
                p.dock_style.is_none() && p.dock_image.is_none() && p.dock_layout.is_none()
            });
        let style = if shared {
            s.dock_default_style
                .as_deref()
                .unwrap_or(if s.dock_halo { "halo" } else { "glyph" })
        } else {
            pref.and_then(|p| p.dock_style.as_deref())
                .unwrap_or("glyph")
        };
        let color = pref
            .and_then(|p| p.dock_color.as_deref())
            .or_else(|| s.dock_default_color.as_deref().filter(|_| shared))
            .unwrap_or("#58a6ff");
        let label = game_label
            .or_else(|| pref.and_then(|p| p.dock_label.as_deref()))
            .or_else(|| s.dock_default_label.as_deref().filter(|_| shared))
            .unwrap_or(if shared && matches!(style, "halo" | "number") {
                "icon"
            } else {
                "value"
            });
        // Explicit device presets, custom canvases and game HUD sizes
        // remain independent of the global taskbar diameter.
        let icon_size = (game_label.is_none()
            && composition.is_none()
            && pref.is_none_or(|p| p.dock_size.is_none())
            && s.dock_icon_size != 0)
            .then_some(i32::from(s.dock_icon_size.clamp(16, 40)));
        let height = if let Some(size) = icon_size {
            (size + 6).max(24)
        } else if game_label.is_some() {
            34
        } else {
            match pref
                .and_then(|p| p.dock_size.as_deref())
                .unwrap_or(&s.dock_size)
            {
                "compact" => 26,
                "large" => 42,
                _ => 34,
            }
        };
        let current = d.live() || d.holding();
        let named = !d.level.is_empty();
        let severity = if current {
            Severity::measured(
                &d.level,
                d.percent,
                s.display_levels(&d.key),
                hardware_warning(d),
            )
        } else {
            Severity::Normal
        };
        // A named battery level has a sorting weight, but no measured charge
        // fraction. Glyphs use presence alone to choose live vs muted ink.
        let meter = Meter {
            pct: (current && (!named || style == "glyph")).then_some(d.percent as u8),
            severity,
        };
        let mark = if !d.connected && !d.radio_silent {
            Some(Mark::Offline)
        } else if d.live() && d.reported_full() == Some(true) {
            Some(Mark::Full)
        } else if d.fresh_charge_only() || (d.live() && (d.charging || d.level == "Charging")) {
            Some(Mark::Charging)
        } else {
            None
        };
        let value = if label == "icon" {
            String::new()
        } else {
            composition
                .as_ref()
                .map_or_else(|| reading(d, s), |c| c.reading.clone())
        };
        let pixel = if (shared
            && (style != "glyph"
                || s.dock_default_color.is_some()
                || s.dock_default_style.is_some()))
            || composition.is_some()
            || pref.is_some_and(|p| {
                p.dock_style.is_some()
                    || p.dock_color.is_some()
                    || p.dock_image.is_some()
                    || p.dock_layout.is_some()
            }) {
            None
        } else {
            pixels::Skin::selected(s, icon)
        };
        Self {
            pixel,
            face: Face::new(meter, style, color, named, Some(icon)),
            icon_size,
            signal: icons::Signal::of(d),
            ring: if game_label.is_none() {
                RingMetrics::from_settings(s, true)
            } else {
                RingMetrics::default()
            },
            game: None,
            gauge: game::Gauge::None,
            game_dock_light: false,
            composition,
            artwork: pref.and_then(|p| p.dock_image.clone()),
            severity,
            mark,
            current,
            height,
            name: if label == "name" {
                single_line(s.name(d))
            } else {
                String::new()
            },
            value,
        }
    }

    pub(crate) fn render_game(&self, w: i32, h: i32) -> Vec<u8> {
        self.render(
            w,
            h,
            self.game.map_or(self.game_dock_light, |p| p.light),
            false,
            true,
        )
    }

    pub(crate) fn layout_size(
        design: &batteryhub::monitor::IconLayout,
        dpi: u32,
        max_height: u32,
    ) -> (i32, i32) {
        // Resolve logical dimensions only once, including unfinished designs.
        let scale = (f64::from(dpi.clamp(1, 768)) / 96.)
            .min(f64::from(max_height.max(1)) / f64::from(design.height));
        let px = |n: u16| (f64::from(n) * scale).round().max(1.) as i32;
        (px(design.width), px(design.height))
    }

    pub(crate) fn size(&self, dpi: u32, max_height: u32) -> (i32, i32) {
        if let Some(composition) = &self.composition {
            return Self::layout_size(&composition.layout, dpi, max_height);
        }
        let h = ((self.height as u64 * u64::from(dpi) + 48) / 96)
            .clamp(1, u64::from(max_height.clamp(1, 1024))) as i32;
        let layout = self.layout(h);
        (layout.width, h)
    }

    fn layout(&self, h: i32) -> Layout {
        let scale = |n: i32| ((n * h + self.height / 2) / self.height).max(1);
        let (side, pad, gap, font) = if let Some(size) = self.icon_size {
            (
                size,
                (self.height - size) / 2,
                5,
                (size / 2 + 2).clamp(12, 18),
            )
        } else {
            match self.height {
                _ if self.gauge == game::Gauge::Minimal => (21, 3, 4, 16),
                _ if matches!(self.gauge, game::Gauge::Ring(_)) => (28, 4, 5, 14),
                _ if self.gauge.span(h) > 0 => (22, 5, 6, 14),
                26 => (20, 3, 4, 12),
                42 => (31, 5, 7, 16),
                _ => (26, 4, 5, 14),
            }
        };
        let side = scale(side);
        let pad = scale(pad);
        let gap = scale(gap);
        let font = scale(font);
        if self.value.is_empty() {
            return Layout {
                width: h,
                side,
                left: (h - side) / 2,
                font,
                value: 0,
                text: h,
            };
        }
        // Reserve the same space for 9%, 99% and 100%. The next badge
        // should not move on every new reading. Longer labels get more room.
        let value = estimate(&self.value, font).clamp(3 * font, 12 * font);
        let name = if self.name.is_empty() {
            0
        } else {
            estimate(&self.name, font).min(12 * font) + gap
        };
        let rail = self.gauge.span(h);
        let text = pad + side + gap + if rail > 0 { rail + gap } else { 0 };
        Layout {
            width: text + name + value + pad,
            side,
            left: pad,
            font,
            value,
            text,
        }
    }

    /// A native size preview for settings. The first two little-endian u16s
    /// give physical width and height. WebView2 expects straight RGBA, unlike
    /// the premultiplied BGRA sent to the actual taskbar window.
    pub(crate) fn preview(&self, dpi: u32, light: bool, floating: bool) -> Vec<u8> {
        self.preview_at(self.size(dpi.clamp(96, 768), 384), light, floating)
    }

    pub(crate) fn preview_at(&self, size: (i32, i32), light: bool, floating: bool) -> Vec<u8> {
        let (width, height) = size;
        let pixels = self.render(width, height, light, false, floating);
        Self::preview_pixels(width, height, &pixels)
    }

    pub(crate) fn preview_pixels(width: i32, height: i32, pixels: &[u8]) -> Vec<u8> {
        let mut data = Vec::with_capacity(4 + pixels.len());
        data.extend_from_slice(&(width as u16).to_le_bytes());
        data.extend_from_slice(&(height as u16).to_le_bytes());
        for pixel in pixels.as_chunks::<4>().0 {
            let a = u32::from(pixel[3]);
            let straight = |c: u8| ((u32::from(c) * 255 + a / 2) / a.max(1)).min(255) as u8;
            data.extend_from_slice(&[
                straight(pixel[2]),
                straight(pixel[1]),
                straight(pixel[0]),
                pixel[3],
            ]);
        }
        data
    }

    pub(crate) fn render_layout(
        composition: &Composition,
        width: i32,
        height: i32,
        light: bool,
        hover: bool,
    ) -> Option<Vec<u8>> {
        let mut rgba = composition.render_on(width as u32, height as u32, light);
        if rgba.is_empty() || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        // The canvas owns its background, even when floating. Preserve
        // clear pixels as near-transparent drag targets for Explorer.
        let tint = if light { [29, 42, 62] } else { [234, 241, 255] };
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let a = u16::from(pixel[3]);
            pixel.swap(0, 2);
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * a + 127) / 255) as u8;
            }
            pixel[3] = pixel[3].max(1);
            if hover {
                over(pixel, tint, if light { 21 } else { 32 });
            }
        }
        Some(rgba)
    }

    /// Top-down premultiplied BGRA, ready for UpdateLayeredWindow / AC_SRC_ALPHA.
    pub(crate) fn render(
        &self,
        width: i32,
        height: i32,
        light: bool,
        hover: bool,
        floating: bool,
    ) -> Vec<u8> {
        // Guard the signed dimensions and stride of the supersampled DIB,
        // including zero-size messages during taskbar recreation.
        if !(1..=32768).contains(&width) || !(1..=1024).contains(&height) {
            return Vec::new();
        }
        if let Some(composition) = &self.composition
            && let Some(pixels) = Self::render_layout(composition, width, height, light, hover)
        {
            return pixels;
        }
        let layout = self.layout(height);
        let mut image = vec![0; width as usize * height as usize * 4];
        let pixel = self
            .pixel
            .map(|p| if floating { p } else { p.embedded(light) });
        let light = pixel.map_or(light, |p| p.light);
        if self.gauge == game::Gauge::Minimal {
            // Preserve the hit target when dragging without a visible plate.
            for p in image.as_chunks_mut::<4>().0 {
                p[3] = 1;
            }
        } else if let Some(skin) = pixel.filter(|_| floating) {
            skin.plate(&mut image, width, height, hover);
        } else {
            plate(&mut image, width, height, light, hover, floating, self.game);
        }

        let slot = layout.side.min(width).min(height);
        let start = layout.left.min(width - slot);
        let inset = if let Some(palette) = self.game {
            self.gauge.paint(
                &mut image,
                width,
                &layout,
                palette,
                self.severity,
                pixel.is_some(),
            )
        } else {
            0
        };
        let side = (slot - 2 * inset).max(1);
        let left = start + (slot - side) / 2;
        let top = (height - side) / 2;
        let integrated = self.artwork.is_none()
            && pixel.is_none()
            && matches!(self.face, Face::Halo(..) | Face::Device(..));
        let icon = self
            .artwork
            .as_deref()
            .and_then(|source| {
                super::artwork::image(
                    source,
                    side as usize,
                    Meter {
                        pct: self.current.then_some(100),
                        severity: self.severity,
                    },
                    light,
                )
            })
            .or_else(|| pixel.map(|p| p.image(side as usize, self.current, self.severity)))
            .or_else(|| {
                if let (Some(palette), Face::Glyph(_, kind, _)) = (self.game, self.face) {
                    Some(icons::glyph(
                        side as usize,
                        side as usize,
                        palette.accent,
                        kind,
                        false,
                    ))
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                self.face
                    .on_light(light)
                    .with_metrics(side as usize, self.signal, self.ring)
            });
        for (index, rgba) in icon.rgba().as_chunks::<4>().0.iter().enumerate() {
            let x = left + index as i32 % side;
            let y = top + index as i32 / side;
            let i = ((y * width + x) * 4) as usize;
            over(&mut image[i..i + 4], [rgba[0], rgba[1], rgba[2]], rgba[3]);
        }
        if !integrated
            && let Some(mark) = self.mark
            && (mark != Mark::Offline || self.value.is_empty())
        {
            indicator(
                &mut image,
                width,
                height,
                start + slot,
                (height - slot) / 2,
                mark,
                light,
            );
        }
        let available = width - layout.text - layout.left;
        if !self.value.is_empty() && available > 0 {
            let muted = if light {
                [80, 92, 110]
            } else {
                [185, 197, 214]
            };
            let ink = match (self.current, light, self.severity) {
                (false, _, _) => muted,
                (_, true, Severity::Normal) => [25, 33, 45],
                (_, false, Severity::Normal) => [248, 250, 255],
                (_, _, level) => icons::alert_text(level, if light { [244; 3] } else { [32; 3] }),
            };
            let value_x = if self.name.is_empty() {
                0
            } else {
                (available - layout.value).max(0)
            };
            let (ink, muted) = self.game.map_or((ink, muted), |palette| {
                let ink = if self.severity == Severity::Normal {
                    palette.ink
                } else {
                    icons::alert_text(self.severity, palette.paper)
                };
                (ink, icons::pixel::mix(palette.paper, palette.ink, 80))
            });
            let ink = pixel.map_or(ink, |p| p.text(self.current, self.severity));
            let muted = pixel.map_or(muted, |p| p.text(false, self.severity));
            // Device names still use Windows text shaping. Give the reading
            // its own pixel grid whether or not a name precedes it.
            let value_width = available - value_x;
            let raster =
                pixel.and_then(|_| pixels::digits(&self.value, value_width, height, layout.font));
            let windows_text = |value: &str| {
                text_mask(
                    &self.name,
                    value,
                    available,
                    height,
                    layout.font,
                    value_x,
                    "Segoe UI",
                    FW_SEMIBOLD as i32,
                    "center",
                )
            };
            let mask = match raster {
                None => windows_text(&self.value),
                Some(mask) if value_x == 0 => mask,
                Some(mask) => {
                    let mut combined = windows_text("");
                    for (row, glyphs) in combined
                        .chunks_exact_mut(available as usize)
                        .zip(mask.chunks_exact(value_width as usize))
                    {
                        row[value_x as usize..].copy_from_slice(glyphs);
                    }
                    combined
                }
            };
            for (i, alpha) in mask.into_iter().enumerate() {
                if alpha == 0 {
                    continue;
                }
                let x = i as i32 % available;
                let y = i as i32 / available;
                let at = ((y * width + layout.text + x) * 4) as usize;
                over(
                    &mut image[at..at + 4],
                    if x < value_x { muted } else { ink },
                    alpha,
                );
            }
        }
        if self.gauge == game::Gauge::Minimal
            && let Some(palette) = self.game
        {
            game::outline(&mut image, width as usize, palette.paper);
        }
        image
    }
}

struct Layout {
    width: i32,
    side: i32,
    left: i32,
    font: i32,
    value: i32,
    text: i32,
}

fn estimate(text: &str, font: i32) -> i32 {
    let units: i32 = text
        .chars()
        .map(|c| match c {
            'i' | 'l' | 'I' | ' ' | '.' | ':' => 4,
            'M' | 'W' | '%' | '~' => 10,
            '0'..='9' | 'a'..='z' => 6,
            _ if c.is_ascii() => 8,
            _ => 11,
        })
        .sum();
    (units * font + 9) / 10 + 1
}

// Source-over with a straight RGB source and a premultiplied destination.
fn over(pixel: &mut [u8], [red, green, blue]: Rgb, alpha: u8) {
    let a = u16::from(alpha);
    for (dst, src) in pixel.iter_mut().zip([blue, green, red, 255]) {
        *dst = ((u16::from(src) * a + u16::from(*dst) * (255 - a) + 127) / 255) as u8;
    }
}

fn plate(
    image: &mut [u8],
    width: i32,
    height: i32,
    light: bool,
    hover: bool,
    floating: bool,
    game: Option<GamePalette>,
) {
    // A zero-alpha pixel in a layered window lets the pointer pass through.
    // Keep the entire rectangular drag target alive, even around rounded corners.
    let w = width as f32 / 2.;
    let h = height as f32 / 2.;
    let radius = (h * 0.56).min(w);
    let (paper, edge) = if let Some(palette) = game {
        (palette.paper, palette.accent)
    } else if light {
        ([250, 252, 255], [29, 42, 62])
    } else {
        ([24, 29, 37], [234, 241, 255])
    };
    for (index, pixel) in image.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[3] = 1;
        if !floating && !hover {
            continue;
        }
        let x = index as i32 % width;
        let y = index as i32 / width;
        let dx = ((x as f32 + 0.5 - w).abs() - w + radius).max(0.);
        let dy = ((y as f32 + 0.5 - h).abs() - h + radius).max(0.);
        let depth = (w - (x as f32 + 0.5 - w).abs())
            .min(h - (y as f32 + 0.5 - h).abs())
            .min(radius - dx.hypot(dy));
        let coverage = (depth + 0.5).clamp(0., 1.);
        if floating {
            over(pixel, paper, (coverage * 247.) as u8);
            let border = (height as f32 / 34.).max(1.);
            let rim = (border + 0.5 - depth).clamp(0., 1.);
            over(pixel, edge, (coverage * rim * 42.) as u8);
        }
        if hover {
            over(
                pixel,
                edge,
                (coverage * if light { 21. } else { 32. }) as u8,
            );
        }
    }
}

fn indicator(image: &mut [u8], w: i32, h: i32, right: i32, top: i32, mark: Mark, light: bool) {
    // Keep the badge outside the number face's upper right digit.
    let radius = (h as f32 * 0.16).max(1.);
    let cx = (right as f32 + radius * 0.2).min(w as f32 - radius);
    let cy = (top as f32 - radius * 0.25).max(radius);
    let (body, ink) = match (light, mark) {
        (true, Mark::Offline) => ([83, 96, 115], [255, 255, 255]),
        (false, Mark::Offline) => ([180, 189, 203], [20, 25, 33]),
        (true, _) => ([0, 120, 77], [255, 255, 255]),
        (false, _) => ([87, 229, 161], [9, 44, 32]),
    };
    // Draw the mark separately from the text so icon-only badges also indicate
    // charging, and the meter's glyph does not change with the battery state.
    for y in (cy - radius - 1.).max(0.) as i32..((cy + radius + 1.) as i32).min(h) {
        for x in (cx - radius - 1.).max(0.) as i32..((cx + radius + 1.) as i32).min(w) {
            let i = ((y * w + x) * 4) as usize;
            let pixel = &mut image[i..i + 4];
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.);
            over(pixel, body, (coverage * 255.) as u8);
            let mut hits = 0;
            for j in 0..4 {
                for k in 0..4 {
                    let u = (dx + (k as f32 - 1.5) * 0.25) / radius;
                    let v = (dy + (j as f32 - 1.5) * 0.25) / radius;
                    let inside = match mark {
                        Mark::Charging => {
                            // Two joined triangles, with a diagonal spine.
                            let (a, b) = if v < 0. { (-u, -v) } else { (u, v) };
                            (b <= 0.76 && a >= -0.09 - 0.15 * b && a <= 0.57 - b)
                                || (b <= 0.12 && (-0.49..=0.12).contains(&a))
                        }
                        Mark::Full => {
                            (u + 0.2).abs() + (v - 0.28).abs() < 0.25
                                || ((-0.64..=-0.2).contains(&u) && (v - u - 0.48).abs() < 0.2)
                                || ((-0.2..=0.62).contains(&u) && (v + u - 0.08).abs() < 0.2)
                        }
                        Mark::Offline => {
                            u.abs().max(v.abs()) <= 0.46 && (u.abs() - v.abs()).abs() < 0.2
                        }
                    };
                    hits += u16::from(inside);
                }
            }
            over(pixel, ink, ((hits * 255 + 8) / 16) as u8);
        }
    }
}

/// Draw white on black, then read only grayscale coverage. ClearType's
/// per-channel subpixels and GDI's undefined alpha cannot be copied into a
/// translucent layered window. A 2x mask keeps small stems and curves smooth.
#[allow(clippy::too_many_arguments)]
pub(super) fn text_mask(
    name: &str,
    value: &str,
    width: i32,
    height: i32,
    font: i32,
    value_x: i32,
    family: &str,
    weight: i32,
    align: &str,
) -> Vec<u8> {
    if !(1..=32768).contains(&width) || !(1..=1024).contains(&height) {
        return Vec::new();
    }
    let w = width * 2;
    let h = height * 2;
    let font = font.clamp(1, 4096);
    let value_x = value_x.clamp(0, width);
    let align = match align {
        "left" => DT_LEFT,
        "right" => DT_RIGHT,
        _ => DT_CENTER,
    };
    let family: Vec<u16> = family.encode_utf16().take(31).chain([0]).collect();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let name: Vec<_> = name.encode_utf16().collect();
    let value: Vec<_> = value.encode_utf16().collect();
    let mut mask = vec![0; (width * height) as usize];
    // SAFETY: The memory DC, selected bitmap and font are private to this
    // call. A 32-bit DIB has an exact w * 4 stride. The top-down DIB is
    // initialized before GDI use and GdiFlush completes drawing before reads.
    // No borrowed pointer survives the deletion of its bitmap.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return mask;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let face = CreateFontW(
            -2 * font,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(ANTIALIASED_QUALITY),
            0,
            family.as_ptr(),
        );
        if !bitmap.is_null() && !bits.is_null() && !face.is_null() {
            let old_bitmap = SelectObject(dc, bitmap);
            let old_font = SelectObject(dc, face);
            let len = (w * h * 4) as usize;
            bits.cast::<u8>().write_bytes(0, len);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00ff_ffff);
            let draw = |text: &[u16], left: i32, right: i32, align| {
                let mut rect = RECT {
                    left,
                    top: 0,
                    right,
                    bottom: h,
                };
                DrawTextW(
                    dc,
                    text.as_ptr(),
                    text.len() as i32,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
                );
            };
            if value_x > 0 && !name.is_empty() {
                draw(&name, 0, (2 * value_x - font / 2).max(1), 0);
            }
            if !value.is_empty() {
                draw(&value, 2 * value_x, w, align);
            }
            if GdiFlush() != 0 {
                let bytes = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                let stride = (w * 4) as usize;
                for (row, dst) in mask.chunks_exact_mut(width as usize).enumerate() {
                    for (col, pixel) in dst.iter_mut().enumerate() {
                        let i = row * 2 * stride + col * 8;
                        let sum = u16::from(bytes[i])
                            + u16::from(bytes[i + 4])
                            + u16::from(bytes[i + stride])
                            + u16::from(bytes[i + stride + 4]);
                        *pixel = ((sum + 2) / 4) as u8;
                    }
                }
            }
            SelectObject(dc, old_font);
            SelectObject(dc, old_bitmap);
        }
        DeleteDC(dc);
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !face.is_null() {
            DeleteObject(face);
        }
    }
    mask
}

#[cfg(test)]
pub(crate) fn example_layout(
    width: u16,
    height: u16,
    kind: &str,
) -> std::sync::Arc<batteryhub::monitor::IconLayout> {
    use batteryhub::monitor::{IconLayer, IconLayout};
    std::sync::Arc::new(IconLayout {
        version: 1,
        rules: Vec::new(),
        width,
        height,
        items: vec![IconLayer {
            id: "item".into(),
            kind: kind.into(),
            geometry: None,
            chart: None,
            gauge: None,
            x: 1,
            y: 1,
            w: width - 2,
            h: height - 2,
            color: "#c87828".into(),
            tone: None,
            track: "#222222".into(),
            track_auto: None,
            track_opacity: None,
            font: "Segoe UI".into(),
            fit_text: None,
            size: 14,
            bold: true,
            percent: true,
            align: "center".into(),
            radius: 0,
            opacity: 50,
            icon: None,
            icon_fit: None,
            icon_weight: None,
            rounded_icon: None,
            pixel: false,
            text: String::new(),
            warning: false,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use batteryhub::DeviceIcon;

    #[test]
    fn previews_match_the_rendered_device_badge_at_each_scale() {
        let d = mouse(28);
        let mut s = Settings::default();
        for custom in [false, true] {
            if custom {
                s.edit(&d.key).dock_layout = Some(example_layout(128, 34, "shape"));
            }
            let badge = Badge::new(&d, &s);
            for (dpi, light, floating) in [
                (96, true, true),
                (120, false, false),
                (144, true, false),
                (192, false, true),
                (288, true, true),
            ] {
                let preview = badge.preview(dpi, light, floating);
                let (w, h) = badge.size(dpi, 384);
                assert_eq!(i32::from(u16::from_le_bytes([preview[0], preview[1]])), w);
                assert_eq!(i32::from(u16::from_le_bytes([preview[2], preview[3]])), h);
                assert_eq!(preview.len(), 4 + (w * h * 4) as usize);
                let actual = badge.render(w, h, light, false, floating);
                for (rgba, bgra) in preview[4..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(actual.as_chunks::<4>().0.iter())
                {
                    assert_eq!(rgba[3], bgra[3]);
                    for i in 0..3 {
                        let premul = (u32::from(rgba[i]) * u32::from(rgba[3]) + 127) / 255;
                        assert!(premul.abs_diff(u32::from(bgra[2 - i])) <= 1);
                    }
                }
            }
        }
    }

    fn mouse(percent: i32) -> Device {
        Device {
            key: "mouse:desk".into(),
            name: "Mouse".into(),
            kind: "mouse".into(),
            percent,
            ..Default::default()
        }
    }

    #[test]
    fn shared_taskbar_presets_match_explicit_badges_and_leave_game_and_artwork_alone() {
        let d = mouse(67);
        let base = Settings::default();
        let hud = Badge::build(&d, &base, Some("value"));
        for style in [
            "classic", "battery", "ring", "number", "device", "halo", "glyph",
        ] {
            let mut s = Settings {
                dock_default_style: Some(style.into()),
                dock_default_color: Some("#da45bc".into()),
                ..Default::default()
            };
            let shared = Badge::new(&d, &s);
            assert_eq!(shared.value.is_empty(), matches!(style, "halo" | "number"));
            assert_eq!(Badge::build(&d, &s, Some("value")), hud);
            let mut own = Settings::default();
            let pref = own.edit(&d.key);
            pref.dock_style = Some(style.into());
            pref.dock_color = Some("#da45bc".into());
            pref.dock_label = Some(
                if shared.value.is_empty() {
                    "icon"
                } else {
                    "value"
                }
                .into(),
            );
            let explicit = Badge::new(&d, &own);
            assert_eq!(shared, explicit);
            for dpi in [96, 120, 144, 168, 192] {
                for light in [true, false] {
                    assert_eq!(
                        shared.preview(dpi, light, false),
                        explicit.preview(dpi, light, false)
                    );
                }
            }
            s.dock_default_label = Some("name".into());
            assert!(!Badge::new(&d, &s).name.is_empty());
            s.edit(&d.key).dock_label = Some("icon".into());
            assert!(Badge::new(&d, &s).value.is_empty());
            s.edit(&d.key).dock_label = None;
            for setting in [&mut own, &mut s] {
                let p = setting.edit(&d.key);
                p.dock_label = None;
                p.dock_style = Some("device".into());
                p.dock_color = None;
            }
            assert_eq!(Badge::new(&d, &s), Badge::new(&d, &own));
            for setting in [&mut own, &mut s] {
                let p = setting.edit(&d.key);
                p.dock_style = None;
                p.dock_layout = Some(example_layout(128, 34, "shape"));
            }
            assert_eq!(Badge::new(&d, &s), Badge::new(&d, &own));
        }
    }

    #[test]
    fn taskbar_ring_scales_in_physical_pixels_and_reflects_power_without_level_change() {
        let mut d = mouse(65);
        let mut s = Settings {
            dock_halo: true,
            dock_icon_size: 20,
            ..Default::default()
        };
        for dpi in [96, 120, 144, 168, 192, 240, 288] {
            let badge = Badge::new(&d, &s);
            let (w, h) = badge.size(dpi, 512);
            assert_eq!(w, h);
            assert_eq!(badge.layout(h).side, (dpi as i32 * 20 + 48) / 96);
            for light in [false, true] {
                let image = badge.render(w, h, light, false, false);
                assert_eq!(
                    Badge::preview_pixels(w, h, &image),
                    badge.preview(dpi, light, false)
                );
                d.charging = true;
                let charging = Badge::new(&d, &s).render(w, h, light, false, false);
                assert_ne!(image, charging);
                d.charging = false;
                for (weight, symbol, track) in [(150, 100, 25), (100, 75, 25), (100, 100, 65)] {
                    let modified = Settings {
                        dock_ring_weight: weight,
                        dock_ring_symbol: symbol,
                        dock_ring_track: track,
                        ..s.clone()
                    };
                    assert_ne!(
                        image,
                        Badge::new(&d, &modified).render(w, h, light, false, false)
                    );
                }
            }
        }
        for size in 16..=40 {
            s.dock_icon_size = size;
            let badge = Badge::new(&d, &s);
            let (w, h) = badge.size(96, 48);
            assert!((24..=48).contains(&w));
            assert_eq!(badge.layout(h).side, i32::from(size));
        }
        s.edit(&d.key).dock_size = Some("large".into());
        assert_eq!(Badge::new(&d, &s).size(144, 100), (63, 63));
        s.edit(&d.key).dock_style = Some("number".into());
        assert!(!Badge::new(&d, &s).value.is_empty());
    }

    #[test]
    fn taskbar_uses_its_own_device_history_and_handles_missing_or_disabled_recording() {
        use batteryhub::monitor::{ChartStyle, Monitor};
        let mut m = Monitor::open(true);
        let mut layout = example_layout(128, 32, "history");
        std::sync::Arc::make_mut(&mut layout).items[0].chart = Some(ChartStyle {
            hours: 24,
            mode: "line".into(),
            width: 2,
            grid: true,
            dots: false,
            auto: false,
            charging: String::new(),
        });
        for id in ["demo:keyboard", "demo:mouse"] {
            m.settings.edit(id).dock_layout = Some(layout.clone());
        }
        let trace = |m: &Monitor, key: &str| {
            let d = m.devices.iter().find(|d| d.key == key).unwrap();
            let output = Badge::from_monitor(d, m).composition.unwrap();
            assert_eq!(output.charts[&24], m.chart(key, 24));
            output.render(160, 40)
        };
        let mouse = trace(&m, "demo:mouse");
        let keyboard = trace(&m, "demo:keyboard");
        assert_ne!(mouse, keyboard);
        m.history.clear(Some("demo:mouse"));
        let cleared = trace(&m, "demo:mouse");
        assert_ne!(mouse, cleared);
        assert_eq!(trace(&m, "demo:keyboard"), keyboard);
        m.settings.record = false;
        assert_eq!(trace(&m, "demo:keyboard"), cleared);
    }

    #[test]
    fn sizes_use_the_target_dpi_and_the_taskbar_height_limit() {
        let mut s = Settings::default();
        let d = mouse(68);
        let standard = Badge::new(&d, &s);
        let normal = standard.size(96, 48);
        assert_eq!(normal.1, 34);
        assert_eq!(standard.size(192, 96), (normal.0 * 2, 68));
        assert_eq!(standard.size(192, 34), normal);
        for pct in [0, 9, 99, 100] {
            assert_eq!(Badge::new(&mouse(pct), &s).size(96, 48), normal);
        }
        s.dock_size = "compact".into();
        assert_eq!(Badge::new(&d, &s).size(96, 48).1, 26);
        let pref = s.edit(&d.key);
        pref.dock_size = Some("large".into());
        pref.dock_label = Some("icon".into());
        assert_eq!(Badge::new(&d, &s).size(144, 96), (63, 63));
        assert_eq!(Badge::new(&d, &s).size(144, 52), (52, 52));
    }

    #[test]
    fn pixel_taskbar_keeps_the_shell_surface_and_positions_readings_independently_of_names() {
        for dark in [true, false] {
            for light in [true, false] {
                for size in ["compact", "normal", "large"] {
                    let mut settings = Settings {
                        theme_dark: "moon-dune".into(),
                        theme_light: "mint-sprout".into(),
                        dark: Some(dark),
                        dock_size: size.into(),
                        ..Default::default()
                    };
                    for connected in [true, false] {
                        let mut d = mouse(100);
                        d.kind = "headset".into();
                        d.connected = connected;
                        for dpi in [96, 120, 144, 192] {
                            settings.edit(&d.key).dock_label = None;
                            let compact = Badge::new(&d, &settings);
                            let (w, h) = compact.size(dpi, 80);
                            let raw = compact.render(w, h, light, false, false);
                            let floating = compact.render(w, h, light, false, true);
                            let gap = ((h / 2 * w + compact.layout(h).text - 1) * 4 + 3) as usize;
                            assert_eq!(raw[gap], 1);
                            assert!(floating[gap] > 240);
                            settings.edit(&d.key).dock_label = Some("name".into());
                            let named = Badge::new(&d, &settings);
                            let (nw, nh) = named.size(dpi, 80);
                            assert!(nw > w && nh == h);
                            let with_name = named.render(nw, nh, light, false, false);
                            let suffix = ((w - compact.layout(h).text) * 4) as usize;
                            for (a, b) in raw
                                .chunks_exact(w as usize * 4)
                                .zip(with_name.chunks_exact(nw as usize * 4))
                            {
                                assert_eq!(&a[a.len() - suffix..], &b[b.len() - suffix..]);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pixel_themes_apply_only_to_stock_badges_and_never_repaint_a_user_design() {
        let d = mouse(76);
        let mut settings = Settings::default();
        let draw = |settings: &Settings| {
            let badge = Badge::new(&d, settings);
            let (w, h) = badge.size(144, 56);
            badge.render(w, h, false, false, false)
        };
        let normal = draw(&settings);
        settings.dark = Some(false);
        settings.theme_light = "mint-sprout".into();
        let stock = draw(&settings);
        assert_ne!(stock, normal);
        assert!(
            stock
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] >= 1 && p[..3].iter().all(|c| *c <= p[3]))
        );
        settings.edit(&d.key).dock_style = Some("number".into());
        let chosen = draw(&settings);
        assert_ne!(chosen, stock);
        settings.theme_light = "snow".into();
        assert_eq!(draw(&settings), chosen);
        settings.edit(&d.key).dock_style = None;
        settings.edit(&d.key).dock_layout = Some(example_layout(64, 34, "shape"));
        let custom = draw(&settings);
        settings.theme_light = "berry-soda".into();
        assert_eq!(draw(&settings), custom);
    }

    #[test]
    fn custom_dimensions_scale_from_the_design_even_when_the_taskbar_limits_height() {
        let mut s = Settings::default();
        let d = mouse(68);
        let p = s.edit(&d.key);
        p.dock_size = Some("compact".into());
        p.dock_label = Some("icon".into());
        p.dock_layout = Some(example_layout(157, 31, "shape"));
        let badge = Badge::new(&d, &s);
        assert_eq!(badge.size(96, 48), (157, 31));
        assert_eq!(badge.size(120, 48), (196, 39));
        assert_eq!(badge.size(192, 59), (299, 59));
        assert_eq!(badge.size(192, 96), (314, 62));
        s.edit(&d.key).dock_layout = Some(example_layout(320, 48, "shape"));
        assert_eq!(Badge::new(&d, &s).size(768, 1024), (2560, 384));
        s.edit(&d.key).dock_layout = None;
        assert_eq!(Badge::new(&d, &s).size(96, 48), (26, 26));
    }

    #[test]
    fn custom_badge_converts_canvas_rgba_to_layered_bgra_without_an_extra_plate() {
        let mut s = Settings::default();
        let d = mouse(68);
        s.edit(&d.key).dock_layout = Some(example_layout(96, 34, "shape"));
        let badge = Badge::new(&d, &s);
        let rgba = badge.composition.as_ref().unwrap().render(96, 34);
        let pixels = badge.render(96, 34, true, false, false);
        assert_eq!(pixels.len(), 96 * 34 * 4);
        assert_eq!(pixels, badge.render(96, 34, false, false, true));
        assert_ne!(pixels, badge.render(96, 34, true, true, false));
        assert_eq!(&pixels[..4], &[0, 0, 0, 1]);
        let at = (17 * 96 + 48) * 4;
        let a = rgba[at + 3];
        assert!((127..=128).contains(&a));
        assert_eq!(&pixels[at..at + 4], &[20, 60, 100, a]);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] != 0 && p[..3].iter().all(|&c| c <= p[3]))
        );
    }

    #[test]
    fn a_named_level_never_leaks_its_sorting_weight_to_the_icon_or_text() {
        let mut s = Settings {
            language: Some("zh-CN".into()),
            ..Default::default()
        };
        let mut d = mouse(2);
        d.level = "Medium".into();
        for style in [
            "classic", "halo", "glyph", "device", "number", "battery", "ring",
        ] {
            s.edit(&d.key).dock_style = Some(style.into());
            let badge = Badge::new(&d, &s);
            assert_eq!(badge.value, "电量适中");
            assert_eq!(badge.severity, Severity::Normal);
            assert!(!matches!(badge.face, Face::Number(..)));
            let changed_weight = Device {
                percent: 91,
                ..d.clone()
            };
            assert_eq!(badge, Badge::new(&changed_weight, &s));
        }
        d.level = "Low".into();
        assert_eq!(Badge::new(&d, &s).severity, Severity::Low);
    }

    #[test]
    fn overrides_use_independent_icons_aliases_and_device_thresholds() {
        let mut d = mouse(35);
        let mut s = Settings::default();
        let pref = s.edit(&d.key);
        pref.alias = "桌面 & 麦克风".into();
        pref.display_icon = Some(DeviceIcon::Keyboard);
        pref.dock_icon = Some(DeviceIcon::Microphone);
        pref.dock_label = Some("name".into());
        pref.dock_color = Some("#69aeff".into());
        let badge = Badge::new(&d, &s);
        assert_eq!(
            badge.face,
            Face::Glyph([105, 174, 255], DeviceIcon::Microphone, Severity::Normal)
        );
        assert_eq!(badge.name, "桌面 & 麦克风");
        s.edit(&d.key).dock_icon = None;
        assert!(matches!(
            Badge::new(&d, &s).face,
            Face::Glyph(_, DeviceIcon::Keyboard, _)
        ));
        s.edit(&d.key).levels = Some([50, 35, 9]);
        assert_eq!(Badge::new(&d, &s).severity, Severity::Critical);
        s.edit(&d.key).levels = Some([0; 3]);
        d.low_signal = true;
        assert_eq!(Badge::new(&d, &s).severity, Severity::Low);
    }

    #[test]
    fn stale_and_offline_values_never_look_like_live_or_charging_measurements() {
        let s = Settings::default();
        let mut d = mouse(61);
        d.charging = true;
        let charging = Badge::new(&d, &s);
        assert_eq!(charging.mark, Some(Mark::Charging));
        assert_eq!(charging.value, "61%");
        d.cached_at = Some(10);
        d.sleep_hold_until = Some(20);
        let held = Badge::new(&d, &s);
        assert_eq!(held.value, "~61%");
        assert_eq!(held.mark, None);
        d.sleep_hold_until = None;
        assert_eq!(Badge::new(&d, &s).value, "—");
        d.connected = false;
        let offline = Badge::new(&d, &s);
        assert_eq!(offline.value, "×");
        assert_eq!(offline.mark, Some(Mark::Offline));
    }

    #[test]
    fn layered_bitmap_has_visible_text_a_hit_target_and_premultiplied_alpha() {
        let d = mouse(78);
        let mut s = Settings::default();
        s.edit(&d.key).dock_color = Some("#f14a2a".into());
        let badge = Badge::new(&d, &s);
        let (w, h) = badge.size(144, 64);
        let normal = badge.render(w, h, false, false, false);
        let hover = badge.render(w, h, false, true, false);
        let panel = badge.render(w, h, true, false, true);
        assert_eq!(normal.len(), (w * h * 4) as usize);
        assert_eq!(normal[3], 1);
        assert_ne!(normal, hover);
        assert_ne!(normal, panel);
        for data in [&normal, &hover, &panel] {
            assert!(
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] != 0 && p[..3].iter().all(|&c| c <= p[3]))
            );
        }
        // BGRA conversion on an opaque part of the glyph.
        assert!(normal.as_chunks::<4>().0.contains(&[42, 74, 241, 255]));
        let text_start = badge.layout(h).text as usize;
        assert!(normal.chunks_exact(w as usize * 4).any(|row| {
            row[text_start * 4..]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 100)
        }));
    }
}
