use super::{Badge, Bounds};
use batteryhub::{alerts::Severity, monitor::GameOverlay};
use windows_sys::Win32::Foundation::POINT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub size: (i32, i32),
    tiles: Vec<(Bounds, Badge)>,
    editing: bool,
    signal: Option<(i32, [u8; 4])>,
}

// Large device lists wrap at the output boundary, never across displays.
// Keep the backing store bounded even on a virtual wall of monitors.
const MAX_PIXELS: i64 = 8 * 1024 * 1024;

impl Frame {
    pub fn hud(
        config: &GameOverlay,
        badges: &[Badge],
        dpi: u32,
        area: Bounds,
        editing: bool,
        strip: Option<Bounds>,
    ) -> Option<(Self, Bounds)> {
        let mut frame = Self::build(config, badges, dpi, area, editing)?;
        let rect = place(area, frame.size, config.x, config.y);
        // Either topmost window could cover the other. Keep the saved anchor
        // unless the live strip on this screen actually crosses a badge.
        let Some(strip) = strip.filter(|r| rect.overlaps(*r)) else {
            return Some((frame, rect));
        };
        if !frame.tiles.iter().any(|(tile, _)| {
            strip.overlaps(Bounds {
                x: rect.x + tile.x,
                y: rect.y + tile.y,
                ..*tile
            })
        }) {
            return Some((frame, rect));
        }
        // The first tile starts at the transparent padding on both axes.
        // Only reflow when moving inwards would push a tile off the monitor.
        let pad = frame.tiles.first()?.0.x;
        let mut safe = area;
        match config.edge_side.as_str() {
            "left" | "right" => {
                let inset = (strip.w - pad).max(0);
                safe.w -= inset;
                if config.edge_side == "left" {
                    safe.x += inset;
                }
            }
            _ => {
                let inset = (strip.h - pad).max(0);
                safe.h -= inset;
                if config.edge_side != "bottom" {
                    safe.y += inset;
                }
            }
        }
        if frame.size.0 > safe.w || frame.size.1 > safe.h {
            frame = Self::build(config, badges, dpi, safe, editing)?;
        }
        let mut adjusted = place(safe, frame.size, config.x, config.y);
        if rect.w == adjusted.w && rect.h == adjusted.h {
            adjusted.x = rect.x.clamp(safe.x, safe.x + safe.w - rect.w);
            adjusted.y = rect.y.clamp(safe.y, safe.y + safe.h - rect.h);
        }
        Some((frame, adjusted))
    }

    pub fn build(
        config: &GameOverlay,
        badges: &[Badge],
        dpi: u32,
        area: Bounds,
        editing: bool,
    ) -> Option<Self> {
        let dpi = (dpi.clamp(48, 768) * u32::from(config.scale) / 100).clamp(32, 768);
        let gap = ((6 * dpi + 48) / 96).max(2) as i32;
        let pad = ((4 * dpi + 48) / 96).max(2) as i32;
        let (width, height) = (area.w.min(16384) - pad * 2, area.h.min(16384) - pad * 2);
        if width < 1 || height < 1 {
            return None;
        }
        let mut tiles = Vec::new();
        let mut size = (0, 0);
        let mut x = 0;
        let mut y = 0;
        let mut line = 0;
        let length = if config.vertical { height } else { width };
        let breadth = if config.vertical { width } else { height };
        for badge in badges {
            let (w, h) = badge.size(dpi, height.clamp(1, 512) as u32);
            let reduction = f64::min(1.0, f64::from(width) / f64::from(w));
            let w = w.min(width);
            let h = (f64::from(h) * reduction).round().max(1.0) as i32;
            let (advance, cross) = if config.vertical { (h, w) } else { (w, h) };
            if x > 0 && x + advance > length {
                x = 0;
                y += line + gap;
                line = 0;
            }
            if y + cross > breadth {
                break;
            }
            let (left, top) = if config.vertical { (y, x) } else { (x, y) };
            let next = (
                size.0.max(left + w + pad * 2),
                size.1.max(top + h + pad * 2),
            );
            if i64::from(next.0) * i64::from(next.1) > MAX_PIXELS {
                break;
            }
            size = next;
            tiles.push((
                Bounds {
                    x: left + pad,
                    y: top + pad,
                    w,
                    h,
                },
                badge.clone(),
            ));
            line = line.max(cross);
            x += advance + gap;
        }
        (!tiles.is_empty()).then_some(Self {
            size,
            tiles,
            editing,
            signal: None,
        })
    }

    pub fn signal(config: &GameOverlay, dpi: u32, area: Bounds, level: Severity) -> Option<Self> {
        if level == Severity::Normal || area.w < 1 || area.h < 1 {
            return None;
        }
        let px = |n: u16| ((u32::from(n) * dpi.clamp(48, 768) + 48) / 96) as i32;
        let (a, b) = (
            px(config.edge_length).max(12),
            px(config.edge_thickness).max(2),
        );
        let vertical = matches!(config.edge_side.as_str(), "left" | "right");
        let (w, h) = if vertical { (b, a) } else { (a, b) };
        let (segments, color) = match level {
            Severity::Emergency => (3, &config.edge_colors[2]),
            Severity::Critical => (2, &config.edge_colors[1]),
            _ => (1, &config.edge_colors[0]),
        };
        let rgb = u32::from_str_radix(color.strip_prefix('#')?, 16).ok()?;
        let [_, r, g, b] = rgb.to_be_bytes();
        Some(Self {
            size: (w.min(area.w), h.min(area.h)),
            tiles: vec![],
            editing: false,
            signal: Some((segments, [b, g, r, 255])),
        })
    }

    pub fn count(&self) -> usize {
        self.tiles.len()
    }

    pub fn draw(&self) -> Vec<u8> {
        let (w, h) = self.size;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        if let Some((segments, ink)) = self.signal {
            // Segments also convey urgency when colours are hard to tell apart.
            let (length, thickness) = (w.max(h), w.min(h));
            let border = i32::from(thickness >= 4);
            // At the shortest length a thick three-part strip still needs a visible centre.
            let gap = (thickness / 2).clamp(1, (length / (3 * segments)).clamp(1, 5));
            for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as i32 % w, i as i32 / w);
                let (l, t) = if w >= h { (x, y) } else { (y, x) };
                if (1..segments).any(|j| (l - j * length / segments).abs() < gap) {
                    continue;
                }
                if t < border || t >= thickness - border || l < border || l >= length - border {
                    p.copy_from_slice(&[18, 14, 12, 184]);
                } else {
                    p.copy_from_slice(&ink);
                }
            }
            return pixels;
        }
        if self.editing {
            for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as i32 % w, i as i32 / w);
                if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    p.copy_from_slice(&[245, 213, 66, 255]);
                } else {
                    // Include the gaps in the drag target only while placing.
                    p[3] = 1;
                }
            }
        }
        for (tile, badge) in &self.tiles {
            let image = badge.render_game(tile.w, tile.h);
            for (row, data) in image.chunks_exact(tile.w as usize * 4).enumerate() {
                let i = (((tile.y as usize + row) * w as usize) + tile.x as usize) * 4;
                pixels[i..i + data.len()].copy_from_slice(data);
            }
        }
        pixels
    }
}

fn offset(available: i32, ratio: u16) -> i32 {
    ((i64::from(available.max(0)) * i64::from(ratio.min(10000)) + 5000) / 10000) as i32
}

fn ratio(available: i32, px: i32) -> u16 {
    if available <= 0 {
        return 0;
    }
    ((i64::from(px.clamp(0, available)) * 10000 + i64::from(available / 2)) / i64::from(available))
        as u16
}

pub(super) fn place(area: Bounds, (w, h): (i32, i32), x: u16, y: u16) -> Bounds {
    Bounds {
        x: area.x + offset(area.w - w, x),
        y: area.y + offset(area.h - h, y),
        w,
        h,
    }
}

pub(super) fn place_signal(area: Bounds, size: (i32, i32), config: &GameOverlay) -> Bounds {
    let offset = config.edge_offset;
    let (x, y) = match config.edge_side.as_str() {
        "left" => (0, offset),
        "right" => (10000, offset),
        "bottom" => (offset, 10000),
        _ => (offset, 0),
    };
    place(area, size, x, y)
}

pub(super) fn drop_at(
    area: Bounds,
    (w, h): (i32, i32),
    grab: (f64, f64),
    point: POINT,
) -> (u16, u16) {
    (
        ratio(
            area.w - w,
            point.x - area.x - (grab.0 * f64::from(w)).round() as i32,
        ),
        ratio(
            area.h - h,
            point.y - area.y - (grab.1 * f64::from(h)).round() as i32,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use batteryhub::monitor::Monitor;

    const LEFT: Bounds = Bounds {
        x: -2560,
        y: -720,
        w: 2560,
        h: 1440,
    };

    #[test]
    fn anchor_and_drag_use_available_travel_and_preserve_the_grab_point() {
        for size in [(82, 36), (128, 62), (235, 88), (500, 190)] {
            let edge = place(LEFT, size, 10000, 10000);
            assert_eq!(edge.x + edge.w, 0);
            assert_eq!(edge.y + edge.h, 720);
            let point = POINT { x: -1270, y: -418 };
            let (x, y) = drop_at(LEFT, size, (0.25, 0.75), point);
            let rect = place(LEFT, size, x, y);
            assert_eq!(rect.x + (f64::from(rect.w) * 0.25).round() as i32, point.x);
            assert_eq!(rect.y + (f64::from(rect.h) * 0.75).round() as i32, point.y);
        }
        assert_eq!(
            drop_at(LEFT, (200, 34), (0., 0.), POINT { x: 800, y: -2000 }),
            (10000, 0)
        );
    }

    #[test]
    fn warning_strip_and_hud_at_the_same_anchor_never_cover_each_other() {
        let m = Monitor::open(true);
        let badges = vec![
            Badge::game(
                &batteryhub::demo()[0],
                &m,
                crate::shell_tray::dock::GamePalette::resolve(&m.settings),
            );
            40
        ];
        for (side, x, y) in [
            ("left", 0, 5000),
            ("right", 10000, 5000),
            ("top", 5000, 0),
            ("bottom", 5000, 10000),
        ] {
            for dpi in [96, 120, 144, 168, 192, 288] {
                for count in [1, badges.len()] {
                    let c = GameOverlay {
                        edge_side: side.into(),
                        edge_thickness: 12,
                        x,
                        y,
                        ..Default::default()
                    };
                    let area = Bounds {
                        w: 540,
                        h: 360,
                        ..LEFT
                    };
                    let strip = Frame::signal(&c, dpi, area, Severity::Emergency).unwrap();
                    let r = place_signal(area, strip.size, &c);
                    let (hud, rect) =
                        Frame::hud(&c, &badges[..count], dpi, area, false, Some(r)).unwrap();
                    assert!(rect.x >= area.x && rect.x + rect.w <= area.x + area.w);
                    assert!(rect.y >= area.y && rect.y + rect.h <= area.y + area.h);
                    for (tile, _) in hud.tiles {
                        let drawn = Bounds {
                            x: rect.x + tile.x,
                            y: rect.y + tile.y,
                            ..tile
                        };
                        assert!(
                            !drawn.overlaps(r),
                            "{side} at {dpi} DPI: {drawn:?} vs {r:?}"
                        );
                    }
                    let (idle, restored) =
                        Frame::hud(&c, &badges[..count], dpi, area, false, None).unwrap();
                    assert_eq!(restored, place(area, idle.size, x, y));
                }
            }
        }
    }

    #[test]
    fn signal_uses_one_two_or_three_segments_without_creating_text_or_controls() {
        for vertical in [true, false] {
            let config = GameOverlay {
                edge_side: if vertical { "left" } else { "top" }.into(),
                vertical: !vertical,
                ..Default::default()
            };
            assert!(Frame::signal(&config, 96, LEFT, Severity::Normal).is_none());
            for (level, segments) in [
                (Severity::Low, 1),
                (Severity::Critical, 2),
                (Severity::Emergency, 3),
            ] {
                let f = Frame::signal(&config, 144, LEFT, level).unwrap();
                assert!(f.tiles.is_empty() && !f.editing);
                let mut samples = vec![false];
                let image = f.draw();
                for i in 0..108 {
                    let idx = if vertical { i * 6 + 3 } else { 3 * 108 + i };
                    samples.push(image[idx * 4 + 3] > 0);
                }
                assert_eq!(
                    samples.windows(2).filter(|p| !p[0] && p[1]).count(),
                    segments
                );
            }
        }
    }

    #[test]
    fn shortest_thickest_emergency_signal_keeps_three_visible_segments() {
        let config = GameOverlay {
            edge_length: 24,
            edge_thickness: 12,
            ..Default::default()
        };
        let frame = Frame::signal(&config, 96, LEFT, Severity::Emergency).unwrap();
        let pixels = frame.draw();
        let samples: Vec<_> = std::iter::once(false)
            .chain(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .skip(6 * 24)
                    .take(24)
                    .map(|px| px[3] > 0),
            )
            .collect();
        assert_eq!(samples.windows(2).filter(|p| !p[0] && p[1]).count(), 3);
    }

    #[test]
    fn signal_edges_honor_position_scale_and_custom_color_on_negative_work_areas() {
        for side in ["top", "right", "bottom", "left"] {
            for offset in [0, 5000, 10000] {
                let c = GameOverlay {
                    edge_side: side.into(),
                    edge_offset: offset,
                    edge_colors: ["#123456", "#ABCDEF", "#987654"].map(String::from),
                    ..Default::default()
                };
                let frame = Frame::signal(&c, 192, LEFT, Severity::Critical).unwrap();
                let r = place_signal(LEFT, frame.size, &c);
                assert!(
                    frame
                        .draw()
                        .as_chunks::<4>()
                        .0
                        .contains(&[0xEF, 0xCD, 0xAB, 255])
                );
                match side {
                    "top" | "bottom" => {
                        assert_eq!(frame.size, (144, 8));
                        assert_eq!(r.y, if side == "top" { -720 } else { 712 });
                        assert_eq!(r.x, -2560 + 2416 * i32::from(offset) / 10000);
                    }
                    _ => {
                        assert_eq!(frame.size, (8, 144));
                        assert_eq!(r.x, if side == "left" { -2560 } else { -8 });
                        assert_eq!(r.y, -720 + 1296 * i32::from(offset) / 10000);
                    }
                }
            }
        }
    }

    #[test]
    fn devices_wrap_on_the_same_monitor_and_draw_premultiplied_pixels() {
        let m = Monitor::open(true);
        let badge = Badge::game(
            &batteryhub::demo()[0],
            &m,
            crate::shell_tray::dock::GamePalette::resolve(&m.settings),
        );
        let badges = vec![badge; 16];
        let area = Bounds {
            w: 320,
            h: 290,
            ..LEFT
        };
        for vertical in [false, true] {
            for dpi in [96, 120, 144, 192, 288] {
                let config = GameOverlay {
                    vertical,
                    ..GameOverlay::default()
                };
                let frame = Frame::build(&config, &badges, dpi, area, false).unwrap();
                assert!(frame.size.0 <= area.w && frame.size.1 <= area.h);
                for (i, (tile, _)) in frame.tiles.iter().enumerate() {
                    assert!(frame.tiles[..i].iter().all(|(b, _)| !tile.overlaps(*b)));
                }
                let pixels = frame.draw();
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|v| *v <= p[3]))
                );
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 180));
            }
        }
    }
}
