//! Imported art is normalized to a small RGBA square before it reaches the
//! native renderer. Resample in premultiplied space so hidden RGB at transparent
//! edges cannot tint the icon. Tauri consumes straight (unassociated) RGBA.
use super::{Meter, icons::warning_ink};
use tauri::image::Image;

const SOURCE: usize = 64;
type Pixel = [f32; 4];

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn decode(hex: &str) -> Option<Vec<Pixel>> {
    if hex.len() != SOURCE * SOURCE * 8 {
        return None;
    }
    let mut pixels = Vec::with_capacity(SOURCE * SOURCE);
    let mut visible = false;
    for bytes in hex.as_bytes().as_chunks::<8>().0 {
        let channel =
            |i: usize| -> Option<u8> { Some(nibble(bytes[i])? * 16 + nibble(bytes[i + 1])?) };
        let alpha = channel(6)?;
        visible |= alpha != 0;
        let a = f32::from(alpha) / 255.;
        pixels.push([
            f32::from(channel(0)?) * a,
            f32::from(channel(2)?) * a,
            f32::from(channel(4)?) * a,
            f32::from(alpha),
        ]);
    }
    visible.then_some(pixels)
}

// The same sampling weights apply on both axes. Use exact coverage of each
// source texel for reductions, bilinear interpolation between centres for
// enlargements. Coordinates are integer multiples of 1 / (2 * side).
fn weights(i: usize, side: usize) -> Vec<(usize, f32)> {
    if side <= SOURCE {
        let start = i * SOURCE;
        let end = start + SOURCE;
        return (start / side..end.div_ceil(side))
            .map(|j| {
                let overlap = end.min((j + 1) * side) - start.max(j * side);
                (j, overlap as f32 / SOURCE as f32)
            })
            .collect();
    }
    let scale = 2 * side;
    let centre = ((2 * i + 1) * SOURCE).saturating_sub(side);
    let left = centre / scale;
    if left >= SOURCE - 1 {
        return vec![(SOURCE - 1, 1.)];
    }
    let t = (centre % scale) as f32 / scale as f32;
    vec![(left, 1. - t), (left + 1, t)]
}

fn warning(pixel: &mut Pixel, x: usize, y: usize, side: usize, color: Pixel, light: bool) {
    let n = side as f32;
    let radius = 0.22 * n;
    let centre = n - radius - 0.02 * n;
    let distance = (x as f32 + 0.5 - centre).hypot(y as f32 + 0.5 - centre);
    let coverage = |r: f32| (r + 0.5 - distance).clamp(0., 1.);
    let outer = coverage(radius);
    if outer == 0. {
        return;
    }
    // Two concentric keylines distinguish the dot even when artwork and
    // taskbar have opposite tones. Include the alpha channel in compositing.
    let dark = [14., 22., 34., 255.];
    let white = [250., 252., 255., 255.];
    let (edge, inset) = if light { (dark, white) } else { (white, dark) };
    let inner = coverage(radius * 0.79);
    let fill = coverage(radius * 0.60);
    for c in 0..4 {
        pixel[c] = pixel[c] * (1. - outer)
            + edge[c] * (outer - inner)
            + inset[c] * (inner - fill)
            + color[c] * fill;
    }
}

pub(super) fn image(hex: &str, side: usize, meter: Meter, light: bool) -> Option<Image<'static>> {
    if !(1..=256).contains(&side) || meter.pct.is_some_and(|p| p > 100) {
        return None;
    }
    let dot = warning_ink(meter.severity).map(|ink| {
        let [r, g, b] = ink.map(f32::from);
        ([r, g, b, 255.], light)
    });
    resample(hex, side, meter.pct.is_none(), dot)
}

// A custom layout handles warnings and opacity per layer. The imported art
// itself should have neither an automatic warning badge nor an offline tint.
pub(super) fn layer(hex: &str, side: usize) -> Option<Image<'static>> {
    if !(1..=1024).contains(&side) {
        return None;
    }
    resample(hex, side, false, None)
}

fn resample(
    hex: &str,
    side: usize,
    offline: bool,
    dot: Option<(Pixel, bool)>,
) -> Option<Image<'static>> {
    let source = decode(hex)?;
    let axis: Vec<_> = (0..side).map(|i| weights(i, side)).collect();
    let mut pixels = Vec::with_capacity(side * side * 4);
    for (y, rows) in axis.iter().enumerate() {
        for (x, cols) in axis.iter().enumerate() {
            let mut pixel = [0.; 4];
            for &(sy, wy) in rows {
                for &(sx, wx) in cols {
                    let sample = source[sy * SOURCE + sx];
                    for c in 0..4 {
                        pixel[c] += sample[c] * (wx * wy);
                    }
                }
            }
            if offline {
                pixel.iter_mut().for_each(|v| *v *= 0.48);
            }
            if let Some((color, light)) = dot
                && x >= side / 2
                && y >= side / 2
            {
                warning(&mut pixel, x, y, side, color, light);
            }
            let a = pixel[3].round() as u8;
            if a == 0 {
                pixels.extend_from_slice(&[0; 4]);
            } else {
                for rgb in &pixel[..3] {
                    pixels.push((rgb * 255. / pixel[3]).round() as u8);
                }
                pixels.push(a);
            }
        }
    }
    Some(Image::new_owned(pixels, side as u32, side as u32))
}

#[cfg(test)]
mod tests {
    use super::super::Severity;
    use super::*;

    fn normal() -> Meter {
        Meter {
            pct: Some(70),
            severity: Severity::Normal,
        }
    }

    #[test]
    fn rejects_invalid_bytes_dimensions_and_invisible_art() {
        let source = "A0f013FF".repeat(SOURCE * SOURCE);
        for side in [0, 257, usize::MAX] {
            assert!(image(&source, side, normal(), false).is_none());
        }
        for invalid in [
            source[2..].to_string(),
            format!("#{source}"),
            "caFeF000".repeat(SOURCE * SOURCE),
            "00+100FF".repeat(SOURCE * SOURCE),
            "023467é".repeat(SOURCE * SOURCE),
            format!("{}x", &source[..source.len() - 1]),
        ] {
            assert!(image(&invalid, 32, normal(), true).is_none());
        }
    }

    #[test]
    fn straight_rgba_and_offline_opacity_survive_arbitrary_scale_factors() {
        let source = "aBcDef80".repeat(SOURCE * SOURCE);
        for side in [1, 16, 23, 64, 79, 256] {
            let picture = image(&source, side, normal(), true).unwrap();
            assert_eq!(picture.rgba().len(), side * side * 4);
            assert!(
                picture
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [171, 205, 239, 128])
            );
        }
        let offline = Meter {
            pct: None,
            ..normal()
        };
        let picture = image(&source, 32, offline, false).unwrap();
        assert_eq!(&picture.rgba()[..4], &[171, 205, 239, 61]);
    }

    #[test]
    fn filtering_uses_coverage_and_never_bleeds_transparent_colors() {
        let source = ("ff0000ff".repeat(32) + &"0000ff00".repeat(32)).repeat(64);
        for side in [1, 19, 99] {
            let picture = image(&source, side, normal(), true).unwrap();
            let middle = side / 2 * 4;
            assert_eq!(&picture.rgba()[middle..middle + 4], &[255, 0, 0, 128]);
            assert!(picture.rgba().as_chunks::<4>().0.iter().all(|p| p[2] == 0));
        }
    }

    #[test]
    fn warning_colors_and_outlines_remain_visible_on_black_and_white() {
        for (severity, expected) in [
            (Severity::Low, [251, 197, 44, 255]),
            (Severity::Critical, [255, 126, 44, 255]),
            (Severity::Emergency, [244, 63, 94, 255]),
        ] {
            let meter = Meter {
                pct: Some(4),
                severity,
            };
            for (base, light) in [("ffffffff", true), ("000000ff", false)] {
                let art = base.repeat(SOURCE * SOURCE);
                let picture = image(&art, 64, meter, light).unwrap();
                let at = |x: usize, y: usize| {
                    let i = 4 * (64 * y + x);
                    &picture.rgba()[i..i + 4]
                };
                assert_eq!(at(48, 48), expected);
                assert_eq!(at(0, 0), if light { [255; 4] } else { [0, 0, 0, 255] });
                assert_eq!(
                    at(61, 48),
                    if light {
                        [14, 22, 34, 255]
                    } else {
                        [250, 252, 255, 255]
                    }
                );
            }
        }
    }
}
