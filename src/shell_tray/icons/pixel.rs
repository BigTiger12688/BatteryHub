//! Shared integer-grid icons. Unlike curves, pixel artwork uses nearest
//! sampling on both stock and user-designed surfaces.
use super::{DeviceIcon, Image, Rgb};
use std::{collections::HashMap, sync::OnceLock};

type Bitmap = [String; 16];
pub(in crate::shell_tray) fn atlas() -> &'static HashMap<DeviceIcon, Bitmap> {
    static ART: OnceLock<HashMap<DeviceIcon, Bitmap>> = OnceLock::new();
    ART.get_or_init(|| {
        serde_json::from_str(include_str!("../../../frontend/src/PixelDevices.json"))
            .expect("invalid pixel artwork")
    })
}

pub(in crate::shell_tray) fn mix(a: Rgb, b: Rgb, amount: u8) -> Rgb {
    let t = u32::from(amount);
    std::array::from_fn(|i| ((u32::from(a[i]) * (100 - t) + u32::from(b[i]) * t) / 100) as u8)
}

// At fractional scales a sample can land exactly between two texels.
// Round those ties symmetrically so mirrored ear cups and outlines keep
// identical weights on both sides of the centre line.
fn texel(pos: usize, side: usize) -> usize {
    let mirrored = side - 1 - pos;
    let from_edge = (2 * pos.min(mirrored) + 1) * 8 / side;
    if pos <= mirrored {
        from_edge
    } else {
        15 - from_edge
    }
}

#[test]
fn mirrored_pixel_edges_keep_equal_weights_at_fractional_scales() {
    for side in 16..=96 {
        for i in 0..side / 2 {
            assert_eq!(texel(i, side) + texel(side - 1 - i, side), 15);
        }
    }
}

pub(in crate::shell_tray) fn render(
    w: usize,
    h: usize,
    kind: DeviceIcon,
    inks: [Rgb; 5],
) -> Image<'static> {
    let mut pixels = vec![0; w * h * 4];
    let [line, accent, highlight, body, light] = inks;
    let rows = &atlas()[&kind];
    for (i, dst) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = texel(i % w, w);
        let y = texel(i / w, h);
        let [r, g, b] = match rows[y].as_bytes()[x] {
            b'#' => line,
            b'@' => accent,
            b'+' => highlight,
            b'a' => body,
            b'o' => light,
            _ => continue,
        };
        dst.copy_from_slice(&[r, g, b, 255])
    }
    Image::new_owned(pixels, w as u32, h as u32)
}

pub(in crate::shell_tray) fn tinted(
    w: usize,
    h: usize,
    symbol: DeviceIcon,
    ink: Rgb,
) -> Image<'static> {
    render(
        w,
        h,
        symbol,
        [
            ink,
            mix(ink, [0; 3], 28),
            mix(ink, [255; 3], 52),
            mix(ink, [255; 3], 80),
            [255; 3],
        ],
    )
}
