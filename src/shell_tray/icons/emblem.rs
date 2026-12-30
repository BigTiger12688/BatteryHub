//! Optical-size device marks for the two live battery presets.
//! Straight edges sit on the pixel grid. Curves keep subpixel coverage.
use super::{DeviceIcon, Image, Rgb, grid::Grid, rasterize_box};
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
    let grid = Grid::new(width, height);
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
            let center = if wide { 0.39 } else { 0.255 };
            let (p, q) = ((u - center) * 16., (v - 0.21) * 16.);
            if p.hypot(q) < if signal == Signal::Held { 4. } else { 4.55 } {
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
        grid.hit(kind, x, y).then_some(symbol)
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
