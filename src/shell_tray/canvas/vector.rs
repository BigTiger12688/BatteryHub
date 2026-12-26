//! Scale logical vector paths in the same layer boxes as text and images.
//! Tiny-skia uses premultiplied RGBA internally. Demultiply just once when
//! compositing the entire layer, including its stroke, at the chosen opacity.
use super::{Canvas, Region, Rgb, icons};
use batteryhub::monitor::{Geometry, IconLayer, ShapeSpec, shapes};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

pub(super) fn paint([r, g, b]: Rgb, alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, alpha);
    paint
}

pub(super) fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

impl Canvas {
    pub(super) fn vector(&mut self, area: Region, opacity: u8, draw: impl FnOnce(&mut Pixmap)) {
        let Some(mut map) = Pixmap::new(area.w as u32, area.h as u32) else {
            return;
        };
        draw(&mut map);
        let pixels = map.pixels();
        self.paint(area, opacity, |x, y| {
            let p = pixels[y * area.w + x];
            if p.alpha() == 0 {
                return [0; 4];
            }
            let color = p.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        });
    }

    pub(super) fn shape(
        &mut self,
        area: Region,
        item: &IconLayer,
        g: &Geometry,
        ink: Rgb,
        scale: f32,
    ) {
        let Some(spec) = shapes().get(&g.kind) else {
            return;
        };
        let (w, h) = (area.w as f32, area.h as f32);
        let line = (f32::from(g.width) * scale).min(w.min(h) * 0.9);
        let Some(bounds) = Rect::from_xywh(line / 2., line / 2., w - line, h - line) else {
            return;
        };
        let radius = f32::from(item.radius) * scale;
        let Some(path) = path(spec, g, bounds, radius) else {
            return;
        };
        self.vector(area, item.opacity, |map| {
            if !spec.open && !g.hollow {
                map.fill_path(
                    &path,
                    &paint(ink, 255),
                    FillRule::EvenOdd,
                    Transform::identity(),
                    None,
                );
            }
            if line > 0. {
                let color = if g.hollow || spec.open || g.stroke.is_empty() {
                    ink
                } else {
                    icons::accent(&g.stroke)
                };
                map.stroke_path(
                    &path,
                    &paint(color, 255),
                    &stroke(line),
                    Transform::identity(),
                    None,
                );
            }
        });
    }
}

fn path(spec: &ShapeSpec, g: &Geometry, b: Rect, radius: f32) -> Option<Path> {
    let mut p = PathBuilder::new();
    let (x0, y0, x1, y1) = (b.left(), b.top(), b.right(), b.bottom());
    let half = b.width().min(b.height()) / 2.;
    match g.kind.as_str() {
        "circle" => return PathBuilder::from_circle((x0 + x1) / 2., (y0 + y1) / 2., half),
        "ellipse" => return PathBuilder::from_oval(b),
        "rect" if radius <= 0. => return Some(PathBuilder::from_rect(b)),
        "rect" => {
            let r = radius.min(half);
            // Cubic control offsets for circular quarter arcs.
            let c = r * (1. - 0.552_284_8);
            p.move_to(x0 + r, y0);
            p.line_to(x1 - r, y0);
            p.cubic_to(x1 - c, y0, x1, y0 + c, x1, y0 + r);
            p.line_to(x1, y1 - r);
            p.cubic_to(x1, y1 - c, x1 - c, y1, x1 - r, y1);
            p.line_to(x0 + r, y1);
            p.cubic_to(x0 + c, y1, x0, y1 - c, x0, y1 - r);
            p.line_to(x0, y0 + r);
            p.cubic_to(x0, y0 + c, x0 + c, y0, x0 + r, y0);
        }
        _ => {
            let point = |x: f32, y: f32| {
                let (x, y) = match g.turn {
                    1 => (100. - y, x),
                    2 => (100. - x, 100. - y),
                    3 => (y, 100. - x),
                    _ => (x, y),
                };
                (x0 + x * b.width() / 100., y0 + y * b.height() / 100.)
            };
            if let ("custom", Some(vertices)) = (g.kind.as_str(), &g.vertices) {
                for (i, &[x, y]) in vertices.iter().take(16).enumerate() {
                    let (x, y) = point(f32::from(x), f32::from(y));
                    if i == 0 {
                        p.move_to(x, y);
                    } else {
                        p.line_to(x, y);
                    }
                }
            } else {
                for (i, segment) in spec.path.iter().enumerate() {
                    let at = |n| point(segment[n], segment[n + 1]);
                    let (x, y) = at(segment.len().checked_sub(2)?);
                    match segment.len() {
                        2 if i == 0 => p.move_to(x, y),
                        2 => p.line_to(x, y),
                        4 => {
                            let (ax, ay) = at(0);
                            p.quad_to(ax, ay, x, y);
                        }
                        6 => {
                            let (ax, ay) = at(0);
                            let (bx, by) = at(2);
                            p.cubic_to(ax, ay, bx, by, x, y);
                        }
                        _ => return None,
                    }
                }
            }
        }
    }
    if !spec.open {
        p.close();
    }
    p.finish()
}
