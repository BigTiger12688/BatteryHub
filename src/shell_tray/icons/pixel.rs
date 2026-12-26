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

pub(in crate::shell_tray) fn render(
    w: usize,
    h: usize,
    kind: DeviceIcon,
    inks: [Rgb; 5],
) -> Image<'static> {
    let mut pixels = vec![0; w * h * 4];
    let [line, accent, highlight, body, light] = inks;
    let rows = &atlas()[&kind];
    for (i, dst) in pixels.chunks_exact_mut(4).enumerate() {
        let x = (2 * (i % w) + 1) * 8 / w;
        let y = (2 * (i / w) + 1) * 8 / h;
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
