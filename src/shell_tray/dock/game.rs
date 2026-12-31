//! The ordinary game overlay and its in-app preview share the desktop palettes.
//! Stock pixel artwork and user taskbar designs retain their own colour rules.
use super::{Rgb, Settings, icons, pixels};
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(in crate::shell_tray) paper: Rgb,
    pub(in crate::shell_tray) ink: Rgb,
    pub(in crate::shell_tray) accent: Rgb,
    pub(in crate::shell_tray) light: bool,
}

impl Palette {
    pub(crate) fn resolve(settings: &Settings) -> Self {
        let config = &settings.game_overlay;
        match config.appearance.as_str() {
            "custom" if config.style != "dock" => {
                let paper = icons::accent(&config.background);
                let ink = icons::accent(&config.foreground);
                return Self {
                    paper,
                    ink,
                    accent: ink,
                    light: icons::contrast(paper)[0] < 128,
                };
            }
            "light" | "dark" if config.style != "dock" => {
                let light = config.appearance == "light";
                return Self::named(if light { "snow" } else { "onyx" }, light);
            }
            _ => {}
        }
        Self::desktop(settings.dark, &settings.theme_light, &settings.theme_dark)
    }

    pub(in crate::shell_tray) fn desktop(
        dark: Option<bool>,
        light_name: &str,
        dark_name: &str,
    ) -> Self {
        let dark = dark.unwrap_or_else(pixels::system_is_dark);
        Self::named(if dark { dark_name } else { light_name }, !dark)
    }

    fn named(name: &str, light: bool) -> Self {
        #[derive(Deserialize)]
        struct Source {
            name: String,
            dark: bool,
            background: String,
            foreground: String,
            accent: String,
        }
        static MAP: OnceLock<HashMap<String, Palette>> = OnceLock::new();
        let map = MAP.get_or_init(|| {
            serde_json::from_str::<Vec<Source>>(include_str!("../../../frontend/src/Palettes.json"))
                .expect("invalid desktop palettes")
                .into_iter()
                .map(|v| {
                    (
                        v.name.to_ascii_lowercase().replace(' ', "-"),
                        Palette {
                            paper: icons::accent(&v.background),
                            ink: icons::accent(&v.foreground),
                            accent: icons::accent(&v.accent),
                            light: !v.dark,
                        },
                    )
                })
                .collect()
        });
        *map.get(name)
            .filter(|p| p.light == light)
            .unwrap_or_else(|| &map[if light { "snow" } else { "onyx" }])
    }
}

// Percentages are stored only for measurable levels. A qualitative
// "Low" or "Medium" has a sort weight, never a charge fraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gauge {
    None,
    Ring(u8),
    Bar(u8),
    Segments(u8),
    Minimal,
}

impl Gauge {
    pub(super) fn select(style: &str, device: &batteryhub::Device) -> Self {
        if style == "minimal" {
            return Self::Minimal;
        }
        let device = device.presentation();
        if !device.live() || !device.level.is_empty() || !(0..=100).contains(&device.percent) {
            return Self::None;
        }
        let percent = device.percent as u8;
        match style {
            "ring" => Self::Ring(percent),
            "bar" => Self::Bar(percent),
            "segments" => Self::Segments(percent),
            _ => Self::None,
        }
    }

    pub(super) fn span(self, height: i32) -> i32 {
        let units = match self {
            Self::Bar(_) => 56,
            Self::Segments(_) => 68,
            _ => return 0,
        };
        (height * units + 17) / 34
    }

    // Draw only within the meter's footprint. The caller owns the device
    // glyph, charging mark and localized text. Return the glyph inset.
    pub(super) fn paint(
        self,
        image: &mut [u8],
        width: i32,
        layout: &super::Layout,
        palette: Palette,
        severity: super::Severity,
        pixel: bool,
    ) -> i32 {
        let height = image.len() as i32 / (width * 4);
        let ink = if severity == super::Severity::Normal {
            palette.accent
        } else {
            icons::alert_text(severity, palette.paper)
        };
        let rail = icons::pixel::mix(palette.paper, palette.ink, 24);
        let mut dot = |x: i32, y: i32, coverage: f32, fill: f32| {
            let i = ((y * width + x) * 4) as usize;
            let alpha = if pixel {
                if coverage < 0.5 {
                    return;
                }
                255
            } else {
                (coverage.clamp(0., 1.) * 255.).round() as u8
            };
            let color = icons::pixel::mix(rail, ink, (fill.clamp(0., 1.) * 100.).round() as u8);
            super::over(&mut image[i..i + 4], color, alpha);
        };
        match self {
            Self::Ring(percent) => {
                let side = layout.side.min(height);
                if side < 8 || layout.left + side > width {
                    return 0;
                }
                let top = (height - side) / 2;
                let center = side as f32 * 0.5;
                let stroke = (side as f32 / 10.).max(1.);
                let radius = center - stroke / 2.;
                let angle = f32::from(percent) * std::f32::consts::TAU / 100.;
                for y in 0..side {
                    for x in 0..side {
                        let dx = x as f32 + 0.5 - center;
                        let dy = y as f32 + 0.5 - center;
                        let coverage = stroke * 0.5 + 0.5 - (dx.hypot(dy) - radius).abs();
                        if coverage <= 0. {
                            continue;
                        }
                        // Clockwise from noon; leave an empty rail at 0%.
                        let theta = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU);
                        let fill = if percent == 100 || theta < angle {
                            1.
                        } else {
                            0.
                        };
                        dot(layout.left + x, top + y, coverage, fill);
                    }
                }
                (side * 6 + 14) / 28
            }
            Self::Bar(percent) | Self::Segments(percent) => {
                let span = self.span(height);
                if layout.text > width || span < 2 {
                    return 0;
                }
                let left = (layout.text + layout.left + layout.side - span) / 2;
                let segmented = matches!(self, Self::Segments(_));
                let cells = if segmented { 10.min(span / 2) } else { 1 };
                let gap = if segmented {
                    ((height + 8) / 17).max(1)
                } else {
                    0
                };
                let thick = ((height * if segmented { 13 } else { 6 } + 17) / 34).max(1);
                let top = (height - thick) / 2;
                for cell in 0..cells {
                    let from = cell * (span + gap) / cells;
                    let to = (cell + 1) * (span + gap) / cells - gap;
                    let w = (to - from) as f32;
                    // Fill the last cell proportionally, not just whole deciles.
                    let filled =
                        (f32::from(percent) * cells as f32 / 100. - cell as f32).clamp(0., 1.) * w;
                    let radius = if pixel {
                        0.
                    } else if segmented {
                        w.min(thick as f32) * 0.22
                    } else {
                        thick as f32 / 2.
                    };
                    for y in 0..thick {
                        for x in from..to {
                            let dx = (radius - (x - from).min(to - 1 - x) as f32 - 0.5).max(0.);
                            let dy = (radius - y.min(thick - 1 - y) as f32 - 0.5).max(0.);
                            let coverage = radius + 0.5 - dx.hypot(dy);
                            dot(left + x, top + y, coverage, filled - (x - from) as f32);
                        }
                    }
                }
                0
            }
            _ => 0,
        }
    }
}

// Underlay a narrow stroke behind the actual glyphs, leaving the game
// visible through the rest of the badge. Work in premultiplied BGRA.
pub(super) fn outline(image: &mut [u8], width: usize, [red, green, blue]: Rgb) {
    let height = image.len() / 4 / width;
    let radius = ((height + 17) / 34).clamp(1, 4);
    let pixels = image.as_chunks_mut::<4>().0;
    let mut horizontal = vec![0u8; pixels.len()];
    for (row, mask) in pixels
        .chunks_exact(width)
        .zip(horizontal.chunks_exact_mut(width))
    {
        for (x, a) in mask.iter_mut().enumerate() {
            *a = row[x.saturating_sub(radius)..(x + radius + 1).min(width)]
                .iter()
                .map(|p| p[3])
                .max()
                .unwrap_or_default();
        }
    }
    for (i, p) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % width, i / width);
        let coverage = (y.saturating_sub(radius)..(y + radius + 1).min(height))
            .map(|row| horizontal[row * width + x])
            .max()
            .unwrap_or_default();
        if coverage <= 1 {
            continue;
        }
        let a = (u16::from(coverage) * (255 - u16::from(p[3])) + 127) / 255;
        for (dst, c) in p.iter_mut().zip([blue, green, red, 255]) {
            *dst += ((u16::from(c) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_gauges_keep_the_exact_reading_distinguish_styles_and_never_draw_sort_weights() {
        use super::super::Badge;
        let mut m = batteryhub::monitor::Monitor::default();
        m.settings.language = Some("zh-CN".into());
        m.settings.dark = Some(false);
        for theme in ["snow", "mint-sprout"] {
            m.settings.theme_light = theme.into();
            let palette = Palette::resolve(&m.settings);
            let mut pictures = Vec::new();
            for style in ["compact", "ring", "bar", "segments", "minimal"] {
                m.settings.game_overlay.style = style.into();
                let mut d = batteryhub::Device {
                    kind: "keyboard".into(),
                    percent: 76,
                    ..Default::default()
                };
                let start = Badge::game(&d, &m, palette);
                let size = start.size(96, 128);
                let frame = start.render_game(size.0, size.1);
                assert!(!pictures.contains(&frame));
                let clear = frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] == 1)
                    .count();
                assert_eq!(clear > (size.0 * size.1 / 3) as usize, style == "minimal");
                pictures.push(frame);
                for value in [0, 1, 8, 75, 99, 100] {
                    d.percent = value;
                    let badge = Badge::game(&d, &m, palette);
                    assert_eq!(badge.value, format!("{value}%"));
                    assert_eq!(badge.size(96, 128), size);
                    for dpi in [72, 96, 120, 144, 192] {
                        let (w, h) = badge.size(dpi, 128);
                        let rgba = badge.render_game(w, h);
                        assert_eq!(rgba.len(), (w * h * 4) as usize);
                        assert!(
                            rgba.as_chunks::<4>()
                                .0
                                .iter()
                                .all(|p| p[..3].iter().all(|v| *v <= p[3]))
                        );
                    }
                    assert_eq!(badge.render_game(1, 1).len(), 4);
                }
                d.level = "Low".into();
                let named = Badge::game(&d, &m, palette);
                assert!(!named.value.contains('%'));
                assert!(matches!(named.gauge, Gauge::Minimal | Gauge::None));
                d.percent = 5;
                assert_eq!(named, Badge::game(&d, &m, palette));
                d.level.clear();
                d.connected = false;
                assert!(matches!(
                    Badge::game(&d, &m, palette).gauge,
                    Gauge::Minimal | Gauge::None
                ));
            }
        }
    }

    #[test]
    fn game_meter_fills_track_monotonically_including_partial_segments() {
        use super::super::Badge;
        let mut m = batteryhub::monitor::Monitor::default();
        let palette = Palette {
            paper: [0; 3],
            ink: [255; 3],
            accent: [255; 3],
            light: false,
        };
        for style in ["ring", "bar", "segments"] {
            m.settings.game_overlay.style = style.into();
            let mut previous = 0u32;
            for percent in [0, 1, 10, 46, 47, 49, 50, 99, 100] {
                let d = batteryhub::Device {
                    kind: "mouse".into(),
                    percent,
                    ..Default::default()
                };
                let badge = Badge::game(&d, &m, palette);
                let (w, h) = badge.size(144, 128);
                let mut frame = vec![0u8; (w * h * 4) as usize];
                badge.gauge.paint(
                    &mut frame,
                    w,
                    &badge.layout(h),
                    palette,
                    super::super::Severity::Normal,
                    false,
                );
                let ink = frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u32::from(p[0]))
                    .sum::<u32>();
                assert!(ink > previous, "{style} did not increase at {percent}%");
                previous = ink;
            }
        }
    }

    #[test]
    fn game_defaults_to_actual_desktop_colors_and_custom_is_independent() {
        let mut s = Settings {
            dark: Some(false),
            theme_light: "lagoon".into(),
            theme_dark: "carmine".into(),
            ..Default::default()
        };
        let day = Palette::resolve(&s);
        assert_eq!(day.paper, icons::accent("#dbeeed"));
        assert_eq!(day.ink, icons::accent("#102e31"));
        s.dark = Some(true);
        assert_eq!(Palette::resolve(&s).accent, icons::accent("#ff8cb1"));
        s.theme_dark = "new-year-2027".into();
        let holiday = Palette::resolve(&s);
        assert_eq!(holiday.paper, icons::accent("#290e18"));
        assert_eq!(holiday.ink, icons::accent("#fff5e8"));
        assert_eq!(holiday.accent, icons::accent("#ffda8a"));
        s.game_overlay.appearance = "custom".into();
        s.game_overlay.background = "#192340".into();
        s.game_overlay.foreground = "#ffccaa".into();
        let custom = Palette::resolve(&s);
        assert_eq!(custom.ink, icons::accent("#ffccaa"));
        assert_eq!(custom.paper, icons::accent("#192340"));
        s.dark = Some(false);
        assert_eq!(Palette::resolve(&s), custom);
        s.game_overlay.style = "dock".into();
        assert_eq!(Palette::resolve(&s), day);
    }
}
