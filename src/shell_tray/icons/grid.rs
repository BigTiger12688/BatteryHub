//! Hinted device outlines. The grid is in physical pixels, centred on
//! the allocated layer. Curves still use subpixel area coverage.
use super::{DeviceIcon, rounded};

pub(super) struct Grid {
    w: f32,
    h: f32,
    stroke: f32,
}

impl Grid {
    pub(super) fn new(width: usize, height: usize) -> Self {
        Self::weighted(width, height, 100)
    }
    pub(super) fn weighted(width: usize, height: usize, weight: u8) -> Self {
        // Work in physical pixels. Keep the wheel, keys and small counters open
        // even where rounding a whole stroke would double the visual weight.
        let base = if width > height {
            (height as f32 * 0.083).max(1.25)
        } else {
            (height as f32 * 0.076).max(1.08)
        };
        let stroke = (base * f32::from(weight) / 100.).clamp(0.68, (height as f32 * 0.145).max(1.));
        Self {
            w: width as f32,
            h: height as f32,
            stroke,
        }
    }

    // Size the pen from the default halo's inner box, even when the same
    // symbol occupies a wider bar or the full square. Preserve layer bounds.
    pub(super) fn preset(side: usize, height: usize, weight: u8) -> Self {
        let inner = side - 2 * crate::shell_tray::canvas::halo_inset(side, 1000);
        Self {
            w: side as f32,
            h: height as f32,
            ..Self::weighted(inner, inner, weight)
        }
    }

    pub(super) fn hit(&self, kind: DeviceIcon, x: f32, y: f32) -> bool {
        self.draw(kind, x, y, false, false)
    }
    pub(super) fn outline(&self, kind: DeviceIcon, x: f32, y: f32, detail: bool) -> bool {
        if self.w == self.h && (self.w == 10. || self.w == 12.) {
            return self.compact(kind, x, y, detail);
        }
        self.draw(kind, x, y, true, detail)
    }
    // A 16/20 px ring leaves a 10/12 px square. Hint the straight edges on
    // physical pixel boundaries; keep coverage sampling for curves and corners.
    fn compact(&self, kind: DeviceIcon, x: f32, y: f32, detail: bool) -> bool {
        let r = self.w / 2.;
        let a = x.abs();
        // Above 1.25 px, outer keys and the space bar merge into the frame.
        let t = if matches!(kind, DeviceIcon::Keyboard) {
            self.stroke.min(1.25)
        } else {
            self.stroke
        };
        let frame = |dx: f32, dy: f32, rx: f32, ry: f32, radius: f32| {
            rounded(dx, dy, rx, ry, radius)
                && !rounded(dx, dy, rx - t, ry - t, (radius - t).max(0.))
        };
        match kind {
            DeviceIcon::Mouse => {
                // Use even 8 and 10 px shells so the sides sit on whole pixels.
                let wheel = (t * 0.80).clamp(0.68, 1.);
                frame(x, y, r - 1., r, r - 1.) || rounded(x, y + r - 3., wheel, 1., wheel)
            }
            DeviceIcon::Keyboard => {
                let key = if r == 5. {
                    a < 1. || (2.0..3.0).contains(&a)
                } else {
                    (1.0..2.0).contains(&a) || (3.0..4.0).contains(&a)
                };
                frame(x, y, r, 4., r * 0.45)
                    || (key && (-2.0..-1.0).contains(&y))
                    || (a < r - 3. && (1.0..2.0).contains(&y))
            }
            DeviceIcon::Headset => {
                let bottom = r - 1.;
                (y <= 0. && (r - t..r).contains(&x.hypot(y)))
                    || ((0. ..=1.).contains(&y) && a >= r - t)
                    || frame(
                        a - r + 2.,
                        y - (bottom - 1.) / 2.,
                        2.,
                        (bottom + 1.) / 2.,
                        2.,
                    )
            }
            DeviceIcon::Microphone => {
                let arc = r - 1.;
                let dy = y + 1.;
                frame(x, y + r / 2., 2., r / 2., 2.)
                    || (dy >= 0. && (arc - t..arc).contains(&x.hypot(dy)))
                    || (a < (t * 0.75).min(1.) && dy >= arc - t * 0.5)
            }
            DeviceIcon::Gamepad => {
                let grip = |pad: f32| {
                    rounded(x, y, r + y * 0.16 - pad, 4. - pad, 2.6 - pad)
                        && y < 4. - ((r - 1. - a) * 0.82).clamp(0., 2.3) - pad
                };
                let dx = (x + if r == 5. { 2. } else { 2.5 }).abs();
                let dy = (y + 0.5).abs();
                let cross = if r == 5. {
                    dx < 1. && dy < 0.75
                } else {
                    dx.max(dy) < 1.5 && dx.min(dy) < 0.5
                };
                (grip(0.) && !grip(t))
                    || cross
                    || (x - if r == 5. { 2. } else { 2.5 }).hypot(dy) < 0.83
            }
            DeviceIcon::Phone => {
                frame(x, y, 4., r, 2.5) || (a < 2. && (r - 3.0..r - 2.0).contains(&y))
            }
            DeviceIcon::Speaker => {
                frame(x, y, 4., r, 2.)
                    || (a < 1. && (2. - r..3. - r).contains(&y))
                    || (2. - t.min(1.15)..2.).contains(&x.hypot(y - r + 4.))
            }
            DeviceIcon::Laptop => {
                frame(x, y + 1., r - 1., 3., 1.5) || (a < r - 0.5 && y >= 4. - t && y < 4.)
            }
            DeviceIcon::Tablet => {
                frame(x, y, r, 4., 2.5) || (x >= r - 3. && x < r - 2. && y.abs() < 1.)
            }
            DeviceIcon::Battery => {
                // 02's angular bolt must clear the case and any status mark.
                let dx = x + 1.;
                let room = r - 2. - t - 0.55;
                let bolt = if detail && room >= 1.2 {
                    let (u, v) = if y < 0. { (dx, y) } else { (-dx, -y) };
                    v >= -room
                        && ((u + 0.65 + v * 0.73).abs() < 0.65 || (v > -0.55 && u.abs() < 1.))
                } else {
                    false
                };
                frame(dx, y, r - 1., r - 2., 1.5) || (x >= r - 1. && y.abs() < 1.) || bolt
            }
        }
    }
    fn draw(&self, kind: DeviceIcon, x: f32, y: f32, round: bool, detail: bool) -> bool {
        let (w, h, t) = (self.w, self.h, self.stroke);
        let a = x.abs();
        let sx = |v: f32| (v + w * 0.5).round() - w * 0.5;
        let sy = |v: f32| (v + h * 0.5).round() - h * 0.5;
        let frame = |dx: f32, dy: f32, rx: f32, ry: f32, r: f32, stroke: f32| {
            rounded(dx, dy, rx, ry, r)
                && !rounded(dx, dy, rx - stroke, ry - stroke, (r - stroke).max(0.))
        };
        // Keep the corners of rectangular devices clear of the surrounding ring.
        let wide = w > h;
        // At 16 x 12 the tall, narrow silhouettes lose most of their stroke
        // to antialiasing. Compensate only on the short bar layout.
        let t = if round
            && wide
            && h <= 12.
            && matches!(
                kind,
                DeviceIcon::Mouse | DeviceIcon::Phone | DeviceIcon::Microphone
            ) {
            t * 1.19
        } else {
            t
        };
        let box_w = if wide { w * 0.49 } else { w * 0.424 };
        let stem = (t * 0.54).max(0.64);
        match kind {
            DeviceIcon::Mouse => {
                let rx = if round && wide && h <= 12. {
                    sx(h * 0.35)
                } else if round {
                    // Match the wider compact shell instead of reverting to a narrow capsule.
                    sx(h * 0.375).clamp(h * 0.36, h * 0.39)
                } else if h <= 10. {
                    h * 0.325
                } else {
                    sx(h * 0.334)
                };
                let ry = if round {
                    if wide && h <= 12. {
                        sy(h * 0.46)
                    } else {
                        h * 0.465
                    }
                } else {
                    sy(h * 0.48)
                };
                let half = (ry * if round { 0.21 } else { 0.235 }).max(1.1);
                let wheel = (t * 0.51)
                    .max(if wide { 0.9 } else { 0.68 })
                    .min((rx - t - 0.75).max(0.55));
                frame(x, y, rx, ry, rx, t)
                    || rounded(x, y + ry * 0.36, wheel, half, wheel.min(half))
            }
            DeviceIcon::Keyboard => {
                let rx = if w <= 10. {
                    w / 2.
                } else {
                    sx(if wide { box_w } else { w * 0.452 })
                };
                let ry = sy(h * if wide || h <= 12. { 0.39 } else { 0.32 });
                let border = t.min((ry - 2.75).min(rx - 3.75).max(1.));
                // Leave a fully clear column even when 4x sampling rounds a fractional
                // outline up to half coverage. Keep room for a separate space bar.
                let pad = (border - 0.12).ceil().min((ry - 3.).max(1.)).max(1.);
                // Outer keys clear the curved corners even on large and wide faces.
                let inner = rx - pad - (h * if round { 0.085 } else { 0.06 }).round().max(1.);
                let key_w = ((2. * inner - 3.) / 4.).floor().max(1.);
                let key_h = ((ry - border - 1.).floor() - 1.).clamp(1., (h / 12.).round().max(1.));
                let top = -ry + pad + 1.;
                let bottom = ry - pad - 1.;
                let keys = if inner < 3.5 {
                    a < 0.85 || (2.0..3.0).contains(&a)
                } else {
                    let start = sx((inner - 2. * key_w) / 3.).max(0.5);
                    (start..start + key_w).contains(&a) || (inner - key_w..inner).contains(&a)
                };
                frame(
                    x,
                    y,
                    rx,
                    ry,
                    (h * if round { 0.181 } else { 0.15 }).max(1.6),
                    border,
                ) || (keys && (top..top + key_h).contains(&y))
                    || if round {
                        rounded(
                            x,
                            y - bottom + key_h / 2.,
                            sx(rx * 0.45),
                            key_h / 2.,
                            key_h * 0.4,
                        )
                    } else {
                        a < sx(rx * 0.52) && (bottom - key_h..bottom).contains(&y)
                    }
            }
            DeviceIcon::Microphone => {
                let rx = sx(h * 0.185);
                let bottom = sy(0.06 * h);
                let cy = (bottom - h / 2.) / 2.;
                let arc = sx(h * if round { 0.355 } else { 0.385 });
                let dy = y - sy(-0.082 * h);
                let radius = x.hypot(dy);
                frame(x, y - cy, rx, bottom - cy, rx, t.min(rx - 0.65))
                    || (dy >= 0. && (arc - t..arc).contains(&radius))
                    || (a < stem && dy >= arc - t * 0.65)
                    || (!round && a < sx(0.2 * h) && y >= h / 2. - t.round())
            }
            DeviceIcon::Headset if round => {
                let rx = sx(h * 0.428);
                let cy = sy(-h * 0.035);
                let pad = (rx * 0.38).round().max(1.5).min(rx * 0.45);
                let bottom = sy(h * 0.421);
                let top = sy(-h * 0.093);
                let wall = t.min((pad - 0.55).max(0.94));
                (y <= cy && (rx - t..rx).contains(&x.hypot(y - cy)))
                    || (y >= cy && y <= top + pad && a >= rx - wall && a < rx)
                    || frame(
                        a - rx + pad,
                        y - (bottom + top) * 0.5,
                        pad,
                        (bottom - top) * 0.5,
                        pad,
                        wall,
                    )
            }
            DeviceIcon::Headset => {
                let rx = sx(h * 0.43);
                let r = x.hypot(y);
                let pad = (h * 0.2).round();
                let bottom = sy(h * 0.405);
                (y <= 0.12 * h && (rx - t..rx).contains(&r))
                    || rounded(
                        a - rx + pad / 2.,
                        y - bottom / 2.,
                        pad / 2.,
                        bottom / 2.,
                        pad * 0.4,
                    )
            }
            DeviceIcon::Speaker => {
                let rx = sx(h * if round { 0.36 } else { 0.325 });
                let ry = sy(h * 0.455);
                let cy = sy(0.108 * h);
                let radius = (rx - t - 0.75).min(h * if round { 0.211 } else { 0.185 });
                let woofer = x.hypot(y - cy);
                frame(x, y, rx, ry, h * if round { 0.19 } else { 0.12 }, t)
                    || x.hypot(y - sy(-h * 0.22)) < stem
                    || (radius - t.min(radius * 0.55)..radius).contains(&woofer)
            }
            DeviceIcon::Phone if round => {
                let ry = sy(h * 0.46);
                let end = ry - t.ceil() - 1.;
                frame(x, y, sx(h * 0.334), ry, h * 0.165, t)
                    || rounded(
                        x,
                        y - end + t.round() / 2.,
                        sx(h * 0.118).max(1.),
                        t.round() / 2.,
                        t.round() / 2.,
                    )
            }
            DeviceIcon::Phone => {
                let ry = sy(h * 0.47);
                frame(
                    x,
                    y,
                    sx(h * 0.30),
                    ry,
                    h * 0.135,
                    if wide && h <= 12. { 1.55 } else { t },
                ) || (a < sx(h * 0.105)
                    && (ry - t.ceil() - 1. - t.round()..ry - t.ceil() - 1.).contains(&y))
            }
            DeviceIcon::Tablet if round => {
                let rx = sx(if wide { box_w } else { w * 0.455 });
                frame(
                    x,
                    y,
                    rx,
                    sy(h * if wide { 0.44 } else { 0.365 }),
                    h * 0.19,
                    t,
                ) || rounded(x - rx + t.ceil() + 1. + stem, y, stem, h * 0.127, stem)
            }
            DeviceIcon::Tablet => {
                let rx = sx(box_w);
                frame(
                    x,
                    y,
                    rx,
                    sy(h * if wide { 0.45 } else { 0.36 }),
                    h * 0.12,
                    t,
                ) || (x - rx + t.ceil() + 1.6).hypot(y) < (t * 0.66).max(0.9)
            }
            DeviceIcon::Battery if round => {
                let right = w / 2.;
                let tab = (w * 0.076).round().max(1.);
                let gap = tab + 1.;
                let ry = sy(h * if wide { 0.36 } else { 0.29 });
                let dx = x + gap * 0.5;
                let border = t.min((ry - 1.55).max(1.));
                let room = ry - border - 0.58;
                // The small monochrome zigzag identifies a battery. Omit it
                // under status badges and where it would touch the frame.
                let zigzag = if detail && room >= 1.20 {
                    let (px, py) = if y < 0. { (dx, y) } else { (-dx, -y) };
                    py >= -room
                        && ((px + 0.47 * room + py * 0.68).abs() < stem
                            || (py > -stem && px.abs() < room * 0.56))
                } else {
                    false
                };
                frame(dx, y, right - gap * 0.5, ry, h * 0.105, border)
                    || rounded(x - right + tab / 2., y, tab / 2., sy(h * 0.114), tab * 0.35)
                    || zigzag
            }
            DeviceIcon::Battery => {
                let rx = sx(w * 0.5);
                let tab = (w * 0.08).round().max(1.);
                let gap = tab + 1.;
                frame(
                    x + gap / 2.,
                    y,
                    rx - gap / 2.,
                    sy(h * if wide { 0.34 } else { 0.255 }),
                    h * 0.10,
                    t,
                ) || (x >= rx - tab && y.abs() < sy(h * 0.12))
            }
            DeviceIcon::Laptop => {
                let base = sy(h * if wide { 0.40 } else { 0.35 });
                let top = -base;
                let bottom = base - t.round() - 1.;
                frame(
                    x,
                    y - (top + bottom) / 2.,
                    sx(box_w * 0.83),
                    (bottom - top) / 2.,
                    h * if round { 0.15 } else { 0.088 },
                    t,
                ) || (a < sx(w * if round { 0.48 } else { 0.45 })
                    && (bottom + 1.0..base).contains(&y))
            }
            DeviceIcon::Gamepad => {
                let rx = sx(box_w);
                let ry = sy(h * if wide { 0.40 } else { 0.34 });
                let grip = |pad: f32| {
                    rounded(
                        x,
                        y,
                        rx + y * if round { 0.19 } else { 0.12 } - pad,
                        ry - pad,
                        (ry * if round { 0.68 } else { 0.6 } - pad).max(0.),
                    ) && y < ry
                        - if round {
                            ((0.76 * rx - a) * 0.85).clamp(0., 0.62 * ry)
                        } else {
                            (0.54 * rx - a).max(0.) * 0.69
                        }
                        - pad
                };
                let cy = sy(-ry * 0.14);
                let cx = sx(rx * 0.44);
                let r = (rx * 0.24).max(1.35);
                let pressed = (x + cx).abs().max((y - cy).abs()) < r
                    && (x + cx).abs().min((y - cy).abs()) < (t * 0.42).max(0.56);
                let buttons = if rx < 7. {
                    (x - cx).hypot(y - cy) < 1.05
                } else {
                    ((x - cx) - r * 0.55).hypot(y - cy + r * 0.48) < t * 0.53
                        || ((x - cx) + r * 0.55).hypot(y - cy - r * 0.48) < t * 0.53
                };
                (grip(0.) && !grip(t)) || pressed || buttons
            }
        }
    }
}
