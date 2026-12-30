//! Battery gauges for the Windows tray and taskbar. Measure gaps in the
//! local coordinates of each track so reversing or scaling leaves the
//! same number of segments and the same endpoints.
use super::super::{Meter, Severity};
use super::{Canvas, Composition, Region, Rgb, gauge_pixel, icons, mix, pixel};
use batteryhub::monitor::{GaugeStyle, IconLayer};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct Segments {
    pitch: f32,
    half: f32,
    center: f32,
}

impl Segments {
    fn new(style: GaugeStyle, extent: f32, closed: bool) -> Option<Self> {
        if style.segments <= 1 || style.gap == 0 {
            return None;
        }
        let gap = f32::from(style.gap) / 100.;
        let pitch = extent / (f32::from(style.segments) - if closed { 0. } else { gap });
        let half = pitch * (1. - gap) / 2.;
        Some(Self {
            pitch,
            half,
            center: if closed { pitch / 2. } else { half },
        })
    }

    fn coverage(self, at: f32) -> f32 {
        let phase = (at - self.center + self.pitch / 2.).rem_euclid(self.pitch);
        let distance = (phase - self.pitch / 2.).abs();
        (self.half + 0.5 - distance)
            .clamp(0., 1.)
            .min(2. * self.half)
    }
}

struct Gauge {
    style: GaugeStyle,
    ink: Rgb,
    track: Rgb,
    opacity: f32,
    progress: Option<f32>,
}

fn level_tip(meter: Meter, ink: Rgb, level: f32, light: bool) -> Rgb {
    if meter.severity == Severity::Normal && level > 0. {
        let blue = [62, 142, 255];
        let cyan = [0, 193, 218];
        let green = [29, 207, 111];
        let hue = if level < 0.6 {
            mix(blue, cyan, level / 0.6)
        } else {
            mix(cyan, green, (level - 0.6) / 0.4)
        };
        icons::visible_ink(hue, light)
    } else {
        ink
    }
}

// Preserve a visible fill or gap near either cap without collapsing
// adjacent percentages to one pixel. Everywhere else is proportional.
fn progress_end(length: f32, level: f32) -> f32 {
    let exact = length * level;
    if level <= 0. || level >= 1. {
        return exact;
    }
    let inset = 0.85_f32.min(length / 4.);
    exact
        .max(inset + exact / 2.)
        .min(length - inset - (length - exact) / 2.)
}

// Unlike the standalone ring, the centre belongs to a device symbol.
// A broken track denotes no reading. Zero retains a warning dot at the bottom.
pub(super) const HALO_WIDTH: u16 = 7;

pub(in crate::shell_tray) fn device_ring(
    side: usize,
    width: f32,
    meter: Meter,
    ink: Rgb,
    light: bool,
    metrics: super::RingMetrics,
) -> impl Fn(usize, usize) -> [u8; 4] {
    let radius = side as f32 / 2.;
    let stroke = (side as f32 * width / 64. * f32::from(metrics.weight) / 100.)
        .max(1.)
        .min(radius);
    let opacity = f32::from(metrics.track) / 100.;
    let mid = radius - stroke / 2.;
    let level = f32::from(meter.pct.unwrap_or_default()) / 100.;
    let tip = level_tip(meter, ink, level, light);
    let track = icons::foreground(light);
    let angle = if level >= 1. {
        TAU
    } else {
        progress_end(TAU * mid, level) / mid
    };
    let arc = Sector::new(angle);
    move |x, y| {
        let dx = x as f32 + 0.5 - radius;
        let dy = y as f32 + 0.5 - radius;
        let coverage = stroke / 2. + 0.5 - (dx.hypot(dy) - mid).abs();
        if coverage <= 0. {
            return [0; 4];
        }
        match meter.pct {
            None => {
                let gap = dx.abs().min(dy.abs()) - stroke * 0.45;
                pixel(
                    icons::warning_ink(meter.severity).map_or(icons::IDLE_SYMBOL, |_| ink),
                    coverage.min(gap + 0.5),
                )
            }
            Some(0) => {
                let dot = stroke / 2. + 0.5 - dx.hypot(dy - mid);
                gauge_pixel(track, opacity, ink, dot, coverage)
            }
            Some(_) => {
                let t = dx.atan2(-dy).rem_euclid(TAU) / angle;
                let color = mix(ink, tip, (t - 0.45) * 0.42);
                gauge_pixel(track, opacity, color, arc.coverage(dx, dy), coverage)
            }
        }
    }
}

// The stock face and the two editable preset layers share this exact
// raster. Keep the chosen accent at the root, tint only the advancing
// edge, and leave all three configured alert colours unmodified.
pub(in crate::shell_tray) fn device_rail(
    width: usize,
    height: usize,
    meter: Meter,
    ink: Rgb,
    light: bool,
) -> impl Fn(usize, usize) -> [u8; 4] {
    let (length, r) = (width as f32, height as f32 / 2.);
    let pct = meter.pct.unwrap_or_default();
    let level = f32::from(pct) / 100.;
    let track = icons::foreground(light);
    let tip = level_tip(meter, ink, level, light);
    let end = progress_end(length, level);
    move |x, y| {
        let pos = x as f32 + 0.5;
        let dx = (pos - length / 2.).abs();
        let dy = y as f32 + 0.5 - r;
        if pct == 0 {
            let (a, color) = if meter.pct.is_none() {
                (
                    dx.min((dx - length * 2. / 7.).abs()),
                    icons::warning_ink(meter.severity).map_or(icons::IDLE_SYMBOL, |_| ink),
                )
            } else {
                (dx, ink)
            };
            return pixel(color, r + 0.5 - a.hypot(dy));
        }
        let coverage = rounded_coverage(dx, dy, length / 2., r, r);
        let fill = mix(ink, tip, (pos / end - 0.45) * 0.42);
        gauge_pixel(track, 0.25, fill, end - x as f32, coverage)
    }
}

// Match the original symbol and the adjustable preset after the editor
// rounds both edges to logical units. Never move or scale a saved layer.
pub(super) fn centred_icon(ring: &IconLayer, icon: &IconLayer) -> bool {
    if icon.kind != "icon" || icon.opacity == 0 || icon.w != icon.h || ring.w != ring.h {
        return false;
    }
    let edge = |v| (u32::from(ring.w) * v + 3200u32) / 6400;
    std::iter::once(1600u32)
        .chain((75..=110).step_by(5).map(|percent| 3200 - 22 * percent))
        .any(|margin| {
            let inset = edge(margin);
            u32::from(icon.w) == edge(6400 - margin) - inset
                && u32::from(icon.x) == u32::from(ring.x) + inset
                && u32::from(icon.y) == u32::from(ring.y) + inset
        })
}

impl Composition {
    pub(super) fn gauge(
        &self,
        canvas: &mut Canvas,
        item: &IconLayer,
        area: Region,
        ink: Rgb,
        scale: f32,
    ) {
        let mut style = item.gauge.unwrap_or(GaugeStyle {
            vertical: false,
            reverse: false,
            start: 0,
            span: 360,
            segments: 1,
            gap: 18,
            markers: item.track_auto == Some(true),
        });
        let mut track = if item.track_auto == Some(true) {
            icons::rail(canvas.light)
        } else {
            icons::accent(&item.track)
        };
        let mut ink = ink;
        let preset = |units: u16| ((u32::from(item.w) * u32::from(units) + 32) / 64).max(1) as u16;
        if item.kind == "ring"
            && style.markers
            && style.segments == 1
            && style.start == 0
            && style.span == 360
            && !style.reverse
            && item.warning
            && item.track_auto == Some(true)
            && item.track_opacity.unwrap_or(100) == 100
            && item.tone.as_deref() == Some("adaptive")
            && item.w == item.h
            && [4, HALO_WIDTH, 8]
                .iter()
                .any(|&width| item.size == preset(width))
            && self
                .layout
                .items
                .iter()
                .any(|other| centred_icon(item, other))
        {
            let meter = Meter {
                pct: self.pct,
                severity: self.severity,
            };
            let square = area.square();
            canvas.paint(
                square,
                item.opacity,
                device_ring(
                    square.w,
                    64. * f32::from(item.size) / f32::from(item.w.max(1)),
                    meter,
                    ink,
                    canvas.light,
                    Default::default(),
                ),
            );
            return;
        }
        if item.kind == "ring" && area.w.min(area.h) <= 28 {
            let background = canvas.backing(area);
            if self.pct.is_some() {
                ink = icons::fine_stroke(ink, background);
            } else {
                track = icons::fine_stroke(track, background);
            }
            // An explicit status glyph in the centre already distinguishes
            // disconnected from waiting. A second dash would strike it out.
            if self.pct.is_none()
                && style.markers
                && self.layout.items.iter().any(|other| {
                    other.kind == "reading"
                        && other.opacity > 0
                        && canvas.region(&self.layout, other).contains_centre(area)
                })
            {
                style.markers = false;
            }
        }
        // Custom shapes, fixed colours and segmented gauges retain their
        // own fill, direction, transparency and marker semantics.
        if item.kind == "bar"
            && item.track_auto == Some(true)
            && item.tone.as_deref() == Some("adaptive")
            && item.warning
            && style.markers
            && style.segments == 1
            && !style.vertical
            && !style.reverse
            && area.w >= area.h * 4
            && item.track_opacity.unwrap_or(100) == 100
            && f32::from(item.radius) * scale + 0.5 >= area.h as f32 / 2.
        {
            let meter = Meter {
                pct: self.pct,
                severity: self.severity,
            };
            canvas.paint(
                area,
                item.opacity,
                device_rail(area.w, area.h, meter, ink, canvas.light),
            );
            return;
        }
        let gauge = Gauge {
            style,
            ink,
            track,
            opacity: f32::from(item.track_opacity.unwrap_or(100)) / 100.,
            progress: self.pct.map(|p| f32::from(p.min(100)) / 100.),
        };
        if item.kind == "ring" {
            gauge.ring(canvas, item, area.square(), scale);
        } else if style.markers && self.pct.unwrap_or_default() == 0 {
            gauge.marker(canvas, item, area, self.available);
        } else {
            gauge.bar(canvas, item, area, scale);
        }
    }
}

pub(super) fn rounded_coverage(x: f32, y: f32, cx: f32, cy: f32, radius: f32) -> f32 {
    let dx = x.abs() - cx + radius;
    let dy = y.abs() - cy + radius;
    if dx <= 0. || dy <= 0. {
        1.
    } else {
        (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.)
    }
}

impl Gauge {
    fn marker(&self, canvas: &mut Canvas, item: &IconLayer, area: Region, available: bool) {
        let unknown = self.progress.is_none();
        let tint = if !available {
            icons::IDLE_SYMBOL
        } else {
            self.ink
        };
        let (cx, cy) = (area.w as f32 / 2., area.h as f32 / 2.);
        let (along, across) = if self.style.vertical {
            (cy, cx)
        } else {
            (cx, cy)
        };
        let thin = along >= 3. * across;
        let r = if thin {
            across * 0.88
        } else {
            cx.min(cy) * 0.20
        }
        .max(0.72);
        canvas.paint(area, item.opacity, |x, y| {
            let x = (x as f32 + 0.5 - cx).abs();
            let y = (y as f32 + 0.5 - cy).abs();
            let (a, b) = if self.style.vertical { (y, x) } else { (x, y) };
            let distance = match (thin, unknown) {
                (true, true) => a.min((a - along * 4. / 7.).abs()).hypot(b),
                (true, false) => a.hypot(b),
                (false, true) => (a - 0.35 * along).max(0.).hypot(b),
                (false, false) => a.hypot((b - 0.74 * across).max(0.)),
            };
            pixel(tint, r + 0.5 - distance)
        });
    }

    fn bar(&self, canvas: &mut Canvas, item: &IconLayer, area: Region, scale: f32) {
        let (cx, cy) = (area.w as f32 / 2., area.h as f32 / 2.);
        let radius = (f32::from(item.radius) * scale).min(cx.min(cy));
        let length = if self.style.vertical {
            cy * 2.
        } else {
            cx * 2.
        };
        let sections = Segments::new(self.style, length, false);
        let mut end = self.progress.unwrap_or(0.) * length;
        if self.style.markers && end > 0. {
            // At native tray scale a short rail needs at least one source
            // pixel of charge. Do not inflate a large custom bar to 7%.
            let minimum = if item.track_auto == Some(true) && sections.is_none() {
                (length / 14.).min(4.)
            } else {
                1.
            };
            end = end.max(minimum.max(1.)).min(length);
        }
        canvas.paint(area, item.opacity, |x, y| {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let forward = if self.style.vertical {
                cy - dy
            } else {
                dx + cx
            };
            let pos = if self.style.reverse {
                length - forward
            } else {
                forward
            };
            let round = rounded_coverage(dx, dy, cx, cy, radius);
            let coverage = sections.map_or(round, |s| round * s.coverage(pos));
            gauge_pixel(
                self.track,
                self.opacity,
                self.ink,
                end - pos + 0.5,
                coverage,
            )
        });
    }

    fn ring(&self, canvas: &mut Canvas, item: &IconLayer, area: Region, scale: f32) {
        let radius = area.w as f32 / 2.;
        let size = (f32::from(item.size) * scale).max(1.).min(radius);
        let inner = radius - size;
        let mid = radius - size / 2.;
        let full = self.style.span == 360;
        let span = f32::from(self.style.span).to_radians();
        let (sin, cos) = f32::from(self.style.start).to_radians().sin_cos();
        let direction = if self.style.reverse { -1. } else { 1. };
        let track_arc = Sector::new(span);
        let fill_arc = Sector::new(self.progress.unwrap_or(0.) * span);
        let sections = Segments::new(self.style, mid * span, full);
        canvas.paint(area, item.opacity, |x, y| {
            let dx = x as f32 + 0.5 - radius;
            let dy = y as f32 + 0.5 - radius;
            let distance = dx.hypot(dy);
            if self.style.markers && self.progress.is_none() && inner > 1. && distance < inner {
                let r = (inner * 0.18).max(0.65);
                let dash = (dx.abs() - inner * 0.43).max(0.).hypot(dy);
                if dash < r + 0.5 {
                    return pixel(icons::IDLE_SYMBOL, r + 0.5 - dash);
                }
            }
            let outer = radius + 0.5 - distance;
            let edge = if inner > 0. {
                outer.min(distance - inner + 0.5)
            } else {
                outer
            };
            if edge <= 0. {
                return [0; 4];
            }
            let u = direction * (cos * dx + sin * dy);
            let v = -sin * dx + cos * dy;
            let track = track_arc.coverage(u, v);
            let segments = sections.map_or(1., |s| {
                let angle = u.atan2(-v).rem_euclid(TAU);
                s.coverage(angle.min(span) * mid)
            });
            let mut coverage = edge.min(1.) * track * segments;
            let fill = if self.style.markers && self.progress == Some(0.) {
                let dot = (size / 2. + 0.5 - u.hypot(v + mid)).clamp(0., 1.);
                coverage = coverage.max(dot);
                dot
            } else if self.progress == Some(1.) {
                1.
            } else {
                fill_arc.coverage(u, v)
            };
            gauge_pixel(self.track, self.opacity, self.ink, fill, coverage)
        });
    }
}

// Signed half-planes give antialiased ends without per-pixel trigonometry
// on the common unsegmented path.
struct Sector {
    angle: f32,
    sin: f32,
    cos: f32,
}

impl Sector {
    fn new(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self { angle, sin, cos }
    }

    fn coverage(&self, x: f32, y: f32) -> f32 {
        if self.angle <= 0. {
            return 0.;
        }
        if self.angle >= TAU {
            return 1.;
        }
        let end = -self.cos * x - self.sin * y;
        let inside = if self.angle <= TAU / 2. {
            x.min(end)
        } else {
            x.max(end)
        };
        (inside + 0.5).clamp(0., 1.)
    }
}
