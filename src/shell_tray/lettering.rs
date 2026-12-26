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

// At notification size a seven-pixel em leaves only five pixels of ink.
// Preserve open counters and a full pixel of space between digits. This
// hinting is only for the default bold face on tiny numeric reading layers.
// Names, custom fonts, estimates and literal text still use Windows shaping.
pub(super) fn compact(text: &str, w: usize, h: usize, style: &Style<'_>) -> Option<Vec<u8>> {
    if !style.bold
        || style.family != "Segoe UI"
        || style.size < 5
        || !(5..=21).contains(&w)
        || !(6..=24).contains(&h)
    {
        return None;
    }
    let mark = matches!(text, "×" | "—");
    if !mark
        && (text.is_empty()
            || !(text.len() <= 2 || text == "100")
            || !text.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let mut height = style.size.clamp(7, 12).min(h);
    if height % 2 != h % 2 {
        height += 1;
    }
    let mut mask = vec![0; w * h];
    let left = |length| match style.align {
        "left" => 0,
        "right" => w - length,
        _ => (w - length) / 2,
    };
    if mark {
        let diameter = height.min(w);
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
    // Four columns, top to bottom. The three-digit reading uses two
    // narrower, independent zeros with a clear centre column.
    const DIGITS: [[u8; 7]; 10] = [
        [6, 9, 9, 9, 9, 9, 6],
        [2, 6, 2, 2, 2, 2, 7],
        [14, 1, 1, 6, 8, 8, 15],
        [14, 1, 1, 6, 1, 1, 14],
        [1, 3, 5, 9, 15, 1, 1],
        [15, 8, 8, 14, 1, 1, 14],
        [6, 8, 8, 14, 9, 9, 6],
        [15, 1, 1, 2, 4, 4, 4],
        [6, 9, 9, 6, 9, 9, 6],
        [6, 9, 9, 7, 1, 1, 6],
    ];
    let three = text == "100";
    let n = text.len();
    let stem = if three { (height / 3).clamp(2, 3) } else { 0 };
    let gap = if n == 2 && w.is_multiple_of(2) && w >= 10 {
        2
    } else {
        1
    };
    let room = w.checked_sub(stem + (n - 1) * gap)?;
    let width = (room / n.min(2)).min(if three && w <= 12 {
        3
    } else {
        height.div_ceil(2)
    });
    if width < if three { 3 } else { 4 } {
        return None;
    }
    let mut start = left(stem + width * n.min(2) + (n - 1) * gap);
    for (index, digit) in text.bytes().enumerate() {
        let narrow = three && index == 0;
        let columns = if narrow { stem } else { width };
        for y in 0..height {
            let row = if y == 0 {
                0
            } else if y == height - 1 {
                6
            } else {
                1 + (y - 1) * 5 / (height - 2)
            };
            let bits = DIGITS[usize::from(digit - b'0')][row];
            for x in 0..columns {
                let col = (x * 3 + (columns - 1) / 2) / (columns - 1);
                let on = if narrow {
                    x == columns - 1 || (y == 1 && x == columns - 2)
                } else {
                    bits & (8 >> col) != 0
                };
                if on {
                    mask[(y + (h - height) / 2) * w + start + x] = 255;
                }
            }
        }
        start += columns + gap;
    }
    Some(mask)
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
        assert!(compact(text, 12, 10, &style).is_none());
    }
    assert!(compact("100", 9, 8, &style).is_none());
    style.bold = false;
    assert!(compact("80", 12, 10, &style).is_none());
    style.bold = true;
    style.family = "Consolas";
    assert!(compact("80", 12, 10, &style).is_none());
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
