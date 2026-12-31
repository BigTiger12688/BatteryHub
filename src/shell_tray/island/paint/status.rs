use super::super::events::Status;
use super::*;

impl Layer<'_> {
    fn tone(&self, kind: Status) -> Rgb {
        let tint = match (kind, self.palette.light) {
            (Status::Sleeping, false) => [180, 173, 255],
            (Status::Sleeping, true) => [92, 74, 180],
            (Status::Disconnected, false) => [255, 157, 121],
            (Status::Disconnected, true) => [169, 62, 22],
            (Status::SignalLost, false) => [253, 200, 100],
            (Status::SignalLost, true) => [144, 85, 8],
            (Status::Error, _) => {
                return icons::alert_text(Severity::Emergency, self.palette.paper);
            }
        };
        icons::text_on(tint, self.palette.paper)
    }

    fn status_icon(&mut self, kind: Status, x: i32, y: i32, dip: i32, color: Rgb) {
        let size = self.g.px(dip) as f32;
        let unit = size / 24.;
        let mut pb = PathBuilder::new();
        let mut fill = false;
        match kind {
            Status::Disconnected => {
                pb.move_to(10.6, 5.5);
                pb.line_to(12.35, 3.75);
                pb.cubic_to(17., -0.9, 24.9, 7., 20.25, 11.65);
                pb.line_to(18.5, 13.4);
                pb.move_to(13.4, 18.5);
                pb.line_to(11.65, 20.25);
                pb.cubic_to(7., 24.9, -0.9, 17., 3.75, 12.35);
                pb.line_to(5.5, 10.6);
                for (x, y, x1, y1) in [
                    (2.5, 6., 5.8, 6.),
                    (6., 2.5, 6., 5.8),
                    (18., 18.2, 18., 21.5),
                    (18.2, 18., 21.5, 18.),
                ] {
                    pb.move_to(x, y);
                    pb.line_to(x1, y1);
                }
            }
            Status::Sleeping => {
                fill = true;
                pb.move_to(12.6, 2.);
                pb.cubic_to(8.7, 8.3, 14.6, 16.7, 22., 14.);
                pb.cubic_to(20.9, 19.65, 15., 23.2, 9.65, 21.7);
                pb.cubic_to(4.15, 20.35, 0.65, 14.95, 2.45, 9.3);
                pb.cubic_to(3.6, 4.9, 7.9, 1.95, 12.6, 2.);
                pb.close();
                pb.move_to(18.8, 2.);
                pb.cubic_to(19.5, 5.4, 19.8, 5.8, 22.7, 6.5);
                pb.cubic_to(19.8, 7.2, 19.5, 7.6, 18.8, 11.);
                pb.cubic_to(18.1, 7.6, 17.8, 7.2, 14.9, 6.5);
                pb.cubic_to(17.8, 5.8, 18.1, 5.4, 18.8, 2.);
                pb.close();
            }
            Status::SignalLost => {
                for sign in [-1., 1.] {
                    for r in [5., 10.] {
                        let a = sign * r;
                        pb.move_to(12. + 0.73 * a, 12. - 0.70 * r);
                        pb.cubic_to(
                            12. + 1.11 * a,
                            12. - 0.31 * r,
                            12. + 1.11 * a,
                            12. + 0.31 * r,
                            12. + 0.73 * a,
                            12. + 0.70 * r,
                        );
                    }
                }
                self.dot(x as f32, y as f32, unit * 2., color);
            }
            Status::Error => {
                pb.push_circle(12., 12., 9.7);
                pb.move_to(12., 7.);
                pb.line_to(12., 13.);
                self.dot(x as f32, y as f32 + unit * 4.5, unit * 1.2, color);
            }
        }
        let tr = Transform::from_row(
            unit,
            0.,
            0.,
            unit,
            x as f32 - size / 2.,
            y as f32 - size / 2.,
        );
        if let Some(path) = pb.finish() {
            if fill {
                self.map
                    .fill_path(&path, &ink(color, 255), FillRule::Winding, tr, None)
            } else {
                self.map
                    .stroke_path(&path, &ink(color, 255), &stroke(2.35), tr, None)
            }
        }
    }
}

pub(super) struct Label {
    mask: Vec<u8>,
    width: i32,
    height: i32,
    pub(super) ink: i32,
}

impl Label {
    // Measure the same antialiased glyphs that we will paint. A name that
    // would overrun even the second layout is ellipsized by DrawTextW here.
    pub(super) fn new(g: &Geometry, text: &str, width: i32, font: i32) -> Self {
        let height = g.px(24);
        let mask = text_mask(
            "",
            text,
            width,
            height,
            g.px(font).max(7),
            0,
            "Segoe UI",
            600,
            "left",
        );
        let ink = mask
            .chunks_exact(width as usize)
            .filter_map(|row| row.iter().rposition(|v| *v != 0))
            .max()
            .map_or(0, |end| end as i32 + 1);
        Self {
            mask,
            width,
            height,
            ink,
        }
    }
    pub(super) fn draw(&self, layer: &mut Layer<'_>, x: i32, cy: i32, color: Rgb) {
        layer.mask(
            Placement {
                x,
                y: cy - self.height / 2,
                w: self.width,
                h: self.height,
            },
            color,
            &self.mask,
            1,
        );
    }
}

pub(super) struct Layout {
    pub bounds: Placement,
    name: Label,
    label: Label,
    stacked: bool,
    pad: i32,
}

impl Layout {
    pub fn new(g: &Geometry, row: &Row, offset: u8) -> Self {
        let pad = if g.notch && !g.vertical { 8 } else { 0 };
        let room = g.peek.w - g.px(62 + pad) - g.px(47 + pad);
        let name = Label::new(g, &row.name, room, 15);
        let label = Label::new(g, &row.subtitle, room, 13);
        // Reserve the whole state label and device glyph before fitting the name.
        let natural = g.px(48 + pad) + name.ink + g.px(21) + g.px(44) + label.ink + g.px(12 + pad);
        let stacked = natural > g.peek.w;
        let (width, height) = if stacked {
            let text_width = name.ink.max(label.ink);
            (
                (g.peek.w - room + text_width).max(g.px(211 + 2 * pad)),
                g.px(61),
            )
        } else {
            (
                natural.max(g.px(195 + 2 * pad)),
                g.px(if g.vertical && g.notch { 58 } else { 48 }),
            )
        };
        let bounds = g.status_bounds(width, height, offset);
        Self {
            bounds,
            name,
            label,
            stacked,
            pad,
        }
    }

    pub fn draw(&self, layer: &mut Layer<'_>, icon: DeviceIcon, kind: Status) {
        let g = layer.g;
        let px = |x| g.px(x);
        let w = self.bounds.w;
        let cy = self.bounds.h / 2;
        let pad = self.pad;
        let tone = layer.tone(kind);
        let paper = layer.palette.paper;
        let ink = layer.palette.ink;
        if self.stacked {
            let cx = px(33 + pad);
            layer.dot(cx as f32, cy as f32, px(19) as f32, mix(paper, ink, 10));
            layer.glyph(icon, (cx, cy), 24, ink);
            let x = px(62 + pad);
            self.name.draw(layer, x, cy - px(10), ink);
            self.label.draw(layer, x, cy + px(10), tone);
            layer.status_icon(kind, w - px(29 + pad), cy, 23, tone);
        } else {
            layer.glyph(icon, (px(27 + pad), cy), 23, ink);
            self.name.draw(layer, px(48 + pad), cy, ink);
            let right = w - px(12 + pad);
            let x = right - self.label.ink - px(44);
            let tint = mix(paper, tone, 15);
            let color = icons::text_on(tone, tint);
            layer.line(
                &[
                    ((x + px(14)) as f32, cy as f32),
                    ((right - px(14)) as f32, cy as f32),
                ],
                px(28) as f32,
                tint,
            );
            layer.status_icon(kind, x + px(18), cy, 17, color);
            self.label.draw(layer, x + px(32), cy, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{BatteryIsland, translate};
    use super::*;
    use batteryhub::localize::builtin_languages;

    #[test]
    fn built_in_status_labels_fit_without_ellipsis() {
        let settings = BatteryIsland {
            shape: "notch".into(),
            ..Default::default()
        };
        for (dpi, width, height) in [(96, 1920, 1080), (120, 1080, 1920), (192, 3840, 2160)] {
            let g = Geometry::fit(&settings, 3, dpi, width, height).unwrap();
            let room = g.peek.w - g.px(70) - g.px(55);
            for &(locale, _) in builtin_languages() {
                for (zh, en) in [
                    ("已断开", "Disconnected"),
                    ("休眠", "Asleep"),
                    ("等待无线信号", "Waiting for signal"),
                    ("设备错误", "Device error"),
                ] {
                    let text = translate(locale, zh, en);
                    let natural = Label::new(&g, text, g.peek.w, 13);
                    let actual = Label::new(&g, text, room, 13);
                    assert!(
                        actual.ink > 0 && actual.ink == natural.ink,
                        "{text} ({locale}) at {dpi} dpi: {} vs {}",
                        actual.ink,
                        natural.ink
                    );
                }
            }
        }
    }
}
