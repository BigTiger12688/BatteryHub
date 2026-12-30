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
        // 16/20/24/28/32 px rings leave 10/12/16/18/22 px for the symbol.
        let stroke = match height {
            0..=12 => 1.25,
            13..=14 => 1.375,
            15..=17 => 1.5,
            18..=20 => 1.75,
            21..=24 => 2.,
            _ => height as f32 * 0.0875,
        };
        Self {
            w: width as f32,
            h: height as f32,
            stroke,
        }
    }

    pub(super) fn hit(&self, kind: DeviceIcon, x: f32, y: f32) -> bool {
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
        let box_w = if wide { w * 0.49 } else { w * 0.424 };
        let stem = sx(t * 0.55).max(0.5);
        match kind {
            DeviceIcon::Mouse => {
                let rx = if h <= 10. {
                    sx(h * 0.32)
                } else {
                    sx(h * 0.356)
                };
                let ry = sy(h * 0.48);
                let top = (-ry + t.ceil() + 1.).max(sy(-0.30 * h));
                let bottom = sy(-0.045 * h).max(top + 2.);
                frame(x, y, rx, ry, rx, t)
                    || rounded(
                        x,
                        y - (top + bottom) / 2.,
                        stem,
                        (bottom - top) / 2.,
                        stem.min(1.),
                    )
            }
            DeviceIcon::Keyboard => {
                let rx = if w <= 10. { w / 2. } else { sx(box_w) };
                let ry = sy(h * if wide || h <= 10. { 0.395 } else { 0.33 });
                // Reserve at least one empty pixel on all four sides of
                // the key row, including the 10x8 keyboard inside a 16px ring.
                let border = t.round().min(((2. * ry - 5.) / 2.).floor()).max(1.);
                let inner = rx - border - 1.;
                let key_w = ((2. * inner - 3.) / 4.).floor().max(1.);
                let key_h = ((ry - border - 1.).floor() - 1.).clamp(1., (h / 10.).round().max(1.));
                let top = -ry + border + 1.;
                let bottom = ry - border - 1.;
                if ry < 4. {
                    return frame(x, y, rx, ry, 1.6, 1.)
                        || (y.abs() < 1. && (a < stem || (inner - 1.0..inner).contains(&a)));
                }
                let keys = if inner < 3.5 {
                    a < stem || (inner - 1.0..inner).contains(&a)
                } else {
                    let start = sx((inner - 2. * key_w) / 3.).max(0.5);
                    (start..start + key_w).contains(&a) || (inner - key_w..inner).contains(&a)
                };
                frame(x, y, rx, ry, (h * 0.112).max(1.8), border)
                    || (keys && (top..top + key_h).contains(&y))
                    || (a < sx(rx * 0.54) && (bottom - key_h..bottom).contains(&y))
            }
            DeviceIcon::Microphone => {
                let rx = sx(h * 0.185);
                let bottom = sy(0.06 * h);
                let cy = (bottom - h / 2.) / 2.;
                let arc = sx(h * 0.385);
                let dy = y - sy(-0.082 * h);
                let radius = x.hypot(dy);
                frame(x, y - cy, rx, bottom - cy, rx, t.min(rx - 0.65))
                    || (dy >= 0. && (arc - t..arc).contains(&radius))
                    || (a < stem && dy >= arc - t * 0.65)
                    || (a < sx(0.2 * h) && y >= h / 2. - t.round())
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
                let rx = sx(h * 0.325);
                let ry = sy(h * 0.455);
                let cy = sy(0.108 * h);
                let radius = (rx - t - 0.75).min(h * 0.185);
                let woofer = x.hypot(y - cy);
                frame(x, y, rx, ry, h * 0.12, t)
                    || x.hypot(y - sy(-h * 0.22)) < stem
                    || (radius - t.min(radius * 0.55)..radius).contains(&woofer)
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
                    h * 0.088,
                    t,
                ) || (a < sx(w * 0.45) && (bottom + 1.0..base).contains(&y))
            }
            DeviceIcon::Gamepad => {
                let rx = sx(box_w);
                let ry = sy(h * if wide { 0.40 } else { 0.34 });
                let grip = |pad: f32| {
                    rounded(
                        x,
                        y,
                        rx + y * 0.12 - pad,
                        ry - pad,
                        (ry * 0.6 - pad).max(0.),
                    ) && y < ry - (0.54 * rx - a).max(0.) * 0.69 - pad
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
