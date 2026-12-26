//! Integer-grid artwork shared by the dashboard, taskbar and game HUD.
//! The palette only owns the stock badge. User artwork is never recolored.
use super::{
    Rgb,
    icons::{self, pixel},
    over,
};
use batteryhub::{DeviceIcon, alerts::Severity, monitor::Settings};
use pixel::mix;
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Skin {
    symbol: DeviceIcon,
    paper: Rgb,
    ink: Rgb,
    accent: Rgb,
    highlight: Rgb,
    pub(super) light: bool,
}

pub(super) fn system_is_dark() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .is_ok_and(|light| light == 0)
}

impl Skin {
    pub(super) fn selected(s: &Settings, symbol: DeviceIcon) -> Option<Self> {
        #[derive(Deserialize)]
        struct Theme {
            name: String,
            dark: bool,
            background: String,
            foreground: String,
            accent: String,
            highlight: String,
        }
        static THEMES: OnceLock<HashMap<String, Theme>> = OnceLock::new();
        let themes = THEMES.get_or_init(|| {
            serde_json::from_str::<Vec<Theme>>(include_str!(
                "../../../frontend/src/PixelPalettes.json"
            ))
            .expect("invalid pixel themes")
            .into_iter()
            .map(|v| (v.name.to_ascii_lowercase().replace(' ', "-"), v))
            .collect()
        });
        // Skip registry access entirely for ordinary themes.
        if !themes.contains_key(&s.theme_dark) && !themes.contains_key(&s.theme_light) {
            return None;
        }
        let dark = s.dark.unwrap_or_else(system_is_dark);
        let theme = themes.get(if dark { &s.theme_dark } else { &s.theme_light })?;
        (theme.dark == dark).then(|| Self {
            symbol,
            paper: icons::accent(&theme.background),
            ink: icons::accent(&theme.foreground),
            accent: icons::accent(&theme.accent),
            highlight: icons::accent(&theme.highlight),
            light: !dark,
        })
    }

    // An embedded badge sits directly on Explorer's surface. Keep the
    // sprite palette, but use an outline and digits visible on that surface
    // even when the app theme and Windows taskbar have opposite brightness.
    pub(super) fn embedded(self, light: bool) -> Self {
        let paper = if light { [242, 245, 248] } else { [32, 33, 36] };
        let outline = if light == self.light {
            self.ink
        } else {
            self.paper
        };
        Self {
            light,
            paper,
            ink: icons::fine_stroke(outline, paper),
            accent: icons::visible_ink(self.accent, light),
            highlight: icons::visible_ink(self.highlight, light),
            ..self
        }
    }

    pub(super) fn palette(self) -> super::GamePalette {
        super::GamePalette {
            paper: self.paper,
            accent: self.accent,
            ink: self.ink,
            light: self.light,
        }
    }

    pub(super) fn text(self, current: bool, severity: Severity) -> Rgb {
        if !current {
            icons::fine_stroke(mix(self.paper, self.ink, 78), self.paper)
        } else if severity == Severity::Normal {
            self.ink
        } else {
            icons::alert_text(severity, self.paper)
        }
    }

    pub(super) fn plate(self, image: &mut [u8], w: i32, h: i32, hover: bool) {
        let step = (h / 14).max(1);
        let body = if hover {
            mix(self.paper, self.accent, 13)
        } else {
            self.paper
        };
        let shadow = mix(body, self.accent, if hover { 60 } else { 32 });
        for (i, pixel) in image.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = i as i32 % w;
            let y = i as i32 / w;
            let dx = x.min(w - 1 - x);
            let dy = y.min(h - 1 - y);
            pixel[3] = 1;
            if dx / step + dy / step < 2 {
                continue;
            }
            let color = if y >= h - step { shadow } else { body };
            over(pixel, color, 249);
        }
    }

    pub(super) fn image(
        self,
        side: usize,
        current: bool,
        severity: Severity,
    ) -> tauri::image::Image<'static> {
        let body = mix(self.paper, self.accent, 21);
        let accent = if severity == Severity::Normal {
            self.accent
        } else {
            self.text(current, severity)
        };
        let inks = [self.ink, accent, self.highlight, body, self.paper];
        pixel::render(
            side,
            side,
            self.symbol,
            inks.map(|color| {
                if current {
                    color
                } else {
                    mix(self.paper, color, 76)
                }
            }),
        )
    }
}

// Use a real mark at numeral height. A font multiplication sign occupies
// only the x-height and used to shrink to a faint 5px in compact mode.
fn status_mark(offline: bool, w: i32, h: i32, font: i32) -> Option<Vec<u8>> {
    let side = font.min(w).min(h);
    if side < 5 {
        return None;
    }
    let radius = (side - 1) / 2;
    let weight = (side / 8).max(1);
    let mut mask = vec![0; (w * h) as usize];
    for y in -radius..=radius {
        for x in -radius..=radius {
            let distance = if offline {
                (x.abs() - y.abs()).abs()
            } else {
                y.abs()
            };
            if distance <= weight {
                mask[((h / 2 + y) * w + w / 2 + x) as usize] = 255;
            }
        }
    }
    Some(mask)
}

// Five by seven numerals leave enough width for "100%" even in compact
// badges. Localized text and cached readings still use the Windows font.
pub(super) fn digits(value: &str, w: i32, h: i32, font: i32) -> Option<Vec<u8>> {
    const GLYPHS: [[u8; 7]; 11] = [
        [14, 17, 17, 17, 17, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 16, 30, 1, 1, 30],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
        [24, 25, 2, 4, 8, 19, 3],
    ];
    if matches!(value, "×" | "—") {
        return status_mark(value == "×", w, h, font);
    }
    let number = value.strip_suffix('%')?;
    if number.is_empty() || number.len() > 3 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let cells = value.len() as i32 * 6 - 1;
    let height = font.min(h).min(w * 7 / cells);
    let width = (cells * height + 3) / 7;
    if height < 7 || width > w {
        return None;
    }
    let mut mask = vec![0; w as usize * h as usize];
    for y in 0..height {
        let row = ((2 * y + 1) * 7 / (2 * height)) as usize;
        let start = ((y + (h - height) / 2) * w + (w - width) / 2) as usize;
        for x in 0..width {
            let at = (2 * x + 1) * cells / (2 * width);
            if at % 6 == 5 {
                continue;
            }
            let c = value.as_bytes()[(at / 6) as usize];
            let glyph = if c == b'%' { 10 } else { (c - b'0') as usize };
            if GLYPHS[glyph][row] & (16 >> (at % 6)) != 0 {
                mask[start + x as usize] = 255;
            }
        }
    }
    Some(mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pixel_symbol_has_distinct_readable_artwork() {
        let s = Settings {
            dark: Some(true),
            theme_dark: "orbit".into(),
            ..Default::default()
        };
        assert_eq!(pixel::atlas().len(), 10);
        for side in [16, 20, 26, 31, 40, 52, 64, 96] {
            let mut samples = std::collections::HashSet::new();
            for &icon in pixel::atlas().keys() {
                let skin = Skin::selected(&s, icon).unwrap();
                let image = skin.image(side, true, Severity::Normal);
                let count = image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] == 255)
                    .count();
                assert!(count > side * side / 4);
                assert!(samples.insert(image.rgba().to_vec()));
            }
        }
    }

    #[test]
    fn pixel_marks_use_the_reading_height_without_resembling_a_zero() {
        for (h, font) in [(26, 12), (34, 14), (42, 16), (52, 24)] {
            let w = font * 3;
            let x = digits("×", w, h, font).unwrap();
            let dash = digits("—", w, h, font).unwrap();
            assert_ne!(x, dash);
            assert_ne!(x, digits("0%", w, h, font).unwrap());
            let rows = x
                .chunks_exact(w as usize)
                .filter(|r| r.contains(&255))
                .count();
            assert!(rows >= (font - 1) as usize);
            assert_eq!(x[(h / 2 * w + w / 2) as usize], 255);
            assert_eq!(dash[(h / 2 * w + w / 2) as usize], 255);
        }
    }

    #[test]
    fn digits_remain_distinct_across_compact_high_dpi_and_zero_levels() {
        for height in [11, 12, 14, 16, 20, 28, 32, 56] {
            let mut glyphs = std::collections::HashSet::new();
            for i in 0..=100 {
                let mask = digits(&format!("{i}%"), height * 3, height * 2, height).unwrap();
                assert!(mask.contains(&255));
                assert!(glyphs.insert(mask));
            }
        }
        assert!(digits("≈85%", 40, 20, 14).is_none());
        assert!(digits("Low", 40, 20, 14).is_none());
    }
}
