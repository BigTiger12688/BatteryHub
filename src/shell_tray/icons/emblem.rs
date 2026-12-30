//! Optical-size device marks for the two live battery presets.
//! Straight edges sit on the pixel grid. Curves keep subpixel coverage.
use super::{DeviceIcon, Image, Rgb, rasterize_box, rounded};
use batteryhub::Device;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Signal {
    #[default]
    Normal,
    Charging,
    Full,
    Sleeping,
    Offline,
    Held,
    Waiting,
}

impl Signal {
    pub(crate) fn of(d: &Device) -> Self {
        if d.fresh_charge_only() {
            return Self::Charging;
        }
        if d.holding() {
            return Self::Held;
        }
        if d.sleeping_for_display() {
            return Self::Sleeping;
        }
        if !d.live() {
            return if !d.connected && !d.radio_silent {
                Self::Offline
            } else {
                Self::Waiting
            };
        }
        if d.reported_full() == Some(true) {
            Self::Full
        } else if d.charging || d.level == "Charging" {
            Self::Charging
        } else {
            Self::Normal
        }
    }
}

fn shape(kind: DeviceIcon, x: f32, y: f32, unit: f32, side: f32) -> bool {
    let a = x.abs();
    let snap = |v: f32| ((v * unit + side / 2.).round() - side / 2.) / unit;
    let stroke = (1.38 * unit).max(if side > 12. && unit < 1. { 1.4 } else { 1.15 }) / unit;
    let line = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        rounded(x, y, w, h, r) && !rounded(x, y, w - stroke, h - stroke, (r - stroke).max(0.))
    };
    match kind {
        DeviceIcon::Mouse => {
            // Give the wheel a solid pixel core. Even diameters straddle
            // two columns, odd diameters have a single centre column.
            let w = snap(5.75);
            let wheel = snap(stroke * 0.56).max(0.5 / unit);
            line(x, y, w, snap(7.7), w) || rounded(x, y + 2.7, wheel, 2.05, wheel.min(1.))
        }
        DeviceIcon::Keyboard => {
            let w = snap(7.5);
            let h = snap(5.);
            let key = if side < 14. {
                (a < 1. || (a - 3.).abs() < 0.9) && y < -0.5 && y > -2.3
            } else {
                ((snap(0.65)..snap(2.35)).contains(&a) || (snap(3.55)..snap(5.25)).contains(&a))
                    && (-snap(2.45)..-snap(0.6)).contains(&y)
            };
            let space = if side < 14. {
                rounded(x, y - 1.55, 3.55, stroke * 0.5, 0.55)
            } else {
                a < snap(3.55) && (snap(0.85)..snap(2.3)).contains(&y)
            };
            line(x, y, w, h, 2.05) || key || space
        }
        DeviceIcon::Microphone => {
            line(x, y + 2.7, snap(3.), 5., 2.9)
                || (y >= -1.9 && (x.hypot(y + 1.5) - 5.55).abs() < stroke / 2.)
                || (a < stroke / 2. && y > 4. && y < 7.)
                || rounded(x, y - 6.8, 3., stroke / 2., 0.6)
        }
        DeviceIcon::Headset => {
            let w = snap(6.85);
            (y <= 1.5 && (x.hypot(y - 0.35) - w + stroke / 2.).abs() < stroke / 2.)
                || rounded(a - w + 1.6, y - 3.5, 1.6, 3., 1.2)
        }
        DeviceIcon::Speaker => {
            line(x, y, snap(5.3), 7.25, 1.9)
                || x.hypot(y + 3.55) < 1.
                || (x.hypot(y - 1.7) - 2.55).abs() < stroke / 2.
        }
        DeviceIcon::Phone => {
            line(x, y, snap(4.65), 7.55, 2.) || rounded(x, y - 4.6, 1.45, 0.62, 0.55)
        }
        DeviceIcon::Tablet => line(x, y, 7.6, snap(5.65), 1.9) || (x - 4.7).hypot(y) < 0.82,
        DeviceIcon::Battery => {
            line(x + 1., y, 6.6, snap(4.45), 1.75) || rounded(x - 7., y, 0.72, 1.86, 0.56)
        }
        DeviceIcon::Laptop => {
            line(x, y + 1.2, snap(6.25), 4.9, 1.4) || rounded(x, y - 5.65, 7.85, stroke / 2., 0.6)
        }
        DeviceIcon::Gamepad => {
            let grip = |pad: f32| {
                rounded(x, y, 7.05 + y * 0.15 - pad, 5.35 - pad, 2.8 - pad)
                    && y < 5.35 - (3.5 - a).max(0.) * 0.72 - pad
            };
            (grip(0.) && !grip(stroke))
                || rounded(x + 3.15, y + 0.6, 1.86, 0.64, 0.5)
                || rounded(x + 3.15, y + 0.6, 0.64, 1.86, 0.5)
                || (x - 2.2).hypot(y) < 0.9
                || (x - 4.1).hypot(y + 1.9) < 0.9
        }
    }
}

// Keep the battery scale independent of the symbol. A change of power
// state does not change the length, angle or low-charge warning colour.
pub(in crate::shell_tray) fn emblem(
    width: usize,
    height: usize,
    ink: Rgb,
    kind: DeviceIcon,
    signal: Signal,
    light: bool,
) -> Image<'static> {
    let w = width as f32;
    let h = height as f32;
    let wide = width > height;
    let unit = if wide
        && matches!(
            kind,
            DeviceIcon::Keyboard
                | DeviceIcon::Gamepad
                | DeviceIcon::Laptop
                | DeviceIcon::Tablet
                | DeviceIcon::Battery
        ) {
        w * 0.94 / 16.
    } else {
        h / 16.
    };
    let symbol = if matches!(signal, Signal::Charging | Signal::Full) {
        super::foreground(light)
    } else {
        ink
    };
    let accent = if light { [0, 123, 77] } else { [77, 235, 165] };
    rasterize_box(width, height, 16., |x, y| {
        let (x, y) = (x * w / 16., y * h / 16.);
        let (u, v) = (x / h, y / h);
        // Clear a small area around the status mark instead of overprinting
        // a tiny outline or drawing over the power arc.
        if signal != Signal::Normal && signal != Signal::Waiting {
            let center = if wide { 0.415 } else { 0.29 };
            let (p, q) = ((u - center) * 16., (v - 0.23) * 16.);
            if p.hypot(q) < if signal == Signal::Held { 4. } else { 4.6 } {
                let hit = match signal {
                    Signal::Charging => {
                        let (px, py) = if q < 0. { (p, q) } else { (-p, -q) };
                        (-4. ..=0.).contains(&py)
                            && px >= -2.95 - py * 0.78
                            && px <= (0.45 - py * 0.35).max(if py > -0.75 { 2.45 } else { 0. })
                    }
                    Signal::Full => {
                        let d = (p - 0.3).abs();
                        (q - (2.1 - (p + 1.15).abs())).abs() < 1.1 && d < 3.65
                    }
                    Signal::Offline => (p.abs() - q.abs()).abs() < 1. && p.abs().max(q.abs()) < 2.9,
                    Signal::Sleeping => p.hypot(q) < 3.4 && (p - 1.65).hypot(q + 1.55) > 2.95,
                    Signal::Held => p.abs() < 3. && (q - 0.75 * (p * 1.12).sin()).abs() < 0.9,
                    _ => false,
                };
                return hit.then_some(if matches!(signal, Signal::Charging | Signal::Full) {
                    accent
                } else {
                    super::foreground(light)
                });
            }
        }
        shape(kind, x / unit, y / unit, unit, w).then_some(symbol)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_flags_only_and_no_full_inference_from_a_number() {
        let mut d = Device {
            connected: true,
            percent: 100,
            ..Device::default()
        };
        assert_eq!(Signal::of(&d), Signal::Normal);
        d.inferred_full = true;
        assert_eq!(Signal::of(&d), Signal::Normal);
        d.inferred_full = false;
        d.charging = true;
        assert_eq!(Signal::of(&d), Signal::Charging);
        d.full = true;
        assert_eq!(Signal::of(&d), Signal::Full);
        d.asleep = true;
        assert_eq!(Signal::of(&d), Signal::Sleeping);
        d.cached_at = Some(10);
        d.sleep_hold_until = Some(20);
        assert_eq!(Signal::of(&d), Signal::Held);
        d.connected = false;
        assert_eq!(Signal::of(&d), Signal::Offline);
        d.radio_silent = true;
        assert_eq!(Signal::of(&d), Signal::Waiting);
    }
}
