use super::{Badge, Bounds};
use batteryhub::{alerts::Severity, monitor::GameOverlay};
use windows_sys::Win32::Foundation::POINT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub size: (i32, i32),
    tiles: Vec<(Bounds, Badge)>,
    light: bool,
    editing: bool,
    signal: Option<Severity>,
}

// Large device lists wrap at the output boundary, never across displays.
// Keep the backing store bounded even on a virtual wall of monitors.
const MAX_PIXELS: i64 = 8 * 1024 * 1024;

impl Frame {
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
            light: config.light,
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
        let (w, h) = if config.vertical { (b, a) } else { (a, b) };
        Some(Self {
            size: (w.min(area.w), h.min(area.h)),
            tiles: vec![],
            light: false,
            editing: false,
            signal: Some(level),
        })
    }

    pub fn count(&self) -> usize {
        self.tiles.len()
    }

    pub fn draw(&self) -> Vec<u8> {
        let (w, h) = self.size;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        if let Some(level) = self.signal {
            // BGRA. Segments also convey urgency when colours are hard to tell
            // apart. No animation loop, permanent glow or full-screen tint.
            let (segments, ink) = match level {
                Severity::Emergency => (3, [91, 76, 255, 255]),
                Severity::Critical => (2, [45, 140, 255, 255]),
                _ => (1, [53, 217, 255, 255]),
            };
            let (length, thickness) = (w.max(h), w.min(h));
            let border = i32::from(thickness >= 4);
            let gap = (thickness / 2).clamp(1, 5);
            for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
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
            for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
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
            let image = badge.render(tile.w, tile.h, self.light, false, true);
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
    fn signal_uses_one_two_or_three_segments_without_creating_text_or_controls() {
        for vertical in [true, false] {
            let config = GameOverlay {
                vertical,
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
    fn devices_wrap_on_the_same_monitor_and_draw_premultiplied_pixels() {
        let m = Monitor::open(true);
        let badge = Badge::game(&batteryhub::demo()[0], &m);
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
                        .chunks_exact(4)
                        .all(|p| p[..3].iter().all(|v| *v <= p[3]))
                );
                assert!(pixels.chunks_exact(4).any(|p| p[3] > 180));
            }
        }
    }
}
