//! Fit short readings on a notification icon. Use pixel-aligned digits
//! on the smallest grids and Windows text shaping for larger or custom
//! labels. Both the preset and the editable reading share this path.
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

// Render the stock numeric face and fitted tray readings on the same physical
// grid. Keep explicit fonts, custom text and non-numeric values on the normal
// shaping path. A seven-pixel em there leaves only five pixels of ink.
pub(super) fn compact(
    text: &str,
    w: usize,
    h: usize,
    side: usize,
    style: &Style<'_>,
) -> Option<Vec<u8>> {
    if !style.bold
        || style.family != "Segoe UI"
        || style.size < 5
        || !(5..=128).contains(&w)
        || !(6..=128).contains(&h)
        || !(6..=128).contains(&side)
    {
        return None;
    }
    let mark = matches!(text, "×" | "—");
    // Larger custom labels already have enough space for regular text.
    if side > 24 && (mark || style.size < (side * 5).div_ceil(7)) {
        return None;
    }
    if !mark
        && (text.is_empty()
            || !(text.len() <= 2 || text == "100")
            || !text.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let aligned_height = |requested: usize| {
        let value = requested.max(7).min(h);
        value + (h - value) % 2
    };
    let mut mask = vec![0; w * h];
    let left = |length| match style.align {
        "left" => 0,
        "right" => w - length,
        _ => (w - length) / 2,
    };
    if mark {
        let diameter = aligned_height(style.size.min(12)).min(w);
        let start = left(diameter);
        let top = (h - diameter) / 2;
        for y in 0..diameter {
            for x in 0..diameter {
                let dist = if text == "×" {
                    x.abs_diff(y).min((diameter - 1 - x).abs_diff(y)) as f32
                } else {
                    (y as f32 + 0.5 - diameter as f32 / 2.).abs()
                };
                let coverage = (diameter as f32 / 8. + 0.65 - dist).clamp(0., 1.);
                mask[(top + y) * w + start + x] = (coverage * 255.).round() as u8;
            }
        }
        return Some(mask);
    }
    // Fit individual glyphs to whole pixels. Sampling each cell separately
    // keeps the gap empty even when neighbouring glyphs have wide strokes.
    // At least four columns per digit, or a narrow 1 and two open zeros.
    // Only 100 can reach this branch with three digits.
    let n = text.len();
    if (n == 2 && w < 9) || (n == 3 && w < 10) {
        return None;
    }
    // Reserve a quarter of the plate above and below the stock numerals.
    // Even pairs use a symmetric gutter. Scale the gap along with the face.
    let height = aligned_height(style.size.div_ceil(2));
    let gap = if n == 2 {
        (w / 14).max(2).min(w - 8)
    } else {
        (w / 16).max(1)
    };
    // On the smallest stock plates, reducing a bold font to four columns
    // fills the counters of both zeroes. Keep two open columns, a slim 1,
    // and a full pixel of clear space between neighbours.
    if n == 3 && (12..=18).contains(&w) && height >= 8 && side <= 22 {
        let zero = if w >= 15 { 5 } else { 4 };
        let one = if w >= 15 { 3 } else { 2 };
        let start = left(one + 2 * (zero + 1));
        let top = (h - height) / 2;
        for y in 0..height {
            let row = (top + y) * w + start;
            let edge = y.min(height - 1 - y);
            mask[row + one - 1] = 255;
            if y == 1 {
                mask[row + one - 2] = 255;
            }
            if y == 0 {
                mask[row + one - 2] = 72;
            }
            if one == 3 {
                mask[row + one - 2] = if y < 2 { 255 } else { 138 };
                if y == 1 {
                    mask[row] = 196
                }
            }
            for offset in [one + 1, one + 2 + zero] {
                for x in 0..zero {
                    let col = x.min(zero - 1 - x);
                    mask[row + offset + x] = match (col, edge) {
                        (0, 0) => 45,
                        (0, 1) | (1, 0) => 221,
                        (0, _) | (_, 0) => 255,
                        (1, 1) => 77,
                        (1, _) if zero == 5 => 48,
                        _ => 0,
                    };
                }
            }
        }
        return Some(mask);
    }
    let stem = if n == 3 { (w + 2) / 5 } else { 0 };
    let cells = n.min(2);
    let width = ((w - stem - (n - 1) * gap) / cells).min((height * 2 + 1) / 3);
    let height = height.min(if n == 3 { width * 2 } else { width * 2 - 1 });
    let mut start = left(stem + width * cells + (n - 1) * gap);
    for (i, digit) in text.bytes().enumerate() {
        let slot = if n == 3 && i == 0 { stem } else { width };
        let ink = NUMBERS[usize::from(digit - b'0')]
            .get_or_init(|| Ink::measure(&text[i..=i], style, EM))
            .as_ref()?;
        let columns = slot.min((height * ink.width).div_ceil(ink.height));
        let origin = start + (slot - columns) / 2;
        for y in 0..height {
            let row = ((h - height) / 2 + y) * w + origin;
            for x in 0..columns {
                // Reclaim solid strokes at small sizes, retaining fractional
                // coverage on the curves rather than thresholding to a bitmap.
                let alpha = ink.coverage(x, y, columns, height);
                let coverage = u16::from(alpha.saturating_sub(30)).min(177);
                mask[row + x] = ((coverage * 255 + 88) / 177) as u8;
            }
        }
        start += slot + gap;
    }
    Some(mask)
}

#[test]
fn compact_hundred_keeps_distinct_digits_and_open_counters() {
    for (side, w, zero, one) in [(16, 14, 4, 2), (20, 18, 5, 3)] {
        let style = Style {
            family: "Segoe UI",
            bold: true,
            size: side,
            align: "center",
        };
        let mask = compact("100", w, w, side, &style).unwrap();
        let start = (w - one - 2 * (zero + 1)) / 2;
        for row in mask.chunks_exact(w) {
            assert_eq!(row[start + one], 0);
            assert_eq!(row[start + one + zero + 1], 0);
        }
        let row = &mask[w / 2 * w..];
        assert_eq!(row[start + one - 1], 255);
        for x in [start + one + 1, start + one + zero + 2] {
            assert_eq!(row[x], 255);
            assert_eq!(row[x + zero - 1], 255);
            assert_eq!(row[x + zero / 2], 0);
        }
    }
}

#[test]
fn compact_hinting_preserves_custom_text_and_typography() {
    let mut style = Style {
        family: "Segoe UI",
        bold: true,
        size: 8,
        align: "center",
    };
    for text in ["80%", "≈80", "Low", "", "101", "⚡", "左右"] {
        assert!(compact(text, 12, 10, 16, &style).is_none());
    }
    assert!(compact("100", 9, 8, 16, &style).is_none());
    style.bold = false;
    assert!(compact("80", 12, 10, 16, &style).is_none());
    style.bold = true;
    style.family = "Consolas";
    assert!(compact("80", 12, 10, 16, &style).is_none());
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
