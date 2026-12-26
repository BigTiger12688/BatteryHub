//! Rounded monoline symbols. Each design uses the same optical stroke,
//! transparent negative space and a separate, unobstructed charge rail.
use super::{DeviceIcon, Image, Meter, Rgb, rasterize, rounded};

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
            let arc = y <= 7.7 && circle(x, y - 7., 6.52) && !circle(x, y - 7., 5.04);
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

pub(in crate::shell_tray) fn glyph(
    width: usize,
    height: usize,
    ink: Rgb,
    kind: DeviceIcon,
    wide: bool,
) -> Image<'static> {
    if wide {
        return super::rasterize_box(width, height, |x, y| {
            wide_mark(kind, x, (y + 8.) * 0.75).then_some(ink)
        });
    }
    // Use the space freed by the rail for taller silhouettes.
    let scale = match kind {
        DeviceIcon::Phone | DeviceIcon::Mouse | DeviceIcon::Microphone | DeviceIcon::Speaker => {
            1.22
        }
        DeviceIcon::Headset => 1.16,
        _ => 1.,
    };
    super::rasterize_box(width, height, |x, y| {
        mark(kind, x / scale, y / scale + 6.4).then_some(ink)
    })
}

// The 4:3 layer and the symbol above the built-in rail share one drawing.
fn wide_mark(kind: DeviceIcon, x: f32, y: f32) -> bool {
    let height = match kind {
        DeviceIcon::Keyboard
        | DeviceIcon::Gamepad
        | DeviceIcon::Laptop
        | DeviceIcon::Tablet
        | DeviceIcon::Battery => 0.97,
        DeviceIcon::Headset | DeviceIcon::Microphone => 0.94,
        DeviceIcon::Phone | DeviceIcon::Speaker => 0.95,
        _ => 0.92,
    };
    let x = if kind == DeviceIcon::Phone {
        x / 1.06
    } else {
        x
    };
    mark(kind, x, y / height)
}

pub(super) fn image(
    side: usize,
    meter: Meter,
    ink: Rgb,
    kind: DeviceIcon,
    light: bool,
) -> Image<'static> {
    let main = if meter.pct.is_none() {
        [135, 146, 161]
    } else {
        super::foreground(light)
    };
    let track = super::rail(light);
    // Leave rows 12 and 13 completely clear on a 16px taskbar. A one-pixel
    // gap gets blended away when Explorer reduces the 32px source bitmap.
    const RAIL: f32 = 12.;
    const MID: f32 = 14.94;
    let fill = RAIL * f32::from(meter.pct.unwrap_or_default()) / 100.;
    rasterize(side, |x, y| {
        let y = y + 8.;
        if y < 12. {
            return wide_mark(kind, x, y).then_some(main);
        }
        if meter.pct.is_none() {
            let dot = x.abs();
            return (circle(x, y - MID, 0.88) || circle(dot - 4., y - MID, 0.88)).then_some(main);
        }
        if meter.pct == Some(0) {
            return circle(x, y - MID, 0.94).then_some(ink);
        }
        // Clip both colours to one capsule. Even a 1% accent stays inside
        // the track, leaving no notch at the join or tail at full charge.
        rounded(x, y - MID, RAIL / 2., 0.88, 0.88).then_some(if x + RAIL / 2. < fill.max(1.) {
            ink
        } else {
            track
        })
    })
}
