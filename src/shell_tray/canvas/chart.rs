use super::{
    Canvas, Region, Rgb, icons,
    vector::{paint, stroke},
};
use batteryhub::{
    history::ChartPoint,
    monitor::{ChartStyle, IconLayer},
};
use tiny_skia::{FillRule, LineCap, PathBuilder, StrokeDash, Transform};

// Mirror the SVG plot geometry used in the editor. A full scale is the
// default. Zooming in never implies a finer reading than whole percentages.
fn range(points: &[ChartPoint], auto: bool) -> (f32, f32) {
    if !auto || points.is_empty() {
        return (0., 100.);
    }
    let (min, max) = points.iter().fold((100u8, 0u8), |(a, b), p| {
        (a.min(p.percent), b.max(p.percent))
    });
    (
        f32::from(min.saturating_sub(5)),
        f32::from(max.saturating_add(5).min(100)),
    )
}

#[derive(Default)]
struct InkPaths {
    line: PathBuilder,
    dots: PathBuilder,
    active: bool,
}

impl Canvas {
    pub(super) fn chart(
        &mut self,
        area: Region,
        item: &IconLayer,
        style: &ChartStyle,
        data: &[ChartPoint],
        ink: Rgb,
        scale: f32,
    ) {
        let (w, h) = (area.w as f32, area.h as f32);
        let thickness = (f32::from(style.width) * scale)
            .max(0.8)
            .min(w.min(h) * 0.75);
        let radius = (thickness * 0.9).min(w.min(h) * 0.45);
        let pad = if style.dots { radius } else { thickness / 2. };
        let base = h - pad;
        let tx = Transform::identity();
        self.vector(area, item.opacity, |map| {
            if data.len() < 2 {
                // Missing history must be distinguishable from a flat reading
                // without leaving a chart-only notification icon invisible.
                let mut dash = PathBuilder::new();
                dash.move_to(w * 0.28, h * 0.5);
                dash.line_to(w * 0.72, h * 0.5);
                if let Some(path) = dash.finish() {
                    map.stroke_path(
                        &path,
                        &paint(ink, 190),
                        &stroke(thickness.max(h * 0.075)),
                        tx,
                        None,
                    );
                }
                return;
            }
            if style.grid {
                let mut grid = PathBuilder::new();
                for i in 1..=3 {
                    let y = pad + (h - pad * 2.) * i as f32 / 4.;
                    grid.move_to(pad, y);
                    grid.line_to(w - pad, y);
                }
                if let Some(path) = grid.finish() {
                    map.stroke_path(&path, &paint(ink, 54), &stroke(scale.max(0.7)), tx, None);
                }
            }
            let (low, high) = range(data, style.auto);
            let at = |p: &ChartPoint| {
                (
                    pad + (w - 2. * pad) * f32::from(p.at) / 10_000.,
                    base - (h - 2. * pad) * (f32::from(p.percent) - low) / (high - low).max(1.),
                )
            };
            let mut area_path = PathBuilder::new();
            let mut guides = PathBuilder::new();
            let mut paths: [InkPaths; 2] = Default::default();
            let mut start = 0.;
            let mut fill = false;
            let mut last = (0., 0.);
            let color = |p: &ChartPoint| usize::from(!style.charging.is_empty() && p.charging);
            for (i, p) in data.iter().enumerate() {
                let (x, y) = at(p);
                let begin = i == 0 || p.gap;
                let end = data.get(i + 1).is_none_or(|q| q.gap);
                let group = color(p);
                if style.mode == "bars" {
                    if base > y {
                        paths[group].line.move_to(x, base);
                        paths[group].line.line_to(x, y);
                    } else {
                        paths[group].dots.push_circle(x, y, thickness / 2.);
                    }
                } else {
                    if begin {
                        if i > 0 && p.bridge && x > last.0 {
                            guides.move_to(last.0, last.1);
                            guides.line_to(x, y);
                        }
                        start = x;
                        for path in &mut paths {
                            path.active = false;
                        }
                        // Each run is scanned once. A narrow sliver of area
                        // fill is easily misread as a drop to the baseline.
                        fill = style.mode == "area"
                            && data[i + 1..]
                                .iter()
                                .take_while(|q| !q.gap)
                                .last()
                                .is_some_and(|q| {
                                    at(q).0 - start >= (4. * scale).max(2. * thickness).max(h / 10.)
                                });
                        if fill {
                            area_path.move_to(x, base);
                            area_path.line_to(x, y);
                        }
                    } else {
                        let k = color(&data[i - 1]) & group;
                        paths[1 - k].active = false;
                        let path = &mut paths[k];
                        if !path.active {
                            path.line.move_to(last.0, last.1);
                        }
                        if style.mode == "step" {
                            path.line.line_to(x, last.1);
                        }
                        path.line.line_to(x, y);
                        path.active = true;
                        if fill {
                            area_path.line_to(x, y);
                            if end {
                                area_path.line_to(x, base);
                                area_path.line_to(start, base);
                                area_path.close();
                            }
                        }
                    }
                    if begin && end && !style.dots {
                        let spacing = 2. * (radius + scale);
                        let crowded = (i > 0 && x - last.0 <= spacing)
                            || data.get(i + 1).is_some_and(|q| at(q).0 - x <= spacing);
                        paths[group].dots.push_circle(
                            x,
                            y,
                            if crowded { thickness / 2. } else { radius },
                        );
                    }
                }
                if style.dots {
                    paths[group].dots.push_circle(x, y, radius);
                }
                last = (x, y);
            }
            if let Some(path) = area_path.finish() {
                map.fill_path(&path, &paint(ink, 48), FillRule::Winding, tx, None);
            }
            if let Some(path) = guides.finish() {
                let mut pen = stroke((1.5 * scale).min(thickness * 0.8).max(0.6));
                let dash = (2. * scale).max(1.5);
                pen.dash = StrokeDash::new(vec![dash, dash], 0.);
                pen.line_cap = LineCap::Butt;
                map.stroke_path(&path, &paint(ink, 140), &pen, tx, None);
            }
            for (i, paths) in paths.into_iter().enumerate() {
                let color = if i == 0 || style.charging.is_empty() {
                    ink
                } else {
                    icons::accent(&style.charging)
                };
                let brush = paint(color, 255);
                if let Some(line) = paths.line.finish() {
                    map.stroke_path(&line, &brush, &stroke(thickness), tx, None);
                }
                if let Some(dots) = paths.dots.finish() {
                    map.fill_path(&dots, &brush, FillRule::Winding, tx, None);
                }
            }
        });
    }
}
