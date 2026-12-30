//! Rounded monoline symbols. Each design uses the same optical stroke,
//! transparent negative space and a separate, unobstructed charge rail.
use super::{DeviceIcon, Image, Meter, Rgb, rounded};

fn circle(x: f32, y: f32, r: f32) -> bool {
    x * x + y * y <= r * r
}

fn mark(kind: DeviceIcon, x: f32, y: f32) -> bool {
    let a = x.abs();
    let frame = |x, y, w, h, r| {
        rounded(x, y, w, h, r) && !rounded(x, y, w - 1.38, h - 1.38, (r - 1.38).max(0.25))
    };
    match kind {
        DeviceIcon::Mouse => {
            frame(x, y - 6.4, 4.65, 6.1, 4.55) || rounded(x, y - 4.25, 0.8, 1.65, 0.8)
        }
        DeviceIcon::Keyboard => {
            let key = ((x + 1.36).rem_euclid(2.72) - 1.36).abs();
            frame(x, y - 6.5, 7.75, 5.15, 2.1)
                || (a < 6.1 && (circle(key, y - 4.25, 0.73) || circle(key, y - 6.5, 0.73)))
                || rounded(x, y - 8.8, 3.55, 0.63, 0.63)
        }
        DeviceIcon::Microphone => {
            let bowl =
                rounded(x, y - 4.8, 5.42, 5.42, 5.4) && !circle(x, y - 4.8, 4.05) && y >= 5.0;
            frame(x, y - 4.15, 2.84, 4.05, 2.84)
                || bowl
                || circle(a - 4.72, y - 5., 0.69)
                || rounded(x, y - 11., 0.78, 1.52, 0.78)
        }
        DeviceIcon::Headset => {
            let arc = y <= 7.2 && circle(x, y - 7., 6.52) && !circle(x, y - 7., 5.04);
            arc || frame(a - 4.6, y - 9.1, 1.92, 3.1, 1.66)
        }
        DeviceIcon::Gamepad => {
            // Sloped grips and a shallow bridge, with a D-pad on the left.
            let side = |pad: f32| {
                let cut = (3.25 - a).max(0.) * 0.74;
                rounded(
                    x,
                    y - 6.7,
                    6.94 + (y - 6.) * 0.19 - pad,
                    5.12 - pad,
                    2.62 - pad,
                ) && y <= 11.82 - cut - pad
            };
            (side(0.) && !side(1.38))
                || rounded(x + 3.05, y - 5.8, 1.88, 0.62, 0.62)
                || rounded(x + 3.05, y - 5.8, 0.62, 1.88, 0.62)
                || circle(x - 2.41, y - 6.65, 0.85)
                || circle(x - 4.2, y - 4.87, 0.85)
        }
        DeviceIcon::Phone => {
            frame(x, y - 6.35, 3.98, 6.15, 1.95) || rounded(x, y - 9.7, 1.22, 0.56, 0.56)
        }
        DeviceIcon::Speaker => {
            frame(x, y - 6.35, 4.75, 6.15, 2.)
                || circle(x, y - 3.37, 0.9)
                || (circle(x, y - 7.62, 2.64) && !circle(x, y - 7.62, 1.32))
        }
        DeviceIcon::Laptop => {
            frame(x, y - 5.64, 6.24, 4.62, 1.66) || rounded(x, y - 10.48, 7.87, 0.86, 0.86)
        }
        DeviceIcon::Tablet => {
            frame(x, y - 6.42, 7.07, 5.52, 1.92) || circle(x - 4.29, y - 6.42, 0.76)
        }
        DeviceIcon::Battery => {
            frame(x + 0.85, y - 6.42, 6.45, 4.33, 1.85)
                || rounded(x - 7., y - 6.42, 0.68, 1.83, 0.68)
        }
    }
}

// Snap straight edges before sampling. A fraction of a pixel on either
// side of a key or an ear cup can consume the entire hole at 100% DPI.
// Coordinates are centred on the symbol, independently of the rail.
fn compact(kind: DeviceIcon, x: f32, y: f32, w: f32, h: f32) -> bool {
    let snap = |v: f32, size: f32| (v + size / 2.).round() - size / 2.;
    let sx = |v: f32| snap(v * w / 16., w);
    let sy = |v: f32| snap(v * h / 12., h);
    let a = x.abs();
    let stroke = (h / 7.).round().max(1.);
    let frame = |rx: f32, ry: f32, r: f32| {
        rounded(x, y, rx, ry, r) && !rounded(x, y, rx - stroke, ry - stroke, (r - stroke).max(0.))
    };
    match kind {
        DeviceIcon::Mouse => {
            frame(sx(5.), h / 2., sx(5.).min(h / 2.))
                || rounded(x, y - sy(-1.5), sx(1.), (h / 8.).max(1.5), sx(1.))
        }
        DeviceIcon::Keyboard => {
            let key = (a >= sx(1.) && a < sx(3.)) || (a >= sx(4.) && a < sx(6.));
            (rounded(x, y, w / 2., h / 2., h / 5.) && (a >= sx(7.) || y.abs() >= h / 2. - stroke))
                || (key && y >= sy(-3.) && y < sy(-1.))
                || (a < sx(4.) && y >= sy(1.) && y < sy(3.))
        }
        DeviceIcon::Headset => {
            let rx = sx(7.);
            let dy = y + h / 2. - rx;
            let arc = dy < 0. && circle(x, dy, rx) && !circle(x, dy, rx - stroke);
            let pad = (rx - sx(3.)) / 2.;
            let half = (h / 2. - sy(0.)) / 2.;
            arc || rounded(a - rx + pad, y - h / 2. + half, pad, half, pad * 0.65)
        }
        DeviceIcon::Microphone => {
            let r = sx(3.);
            let dy = y - (sy(2.) - h / 2.) / 2.;
            let ry = (sy(2.) + h / 2.) / 2.;
            let bowl = y - sy(-1.);
            (rounded(x, dy, r, ry, r) && !rounded(x, dy, r - stroke, ry - stroke, r - stroke))
                || (bowl >= 0. && circle(x, bowl, sx(6.)) && !circle(x, bowl, sx(6.) - stroke))
                || (a < sx(1.) && y >= sy(4.))
        }
        DeviceIcon::Phone => {
            frame(sx(4.), h / 2., stroke) || (a < sx(1.) && y >= sy(2.) && y < sy(3.))
        }
        DeviceIcon::Tablet => {
            frame(sx(8.), h / 2., stroke) || circle(a - sx(4.), y, sx(1.)) && x > 0.
        }
        DeviceIcon::Laptop => {
            let bottom = sy(3.);
            let cy = (bottom - h / 2.) / 2.;
            let ry = (bottom + h / 2.) / 2.;
            (rounded(x, y - cy, sx(6.), ry, stroke)
                && !rounded(x, y - cy, sx(6.) - stroke, ry - stroke, 0.))
                || y >= sy(4.)
        }
        DeviceIcon::Speaker => {
            let woofer = (x * x + (y - sy(1.)).powi(2)).sqrt();
            frame(sx(5.), h / 2., stroke)
                || circle(x, y - sy(-2.), sx(1.))
                || (woofer >= w / 14. && woofer <= w / 6.)
        }
        DeviceIcon::Battery => {
            let left = -sx(8.);
            let right = sx(5.);
            let rx = (right - left) / 2.;
            let dx = x - (left + right) / 2.;
            (rounded(dx, y, rx, sy(5.), stroke)
                && !rounded(dx, y, rx - stroke, sy(5.) - stroke, 0.))
                || (x >= sx(6.) && y.abs() < sy(2.))
        }
        DeviceIcon::Gamepad => {
            let u = x * 16. / w;
            let v = y * 12. / h;
            let grip = |pad: f32| {
                rounded(u, v, 7.1 + v * 0.16 - pad, 5.85 - pad, 2.9 - pad)
                    && v <= 5.85 - (3.8 - u.abs()).max(0.) * 0.74 - pad
            };
            let cross = (u + 3.5).abs();
            let row = (v + 0.5).abs();
            (grip(0.) && !grip(1.65))
                || (cross.max(row) <= 1.5 && cross.min(row) < 0.56)
                || circle(u - 2., v, 0.95)
                || circle(u - 4., v + 2., 0.95)
        }
    }
}

// The ring leaves only 8×8 pixels at 100% scaling. Use solid shapes
// and negative space here so a scaled-down outline cannot close up.
fn small(kind: DeviceIcon, x: f32, y: f32) -> bool {
    let a = x.abs();
    match kind {
        DeviceIcon::Mouse => rounded(x, y, 3., 4., 3.) && !(a < 0.85 && (-2.5..-0.5).contains(&y)),
        DeviceIcon::Keyboard => {
            rounded(x, y, 4., 3., 1.25)
                && !(y.abs() < 1.9 && ((y < -0.5 && (a - 2.).abs() > 0.6) || (y > 0.5 && a < 2.)))
        }
        DeviceIcon::Microphone => {
            rounded(x, y + 1., 1.7, 3., 1.7)
                || (y >= -0.25 && circle(x, y + 0.4, 3.7) && !circle(x, y + 0.4, 2.55))
                || (a < 0.94 && y > 2.2)
        }
        DeviceIcon::Headset => {
            (y < 1. && circle(x, y, 4.) && !circle(x, y, 2.5))
                || rounded(a - 2.7, y - 1.8, 1.3, 1.8, 0.8)
        }
        DeviceIcon::Gamepad => {
            rounded(x, y, 3.8 + y * 0.12, 2.9, 1.4)
                && !(y > 1. && a < 1.7)
                && !((x + 1.8).abs() < 0.5 && (y + 0.5).abs() < 1.45)
                && !((x + 1.8).abs() < 1.4 && (y + 0.5).abs() < 0.52)
                && !circle(x - 1.85, y + 0.6, 0.85)
        }
        DeviceIcon::Tablet => rounded(x, y, 4., 3., 1.) && !rounded(x, y, 2.85, 1.9, 0.25),
        DeviceIcon::Phone => rounded(x, y, 2.6, 4., 1.) && !rounded(x, y + 0.5, 1.55, 2.4, 0.25),
        DeviceIcon::Speaker => {
            rounded(x, y, 3., 4., 1.) && !circle(x, y + 2., 0.9) && !circle(x, y - 1., 1.6)
        }
        DeviceIcon::Laptop => {
            (a < 3. && (-3. ..2.).contains(&y) && !(a < 2. && (-2. ..1.).contains(&y)))
                || (2. ..3.).contains(&y)
        }
        DeviceIcon::Battery => rounded(x + 0.6, y, 3.2, 2.25, 0.85) || (x >= 2. && y.abs() < 1.),
    }
}

pub(in crate::shell_tray) fn glyph(
    width: usize,
    height: usize,
    ink: Rgb,
    kind: DeviceIcon,
    wide: bool,
) -> Image<'static> {
    if wide {
        let (w, h) = (width as f32, height as f32);
        let native = width >= 16 && height >= 12 && (1.25..=1.42).contains(&(w / h));
        return super::rasterize_box(width, height, 12., |x, y| {
            let y = y + 2.;
            if native {
                compact(kind, x * w / 16., y * h / 12., w, h)
            } else {
                scaled_mark(kind, x, y, true)
            }
            .then_some(ink)
        });
    }
    if width == height && width < 16 {
        return super::rasterize_box(width, height, 16., |x, y| {
            small(kind, x / 2., y / 2.).then_some(ink)
        });
    }
    if width == height && width <= 48 {
        let grid = super::grid::Grid::new(width, height);
        let factor = width as f32 / 16.;
        return super::rasterize_box(width, height, 16., |x, y| {
            grid.hit(kind, x * factor, y * factor).then_some(ink)
        });
    }
    super::rasterize_box(width, height, 16., |x, y| {
        scaled_mark(kind, x, y, false).then_some(ink)
    })
}

// Each outline has different optical bounds. Fit its actual strokes in
// 16 × 12 above the rail, or in the full 16 × 16 cell when used alone.
fn scaled_mark(kind: DeviceIcon, x: f32, y: f32, wide: bool) -> bool {
    let (cx, cy, sx, compact, full) = match kind {
        DeviceIcon::Mouse => (0., 6.4, 1.24, 0.98, 1.28),
        DeviceIcon::Keyboard => (0., 6.5, 1.025, 1.15, 1.26),
        DeviceIcon::Microphone => (0., 6.3, 1.17, 0.96, 1.26),
        DeviceIcon::Headset => (0., 6.34, 1.13, 1.01, 1.21),
        DeviceIcon::Gamepad => (0., 6.7, 1., 1.15, 1.23),
        DeviceIcon::Phone => (0., 6.35, 1.28, 0.97, 1.26),
        DeviceIcon::Speaker => (0., 6.35, 1.22, 0.97, 1.26),
        DeviceIcon::Laptop => (0., 6.18, 1.01, 1.15, 1.26),
        DeviceIcon::Tablet => (0., 6.42, 1.10, 1.08, 1.22),
        DeviceIcon::Battery => (-0.2, 6.42, 1.04, 1.25, 1.32),
    };
    let sy = if wide { compact } else { full };
    mark(kind, x / sx + cx, y / sy + cy)
}

pub(super) fn image(
    side: usize,
    meter: Meter,
    ink: Rgb,
    kind: DeviceIcon,
    light: bool,
    signal: super::Signal,
    pen: (u8, bool),
) -> Image<'static> {
    let main = if meter.severity != super::Severity::Normal {
        ink
    } else if meter.pct.is_none() {
        super::IDLE_SYMBOL
    } else {
        super::foreground(light)
    };
    // Round the same 64-unit edges as the editable two-layer preset.
    let edge = |v: usize| (side * v + 32) / 64;
    let body = if pen.1 {
        super::rounded_preset(side, (side, edge(48)), main, kind, signal, light, pen.0)
    } else {
        super::emblem(side, edge(48), main, kind, signal, light, pen)
    };
    let mut pixels = vec![0; side * side * 4];
    pixels[..body.rgba().len()].copy_from_slice(body.rgba());
    let left = edge(4);
    let top = edge(56);
    let width = edge(60) - left;
    let sample = super::super::canvas::device_rail(width, side - top, meter, ink, light, 25);
    for y in top..side {
        for x in left..left + width {
            let i = (y * side + x) * 4;
            pixels[i..i + 4].copy_from_slice(&sample(x - left, y - top));
        }
    }
    Image::new_owned(pixels, side as u32, side as u32)
}
