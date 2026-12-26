//! Fit the actual ink of a short label to a tiny notification icon. Standard
//! battery readings use real Windows glyphs, measured independently of padding
//! and ellipses. The preset and the editable reading share this path.
use super::dock;
use std::sync::OnceLock;

const EM: usize = 128;
static NUMBERS: [OnceLock<Option<Ink>>; 101] = [const { OnceLock::new() }; 101];

struct Ink {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

pub(super) struct Style<'a> {
    pub family: &'a str,
    pub bold: bool,
    pub size: usize,
    pub align: &'a str,
}

impl Ink {
    fn measure(text: &str, style: &Style<'_>, em: usize) -> Option<Self> {
        // No name, alias, or other user text is retained in the number cache.
        let count = text.chars().count();
        if !(1..=32).contains(&count) {
            return None;
        }
        let stride = (count + 2) * em;
        let height = em * 2;
        let mask = dock::text_mask(
            "",
            text,
            stride as i32,
            height as i32,
            em as i32,
            0,
            style.family,
            if style.bold { 700 } else { 400 },
            "center",
        );
        let (mut left, mut right) = (stride, 0);
        let (mut top, mut bottom) = (height, 0);
        for (y, row) in mask.chunks_exact(stride).enumerate() {
            if let Some(start) = row.iter().position(|&a| a > 4) {
                left = left.min(start);
                right = right.max(row.iter().rposition(|&a| a > 4)? + 1);
                top = top.min(y);
                bottom = y + 1;
            }
        }
        if left >= right || top >= bottom {
            return None;
        }
        let mut data = Vec::with_capacity((right - left) * (bottom - top));
        for y in top..bottom {
            data.extend_from_slice(&mask[y * stride + left..y * stride + right]);
        }
        Some(Self {
            width: right - left,
            height: bottom - top,
            data,
        })
    }

    // Exact box coverage prevents a thin stem or open counter from disappearing
    // on the way from the reference mask to a 16px icon. Coordinates are in
    // integer subpixels of one destination pixel.
    fn coverage(&self, x: usize, y: usize, w: usize, h: usize) -> u8 {
        let x0 = x * self.width;
        let x1 = x0 + self.width;
        let y0 = y * self.height;
        let y1 = y0 + self.height;
        let mut total = 0usize;
        for row in (y0 / h)..y1.div_ceil(h) {
            let dy = y1.min((row + 1) * h) - y0.max(row * h);
            for col in (x0 / w)..x1.div_ceil(w) {
                let dx = x1.min((col + 1) * w) - x0.max(col * w);
                total += usize::from(self.data[row * self.width + col]) * dx * dy;
            }
        }
        let area = self.width * self.height;
        ((total + area / 2) / area) as u8
    }
}

pub(super) fn fitted(text: &str, w: usize, h: usize, style: Style<'_>) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 4096 || h > 1024 {
        return None;
    }
    let digits = !text.is_empty() && text.len() <= 3 && text.bytes().all(|b| b.is_ascii_digit());
    let standard = digits && style.family == "Segoe UI" && style.bold && style.size <= EM;
    let number = standard
        .then(|| text.parse::<usize>().ok())
        .flatten()
        .filter(|n| *n <= 100 && n.to_string() == text);
    let em = style
        .size
        .clamp(EM, 384)
        .min(4096 / (text.chars().count().min(32) + 2));
    let owned;
    let ink = if let Some(n) = number {
        NUMBERS[n]
            .get_or_init(|| Ink::measure(text, &style, EM))
            .as_ref()?
    } else {
        owned = Ink::measure(text, &style, em)?;
        &owned
    };
    let height = (style.size as f32 * ink.height as f32 / em as f32).min(h as f32);
    // The three digits of 100 require a slightly narrower aspect. Keep each
    // zero open, with the whole number visible even in the 16px shell slot.
    let min_ratio = if digits && text.len() == 3 {
        0.64
    } else if digits {
        0.76
    } else {
        0.9
    };
    let aspect = ink.width as f32 / ink.height as f32;
    let height = height.min(w as f32 / (aspect * min_ratio));
    let width = (height * aspect).round().clamp(1., w as f32) as usize;
    let height = height.round().clamp(1., h as f32) as usize;
    let left = match style.align {
        "left" => 0,
        "right" => w - width,
        _ => (w - width) / 2,
    };
    let top = (h - height) / 2;
    let mut mask = vec![0; w * h];
    for row in 0..height {
        for col in 0..width {
            mask[(top + row) * w + left + col] = ink.coverage(col, row, width, height);
        }
    }
    Some(mask)
}
