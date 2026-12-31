//! Standalone taskbar artwork. Fit the outline to the actual monitor pixels,
//! without interpolating the notification area's preset masks.
use super::super::Image;
use super::{
    Rgb,
    icons::{self, rounded},
};
use batteryhub::DeviceIcon;

pub(crate) fn draw(
    side: usize,
    kind: DeviceIcon,
    ink: Rgb,
    weight: u8,
    round: bool,
) -> Image<'static> {
    if !round || side < 15 {
        return icons::emblem(
            side,
            side,
            ink,
            kind,
            icons::Signal::Normal,
            true,
            (weight, round),
        );
    }
    let n = side as f32;
    let half = n / 2.;
    let snap = |v: f32| (v + half).round() - half;
    let pen = ((n * 0.055).max(1.) * f32::from(weight) / 100.).max(0.75);
    let line = if (pen - pen.round()).abs() < 0.15 {
        pen.round()
    } else {
        pen
    };
    let frame = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        let r = r.min(w).min(h);
        rounded(x, y, w, h, r) && !rounded(x, y, w - line, h - line, (r - line).max(0.))
    };
    icons::rasterize_box(side, side, 16., |u, v| {
        let x = u * n / 16.;
        let y = v * n / 16.;
        let a = x.abs();
        let top = snap(n * 0.46);
        let wide = half;
        let stem = (line.round() / 2.).max(0.5);
        // A one-pixel vertical centre line belongs on a pixel centre.
        let c = (half + stem).round() - half - stem;
        let hit = match kind {
            DeviceIcon::Mouse => {
                let rx = snap(n * 0.34);
                let half_wheel = (n * 0.105).round().min((top - line - 1.) * 0.5);
                let wheel_y = -top + line.ceil() + 1. + half_wheel;
                frame(x, y, rx, top, n * 0.295)
                    || rounded(x - c, y - wheel_y, stem, half_wheel, stem)
            }
            DeviceIcon::Headset => {
                let r = snap(n * 0.425);
                let cy = snap(-n * 0.025);
                let ear = (n * 0.13).round();
                let base = snap(n * 0.40);
                (y < cy && (r - line..r).contains(&x.hypot(y - cy)))
                    || ((cy..cy + ear).contains(&y) && (r - line..r).contains(&a))
                    || frame(
                        a - r + ear,
                        y - (base + cy) * 0.5,
                        ear,
                        (base - cy) * 0.5,
                        ear * 0.68,
                    )
            }
            DeviceIcon::Keyboard => {
                let ry = snap(n * 0.35);
                let pitch = (n * 0.19).round();
                let dot = (n * 0.085).round().max(1.);
                let center = |at: f32| snap(at - dot / 2.) + dot / 2.;
                frame(x, y, wide, ry, n * 0.13)
                    || ((y - center(-n * 0.1)).abs() <= dot * 0.5
                        && (a - center(pitch * 0.5))
                            .abs()
                            .min((a - center(pitch * 1.5)).abs())
                            <= dot * 0.5)
                    || (a < snap(n * 0.22) && (snap(n * 0.08)..snap(n * 0.08) + line).contains(&y))
            }
            DeviceIcon::Microphone => {
                let rx = snap(n * 0.18);
                let r = snap(n * 0.34);
                let dy = y + snap(n * 0.065);
                frame(x, y + top * 0.38, rx, top * 0.62, rx)
                    || (dy >= 0. && (r - line..r).contains(&x.hypot(dy)))
                    || ((x - c).abs() < stem && dy > r - line && y < top)
                    || (a < snap(n * 0.16) && (top - line..top).contains(&y))
            }
            DeviceIcon::Gamepad => {
                let grip = |p: f32| {
                    rounded(x, y, wide * 0.95 + y * 0.13 - p, n * 0.34 - p, n * 0.17 - p)
                        && y < n * 0.34 - p - ((n * 0.31 - a) * 0.85).clamp(0., n * 0.10)
                };
                let dx = (x + n * 0.19).abs();
                let dy = (y + n * 0.03).abs();
                (grip(0.) && !grip(line))
                    || (dx.min(dy) < line / 2. && dx.max(dy) < n * 0.11)
                    || (x - n * 0.15).hypot(y - n * 0.03) < n * 0.046
                    || (x - n * 0.28).hypot(y + n * 0.08) < n * 0.046
            }
            DeviceIcon::Phone => {
                frame(x, y, snap(n * 0.29), wide, n * 0.12)
                    || (a < snap(n * 0.10) && (wide - 3. * line..wide - 2. * line).contains(&y))
            }
            DeviceIcon::Speaker => {
                frame(x, y, snap(n * 0.34), wide, n * 0.11)
                    || x.hypot(y + n * 0.21) < n * 0.061
                    || (n * 0.16 - line..n * 0.16).contains(&x.hypot(y - n * 0.14))
            }
            DeviceIcon::Laptop => {
                frame(x, y + snap(n * 0.055), top, snap(n * 0.31), n * 0.08)
                    || (a < wide && (snap(n * 0.35)..snap(n * 0.35) + line).contains(&y))
            }
            DeviceIcon::Tablet => {
                frame(x, y, wide, snap(n * 0.38), n * 0.1)
                    || ((wide - 3. * line..wide - 2. * line).contains(&x) && y.abs() < n * 0.10)
            }
            DeviceIcon::Battery => {
                let dx = x + (n * 0.05).round();
                let r = snap(n * 0.415);
                frame(dx, y, r, snap(n * 0.30), n * 0.09)
                    || (dx > r + line * 0.5 && dx < r + line * 2. && y.abs() < n * 0.11)
                    || (y.abs() < n * 0.14
                        && (dx + y * 0.68 - y.signum() * n * 0.04).abs() < n * 0.06)
            }
        };
        hit.then_some(ink)
    })
}
