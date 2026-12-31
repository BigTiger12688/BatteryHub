//! Text masks and device glyphs are rasterized once per visible layout. A
//! short edge transition only clips/composites the cached layers, never a
//! new GDI font, device query or webview per frame.
use super::{Content, GamePalette, Geometry, Hit, Placement, Pulse, Row, Severity, icons};
use crate::shell_tray::dock::{Badge, island_text_mask};
use batteryhub::DeviceIcon;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

mod status;

// Measure once when creating the artwork. Long translations must fit
// the same pill on every display, including fractional scale factors.
fn welcome_label(g: &Geometry, text: &str) -> status::Label {
    let room = g.peek.w - g.px(24);
    for font in (11..=16).rev() {
        let label = status::Label::new(g, text, g.peek.w * 2, font);
        if label.ink <= room {
            return label;
        }
    }
    status::Label::new(g, text, room, 11)
}

#[test]
fn welcome_fits_all_languages() {
    for dpi in [96, 120, 144, 168, 192] {
        let g = Geometry::fit(&Default::default(), 4, dpi, 1600, 900).unwrap();
        for &(locale, _) in batteryhub::localize::builtin_languages() {
            let text = super::translate(locale, "欢迎使用 BatteryHub", "Welcome to BatteryHub");
            let label = welcome_label(&g, text);
            assert!(
                label.ink > 0 && label.ink <= g.peek.w - g.px(24),
                "{locale} {dpi}"
            );
            assert!(
                status::Label::new(&g, text, g.peek.w * 2, 11).ink <= g.peek.w - g.px(24),
                "{locale} {dpi}"
            );
        }
    }
}

type Rgb = [u8; 3];

/// The resting tab is an affordance, never a battery indicator.
pub(super) fn tab_color(light: bool) -> Rgb {
    if light { [255; 3] } else { [0; 3] }
}

fn ink([r, g, b]: Rgb, alpha: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, alpha);
    p
}

fn mix(a: Rgb, b: Rgb, amount: u16) -> Rgb {
    std::array::from_fn(|i| {
        ((u16::from(a[i]) * (100 - amount) + u16::from(b[i]) * amount + 50) / 100) as u8
    })
}

fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

/// The small concave shoulders meet the physical edge tangentially. Build in
/// along-edge/depth coordinates so the same path works on all four sides.
fn silhouette(pix: &mut Pixmap, g: &Geometry, phase: f32, paper: Rgb) {
    let (width, height) = (pix.width() as f32, pix.height() as f32);
    let depth = if g.vertical { width } else { height };
    let length = if g.vertical { height } else { width };
    let mut path = PathBuilder::new();
    if g.edge_tab && phase == 0. {
        // Match EdgeNotch in IslandVisual.tsx. Tangents are horizontal at
        // the screen edge and at both ends of the narrower inside edge.
        path.move_to(0., 0.);
        path.line_to(length, 0.);
        path.cubic_to(
            length * 0.91,
            0.,
            length * 0.92,
            depth,
            length * 0.80,
            depth,
        );
        path.line_to(length * 0.20, depth);
        path.cubic_to(length * 0.08, depth, length * 0.09, 0., 0., 0.);
    } else {
        let flat = if g.notch {
            1.
        } else if g.edge_tab {
            (1. - 2. * phase).max(0.)
        } else {
            0.
        };
        let shoulder = (g.px(10) as f32).min(depth * 0.28) * flat;
        let tip = (depth / 2.).min(g.px(32) as f32);
        let radius = tip.min(length * 0.5 - shoulder);
        let r = radius * (1. - flat);
        let l = shoulder;
        let z = length - shoulder;
        path.move_to(0. + r, 0.);
        path.line_to(length - r, 0.);
        path.cubic_to(length - r * 0.45, 0., z, 0.45 * r, z, r + shoulder);
        path.line_to(z, depth - radius);
        let v = radius * 0.44771525;
        path.cubic_to(z, depth - v, z - v, depth, z - radius, depth);
        path.line_to(l + radius, depth);
        path.cubic_to(l + v, depth, l, depth - v, l, depth - radius);
        path.line_to(l, r + shoulder);
        path.cubic_to(l, 0.45 * r, r * 0.45, 0., r, 0.);
    }
    path.close();
    let flipped = if g.reverse { -1. } else { 1. };
    let offset = if g.reverse { depth } else { 0. };
    let transform = if g.vertical {
        Transform::from_row(0., 1., flipped, 0., offset, 0.)
    } else {
        Transform::from_row(1., 0., 0., flipped, 0., offset)
    };
    if let Some(contour) = path.finish() {
        pix.fill_path(
            &contour,
            &ink(paper, 255),
            FillRule::Winding,
            transform,
            None,
        );
    }
}

struct Layer<'a> {
    map: Pixmap,
    g: &'a Geometry,
    palette: GamePalette,
    muted: Rgb,
    accent: Rgb,
}

impl Layer<'_> {
    fn line(&mut self, path: &[(f32, f32)], width: f32, color: Rgb) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in path.iter().enumerate() {
            if i == 0 {
                pb.move_to(x, y)
            } else {
                pb.line_to(x, y)
            }
        }
        if let Some(p) = pb.finish() {
            self.map.stroke_path(
                &p,
                &ink(color, 255),
                &stroke(width),
                Transform::identity(),
                None,
            );
        }
    }

    fn dot(&mut self, x: f32, y: f32, r: f32, color: Rgb) {
        if let Some(circle) = PathBuilder::from_circle(x, y, r) {
            self.map.fill_path(
                &circle,
                &ink(color, 255),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn mask(&mut self, area: Placement, color: Rgb, mask: &[u8], stride: usize) {
        let width = self.map.width() as usize;
        let height = self.map.height() as i32;
        if mask.len() < (area.w * area.h) as usize * stride {
            return;
        }
        let data = self.map.data_mut();
        for y in 0..area.h {
            if !(0..height).contains(&(area.y + y)) {
                continue;
            }
            for x in 0..area.w {
                if !(0..width as i32).contains(&(area.x + x)) {
                    continue;
                }
                let coverage = mask[((y * area.w + x) as usize + 1) * stride - 1];
                if coverage == 0 {
                    continue;
                }
                let offset = ((area.y + y) as usize * width + (area.x + x) as usize) * 4;
                let a = u16::from(coverage);
                for (dst, src) in data[offset..offset + 4]
                    .iter_mut()
                    .zip(color.into_iter().chain([255]))
                {
                    *dst = ((u16::from(src) * a + u16::from(*dst) * (255 - a) + 127) / 255) as u8;
                }
            }
        }
    }

    fn text(&mut self, s: &str, rect: Placement, font: i32, weight: i32, align: &str, color: Rgb) {
        if s.is_empty() || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let size = self.g.px(font).max(7);
        let mask = island_text_mask(s, rect.w, rect.h, size, weight, align);
        self.mask(rect, color, &mask, 1);
    }

    fn glyph(&mut self, icon: DeviceIcon, center: (i32, i32), dip: i32, color: Rgb) {
        let s = self.g.px(dip);
        let glyph = icons::glyph(s as usize, s as usize, color, icon, false);
        self.mask(
            Placement {
                x: center.0 - s / 2,
                y: center.1 - s / 2,
                w: s,
                h: s,
            },
            color,
            glyph.rgba(),
            4,
        );
    }

    fn reading_ink(&self, row: &Row) -> Rgb {
        if !row.live {
            self.muted
        } else if row.severity != Severity::Normal {
            icons::alert_text(row.severity, self.palette.paper)
        } else if row.charging {
            self.accent
        } else {
            self.palette.ink
        }
    }

    fn arc(&mut self, row: &Row, center: (i32, i32), diameter: i32) {
        let (x, y) = (center.0 as f32, center.1 as f32);
        let size = self.g.px(diameter) as f32;
        let w = (size * 0.075).max(1.5);
        let radius = (size - w) * 0.5;
        let color = self.reading_ink(row);
        if let Some(pct) = row.gauge {
            let accent = if row.severity == Severity::Normal {
                self.accent
            } else {
                color
            };
            if let Some(p) = PathBuilder::from_circle(x, y, radius) {
                let track = mix(self.palette.paper, self.palette.ink, 16);
                self.map.stroke_path(
                    &p,
                    &ink(if pct == 100 { accent } else { track }, 255),
                    &stroke(w),
                    Transform::identity(),
                    None,
                );
            }
            if (1..100).contains(&pct) {
                let arc: Vec<_> = (0..=pct)
                    .map(|step| {
                        let angle = std::f32::consts::TAU * f32::from(step) / 100.;
                        (x + radius * angle.sin(), y - radius * angle.cos())
                    })
                    .collect();
                self.line(&arc, w, accent);
            }
        } else {
            self.dot(
                x,
                y,
                size * 0.5,
                mix(self.palette.paper, self.palette.ink, 8),
            );
        }
    }
    fn meter(&mut self, row: &Row, center: (i32, i32), diameter: i32) {
        self.arc(row, center, diameter);
        self.glyph(
            row.icon,
            center,
            diameter * 56 / 100,
            if row.live {
                self.palette.ink
            } else {
                self.muted
            },
        );
    }

    fn bolt(&mut self, center: (i32, i32), color: Rgb) {
        let (x, y) = (center.0 as f32, center.1 as f32);
        let unit = self.g.px(12) as f32 / 12.;
        let mut p = PathBuilder::new();
        p.move_to(x + 2. * unit, y - 7. * unit);
        for (dx, dy) in [(-5., 1.), (-1., 1.), (-2., 7.), (5., -1.), (1., -1.)] {
            p.line_to(x + dx * unit, y + dy * unit);
        }
        p.close();
        if let Some(path) = p.finish() {
            self.map.fill_path(
                &path,
                &ink(color, 255),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn compact(&mut self, content: &Content) {
        let g = self.g;
        if g.edge_tab || g.transient {
            return;
        }
        let px = |v| g.px(v);
        let (w, h) = (g.compact.w, g.compact.h);
        let padding = px(if g.notch { 10 } else { 0 });
        let feature = content.featured.and_then(|i| content.rows.get(i));
        let accent = feature.map_or(self.muted, |r| {
            if r.severity == Severity::Normal {
                self.accent
            } else {
                self.reading_ink(r)
            }
        });
        let icon_pos = if g.vertical {
            (w / 2, px(26))
        } else {
            (padding + px(22), h / 2)
        };
        let rect = if g.vertical {
            Placement {
                x: px(3),
                y: px(41),
                w: w - px(6),
                h: px(26),
            }
        } else {
            Placement {
                x: padding + px(38),
                y: 0,
                w: px(45),
                h,
            }
        };
        let Some(row) = feature else {
            self.glyph(DeviceIcon::Battery, icon_pos, 21, self.muted);
            let center = if g.vertical {
                rect.center()
            } else {
                (w - padding - px(27), h / 2)
            };
            for x in [-7, 0, 7] {
                self.dot(
                    (center.0 + px(x + 8) - px(8)) as f32,
                    center.1 as f32,
                    px(4) as f32 / 2.,
                    self.muted,
                );
            }
            return;
        };
        if g.vertical {
            self.meter(row, icon_pos, 32);
            if row.charging {
                self.bolt((w / 2, px(72)), accent)
            }
        } else {
            self.glyph(row.icon, icon_pos, 22, self.palette.ink);
            if row.gauge.is_some() {
                self.arc(row, (w - padding - px(23), h / 2), 18);
                if row.charging {
                    self.bolt((w - padding - px(23), h / 2), accent)
                }
            } else if row.charging {
                self.bolt((w - padding - px(20), h / 2), accent)
            }
        }
        // A qualitative state is never replaced with its numeric sort key.
        let named = row.gauge.is_none();
        let area = if named && !g.vertical {
            Placement {
                x: padding + px(34),
                w: px(if row.charging { 56 } else { 73 }),
                ..rect
            }
        } else {
            rect
        };
        self.text(
            row.compact_value(),
            area,
            if named {
                11
            } else if g.vertical {
                14
            } else {
                15
            },
            650,
            if g.vertical || named {
                "center"
            } else {
                "right"
            },
            accent,
        );
    }

    fn hero(&mut self, content: &Content, row: Option<&Row>) {
        let g = self.g;
        let px = |v| g.px(v);
        let cy = g.peek.h / 2;
        if content.welcome {
            let text = super::translate(
                &content.locale,
                "欢迎使用 BatteryHub",
                "Welcome to BatteryHub",
            );
            let label = welcome_label(g, text);
            label.draw(self, (g.peek.w - label.ink) / 2, cy, self.palette.ink);
            return;
        }
        let left = px(66);
        let right = g.peek.w - px(21);
        let Some(row) = row else {
            self.glyph(DeviceIcon::Battery, (px(36), cy), 28, self.muted);
            self.text(
                if content.rows.is_empty() {
                    &content.empty
                } else {
                    &content.unavailable
                },
                Placement {
                    x: left,
                    y: 0,
                    w: right - left,
                    h: 2 * cy,
                },
                16,
                600,
                "left",
                self.palette.ink,
            );
            return;
        };
        self.device_row(row, 0, cy, g.peek.w)
    }

    fn device_row(&mut self, row: &Row, x: i32, cy: i32, width: i32) {
        let g = self.g;
        let px = |v| g.px(v);
        let left = x + px(66);
        let right = x + width - px(21);
        self.meter(row, (x + px(36), cy), 39);
        let value_w = if row.value.is_empty() {
            0
        } else if !row.value.ends_with('%') {
            px(83)
        } else {
            px(63)
        };
        let allotted = right - left - value_w - px(if row.charging { 21 } else { 4 });
        let area = Placement {
            x: left,
            y: cy - px(22),
            w: allotted,
            h: px(23),
        };
        self.text(&row.name, area, 15, 650, "left", self.palette.ink);
        let color = if row.live && row.severity == Severity::Normal {
            self.accent
        } else {
            self.reading_ink(row)
        };
        let top = row.parts || !row.live;
        self.text(
            &row.subtitle,
            Placement {
                y: cy + px(1),
                h: px(19),
                w: if top { right - left } else { allotted },
                ..area
            },
            13,
            450,
            "left",
            if row.charging && !row.parts {
                color
            } else {
                self.muted
            },
        );
        let y = if top { cy - px(10) } else { cy };
        if row.charging {
            self.bolt((right - value_w - px(5), y), color)
        }
        self.text(
            &row.value,
            Placement {
                x: right - value_w,
                y: y - px(15),
                w: value_w,
                h: px(30),
            },
            if value_w > px(70) {
                13
            } else if top {
                18
            } else {
                22
            },
            650,
            "right",
            color,
        );
    }

    fn devices(&mut self, content: &Content, page: usize, hover: Option<&Hit>) {
        let g = self.g;
        let px = |v| g.px(v);
        let (x, y) = g.control().center();
        self.dot(
            x as f32,
            y as f32,
            px(15) as f32,
            mix(
                self.palette.paper,
                self.palette.ink,
                if hover == Some(&Hit::Settings) {
                    27
                } else {
                    12
                },
            ),
        );
        for dx in [0, 5, 10] {
            self.dot(
                (x - px(5) + px(dx)) as f32,
                y as f32,
                px(3) as f32 / 2.,
                self.palette.ink,
            )
        }
        if content.rows.len() < 2 {
            return;
        }
        for (i, r) in content
            .rows
            .iter()
            .skip(page * g.per_page)
            .take(g.per_page)
            .enumerate()
        {
            let area = g.row(i);
            let active = matches!(hover,Some(Hit::Device(k)) if *k==r.key);
            let cx = area.center().0;
            let cy = area.y + px(23);
            if active {
                self.dot(
                    cx as f32,
                    cy as f32,
                    px(24) as f32,
                    mix(self.palette.paper, self.palette.ink, 20),
                );
            }
            self.meter(r, (cx, cy), if active { 41 } else { 38 });
            let text = if r.live { r.compact_value() } else { "···" };
            if r.charging {
                let center = (cx + px(15), cy + px(13));
                self.dot(
                    center.0 as f32,
                    center.1 as f32,
                    px(9) as f32,
                    self.palette.paper,
                );
                self.bolt(center, self.accent)
            }
            self.text(
                text,
                Placement {
                    x: area.x + px(1),
                    y: area.y + px(44),
                    w: area.w - px(2),
                    h: px(21),
                },
                if r.gauge.is_some() { 13 } else { 11 },
                600,
                "center",
                self.reading_ink(r),
            );
        }
        if g.pages > 1 {
            for (next, hit, sign, active) in [
                (false, Hit::Previous, -1., page > 0),
                (true, Hit::Next, 1., page + 1 < g.pages),
            ] {
                if !active {
                    continue;
                }
                let (x, y) = g.nav(next).center();
                let (x, y) = (x as f32, y as f32);
                let d = px(4) as f32;
                self.line(
                    &[
                        (x - sign * d / 2., y - d),
                        (x + sign * d / 2., y),
                        (x - sign * d / 2., y + d),
                    ],
                    d * 0.48,
                    if hover == Some(&hit) {
                        self.palette.ink
                    } else {
                        self.muted
                    },
                );
            }
        }
    }
}

/// On a resting desktop only the compact artwork is allocated. Layers
/// have fixed pixel grids; opening the island does not stretch text.
pub(crate) struct Artwork {
    palette: GamePalette,
    compact: Pixmap,
    details: Option<(Pixmap, Pixmap)>,
    status: Option<(Placement, Pixmap)>,
}

impl Artwork {
    pub fn prepare(
        content: &Content,
        g: &Geometry,
        details: bool,
        page: usize,
        hover: Option<&Hit>,
        pulse: Option<&Pulse>,
    ) -> Option<Self> {
        let mut palette = content.palette();
        palette.ink = icons::fine_stroke(palette.ink, palette.paper);
        let layer = |size: Placement| {
            Some(Layer {
                map: Pixmap::new(size.w as u32, size.h as u32)?,
                g,
                palette,
                muted: icons::fine_stroke(mix(palette.paper, palette.ink, 65), palette.paper),
                accent: icons::fine_stroke(palette.accent, palette.paper),
            })
        };
        let mut closed = layer(g.compact)?;
        closed.compact(content);
        let mut status = None;
        let details = if details {
            let page = page.min(g.pages - 1);
            let mut hero = layer(g.peek)?;
            let mut dock = layer(g.panel)?;
            let rows = &content.rows[page * g.per_page..];
            let selected = if let Some(Hit::Device(key)) = hover {
                rows.iter().take(g.per_page).find(|r| &r.key == key)
            } else {
                None
            };
            if let Some(p) = pulse
                && let Some(kind) = p.status()
            {
                let layout = status::Layout::new(g, &p.0, content.config.offset);
                let mut alert = layer(layout.bounds)?;
                layout.draw(&mut alert, p.0.icon, kind);
                status = Some((layout.bounds, alert.map));
            }
            // The alert may refer to a hidden offline device. Expanding it
            // reveals the normal, current panel, never the alert as a row.
            hero.hero(
                content,
                selected
                    .or_else(|| pulse.filter(|_| status.is_none()).map(|p| &p.0))
                    .or_else(|| {
                        content
                            .featured
                            .filter(|i| *i / g.per_page == page)
                            .and_then(|i| content.rows.get(i))
                    })
                    .or_else(|| rows.first()),
            );
            dock.devices(content, page, hover);
            Some((hero.map, dock.map))
        } else {
            None
        };
        Some(Self {
            palette,
            compact: closed.map,
            details,
            status,
        })
    }

    pub fn placement(&self, g: &Geometry, progress: f32) -> Placement {
        let mut layout = *g;
        if let Some((bounds, _)) = &self.status {
            layout.peek = *bounds;
        }
        layout.at(progress)
    }

    /// Phase 0 is the resting shape, 0.5 is a short status change and 1 is
    /// interactive. Interruptions blend back from the last visible geometry.
    pub fn pixels(&self, g: &Geometry, progress: f32) -> Option<Vec<u8>> {
        let frame = self.placement(g, progress);
        let mut image = Pixmap::new(frame.w as u32, frame.h as u32)?;
        let paper = if g.edge_tab && progress == 0. {
            tab_color(self.palette.light)
        } else {
            self.palette.paper
        };
        silhouette(&mut image, g, progress, paper);
        let wide = (2. * progress).clamp(0., 1.);
        let open = (2. * progress - 1.).clamp(0., 1.);
        let mut layer = |art: &Pixmap, x: i32, y: i32, opacity: f32| {
            if opacity > 0. {
                image.draw_pixmap(
                    x,
                    y,
                    art.as_ref(),
                    &tiny_skia::PixmapPaint {
                        opacity: opacity.min(1.),
                        blend_mode: tiny_skia::BlendMode::SourceAtop,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                )
            }
        };
        let cross = ((wide - 0.32) / 0.43).clamp(0., 1.);
        if wide < 1. {
            layer(
                &self.compact,
                (frame.w - g.compact.w) / 2,
                (frame.h - g.compact.h) / 2,
                1. - cross,
            );
        }
        if let Some((hero, devices)) = &self.details {
            let pad = (g.control().x - g.peek.w).max(0) / 2;
            let x = if wide < 1. {
                (frame.w - g.peek.w) / 2
            } else {
                (open * pad as f32).round() as i32
            };
            let y = if wide < 1. {
                (frame.h - g.peek.h) / 2
            } else {
                ((g.heading() - g.peek.h) as f32 * open / 2.).round() as i32
            };
            let hero_alpha = if let Some((rect, status)) = &self.status {
                // Fade the label in only when its entire text fits. Keep the
                // same geometry if the user expands an in-flight notification.
                let reveal = ((wide - 0.86) / 0.14).clamp(0., 1.);
                layer(
                    status,
                    (frame.w - rect.w) / 2,
                    (frame.h - rect.h) / 2,
                    reveal * (1. - 2.5 * open),
                );
                (open - 0.30) / 0.50
            } else {
                cross
            };
            layer(hero, x, y, hero_alpha);
            layer(
                devices,
                (frame.w - g.panel.w) / 2,
                ((1. - open) * g.px(8) as f32).round() as i32,
                (open - 0.42) / 0.58,
            );
        }
        let mut bgra = image.take();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2)
        }
        Some(bgra)
    }
    pub fn preview(content: &Content, g: &Geometry, stage: &str) -> Option<Vec<u8>> {
        let t = match stage {
            "compact" => 0.,
            "event" => 0.5,
            "expanded" => 1.,
            _ => return None,
        };
        let pulse = if stage == "event" {
            content.preview_status()
        } else {
            None
        };
        let art = Self::prepare(content, g, t > 0., 0, None, pulse.as_ref())?;
        let frame = art.placement(g, t);
        let data = art.pixels(g, t)?;
        Some(Badge::preview_pixels(frame.w, frame.h, &data))
    }
}

#[test]
fn native_readings_fit_even_at_fractional_scales() {
    // Use the same alignment as the live layers. A wider mask gives a
    // reference with no clipping or ellipsis, including the last '%' stem.
    for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
        let g = Geometry::fit(&Default::default(), 5, dpi, 3840, 2160).unwrap();
        for (size, w, h, weight, align) in [
            (15, 45, 36, 650, "right"),
            (14, 48, 26, 650, "center"),
            (22, 63, 30, 650, "right"),
            (18, 63, 30, 650, "right"),
            (13, 58, 21, 600, "center"),
        ] {
            let width = g.px(w);
            let draw = |span| island_text_mask("100%", span, g.px(h), g.px(size), weight, align);
            let actual = draw(width);
            let extended = draw(width * 3);
            let start = width as usize * if align == "right" { 2 } else { 1 };
            assert!(actual.iter().any(|&v| v > 0));
            for (row, reference) in actual
                .chunks_exact(width as usize)
                .zip(extended.chunks_exact(width as usize * 3))
            {
                assert_eq!(
                    row,
                    &reference[start..start + width as usize],
                    "{dpi} dpi, {size} dip"
                );
                assert!(reference[..start].iter().all(|&v| v == 0));
            }
        }
    }
}

#[test]
fn small_labels_have_smooth_strokes_and_vertical_clearance() {
    for dpi in [96, 120, 144, 168, 192] {
        let g = Geometry::fit(&Default::default(), 5, dpi, 3840, 2160).unwrap();
        for (s, size, h, weight) in [
            ("无线鼠标", 15, 23, 650),
            ("已连接", 13, 19, 450),
            ("左耳 87%   右耳 95%", 13, 19, 450),
            ("BatteryHub", 15, 23, 650),
        ] {
            let w = g.px(200);
            let mask = island_text_mask(s, w, g.px(h), g.px(size), weight, "left");
            assert!(mask.iter().any(|&v| v > 0 && v < 255), "{s} at {dpi} dpi");
            let w = w as usize;
            assert!(mask[..w].iter().all(|&v| v == 0), "{s} top, {dpi} dpi");
            assert!(
                mask[mask.len() - w..].iter().all(|&v| v == 0),
                "{s} bottom, {dpi} dpi"
            );
        }
    }
}
