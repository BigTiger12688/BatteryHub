use super::Content;
use batteryhub::monitor::BatteryIsland;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Placement {
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub fn center(self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Toggle,
    Overview,
    Settings,
    Device(String),
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Geometry {
    pub compact: Placement,
    pub peek: Placement,
    pub panel: Placement,
    pub per_page: usize,
    pub pages: usize,
    pub(super) vertical: bool,
    pub(super) reverse: bool,
    pub(super) notch: bool,
    pub(super) edge_tab: bool,
    pub transient: bool,
    slots: usize,
    scale: i32,
    along_span: i32,
}

const ALONG_GAP: i32 = 6;

fn anchor(room: i32, gap: i32, offset: u8) -> i32 {
    gap + ((i64::from(room - 2 * gap) * i64::from(offset.min(100)) + 50) / 100) as i32
}

impl Geometry {
    /// Coordinates are relative to the work area of the selected display.
    /// Offset specifies the same fractional anchor on the monitor and island.
    /// An edge tab stays flush even when the open pill has an inset.
    pub fn fit(c: &BatteryIsland, count: usize, dpi: u32, w: i32, h: i32) -> Option<Self> {
        if w < 224 || h < 116 {
            return None;
        }
        let vertical = matches!(c.edge.as_str(), "left" | "right");
        let reverse = matches!(c.edge.as_str(), "bottom" | "right");
        let notch = c.shape == "notch";
        let edge_tab = c.visibility == "edge";
        let transient = c.visibility == "events";
        let inset = if notch {
            0
        } else if edge_tab {
            i32::from(c.edge_inset)
        } else {
            i32::from(c.inset)
        };
        let per_page = 5;
        let pages = count.max(1).div_ceil(per_page);
        let slots = count.clamp(1, per_page);
        let panel_w = if slots < 5 { 330 } else { 356 };
        let panel_h = if count < 2 { 94 } else { 150 };
        let scale = ((dpi.clamp(96, 768) * u32::from(c.scale) * 10 + 48) / 96) as i32;
        let scale = scale
            .min(6000)
            .min(w.min(100000) * 1000 / (panel_w + ALONG_GAP * 2 + 2))
            .min(h.min(100000) * 1000 / (panel_h + ALONG_GAP * 2 + 2));
        let px = |n: i32| (n * scale + 500) / 1000;
        let gap = px(ALONG_GAP);
        let inset = px(inset)
            .min(if vertical {
                w - px(panel_w) - gap
            } else {
                h - px(panel_h) - gap
            })
            .max(0);
        let position = |width: i32, height: i32, inset: i32| {
            let along = |room| anchor(room, gap, c.offset);
            let (x, y) = match c.edge.as_str() {
                "left" => (inset, along(h - height)),
                "right" => (w - inset - width, along(h - height)),
                "bottom" => (along(w - width), h - inset - height),
                _ => (along(w - width), inset),
            };
            Placement {
                x,
                y,
                w: width,
                h: height,
            }
        };
        let compact = if edge_tab || transient {
            let depth = if transient { 1 } else { px(6) };
            let tab_inset = if edge_tab { 0 } else { inset };
            if vertical {
                position(depth, px(64), tab_inset)
            } else {
                position(px(78), depth, tab_inset)
            }
        } else if vertical {
            position(px(54), px(84), inset)
        } else {
            position(px(if notch { 142 } else { 122 }), px(36), inset)
        };
        let peek = position(
            px(286),
            px(if vertical && !edge_tab && !transient {
                84
            } else {
                66
            }),
            inset,
        );
        let panel = position(px(panel_w), px(panel_h), inset);
        Some(Self {
            compact,
            peek,
            panel,
            per_page,
            pages,
            vertical,
            reverse,
            notch,
            edge_tab,
            transient,
            slots,
            scale,
            along_span: if vertical { h } else { w },
        })
    }
    pub(super) fn px(&self, n: i32) -> i32 {
        (n * self.scale + 500) / 1000
    }

    /// Use the open panel's inset and the compact island's fractional anchor
    /// along the edge, including for alerts resized to their content.
    pub(super) fn status_bounds(&self, width: i32, height: i32, offset: u8) -> Placement {
        let w = width.clamp(self.compact.w, self.peek.w);
        let h = height.clamp(self.compact.h, self.peek.h);
        // Round the anchor just once, exactly as in fit, even at fractional DPI.
        let along = |extent| anchor(self.along_span - extent, self.px(ALONG_GAP), offset);
        let edge = |start, size, target| {
            if self.reverse {
                start + size - target
            } else {
                start
            }
        };
        let (x, y) = if self.vertical {
            (edge(self.panel.x, self.panel.w, w), along(h))
        } else {
            (along(w), edge(self.panel.y, self.panel.h, h))
        };
        Placement { x, y, w, h }
    }

    /// Compact -> status pulse -> device controls. Interpolate both edges,
    /// not origin + size, so e.g. a bottom-docked island never jitters.
    pub fn at(&self, progress: f32) -> Placement {
        let (a, b, t) = if progress < 0.5 {
            (self.compact, self.peek, progress * 2.)
        } else {
            (self.peek, self.panel, progress * 2. - 1.)
        };
        let lerp = |u: i32, v: i32| u + ((v - u) as f32 * t.clamp(0., 1.)).round() as i32;
        let x = lerp(a.x, b.x);
        let y = lerp(a.y, b.y);
        Placement {
            x,
            y,
            w: lerp(a.x + a.w, b.x + b.w) - x,
            h: lerp(a.y + a.h, b.y + b.h) - y,
        }
    }
    pub(super) fn control(&self) -> Placement {
        let s = self.px(30);
        Placement {
            x: self.panel.w - self.px(18) - s,
            y: self.heading() / 2 - s / 2,
            w: s,
            h: s,
        }
    }
    pub(super) fn heading(&self) -> i32 {
        if self.slots == 1 {
            self.panel.h
        } else {
            self.px(68)
        }
    }
    pub(super) fn row(&self, index: usize) -> Placement {
        let side = self.px(if self.pages > 1 { 27 } else { 16 });
        let pitch = ((self.panel.w - 2 * side) / self.slots as i32).min(self.px(82));
        let x = (self.panel.w - pitch * self.slots as i32) / 2 + pitch * index as i32;
        Placement {
            x,
            y: self.px(68),
            w: pitch,
            h: self.px(74),
        }
    }
    pub(super) fn nav(&self, next: bool) -> Placement {
        let w = self.px(26);
        Placement {
            x: if next { self.panel.w - w } else { 0 },
            y: self.px(69),
            w,
            h: self.px(62),
        }
    }
    pub fn hit(&self, content: &Content, page: usize, x: i32, y: i32) -> Option<Hit> {
        if self.control().contains(x, y) {
            return Some(Hit::Settings);
        }
        if y < self.heading() {
            if self.slots == 1
                && let Some(row) = content.rows.first()
            {
                return Some(Hit::Device(row.key.clone()));
            }
            return Some(Hit::Overview);
        }
        if self.pages > 1 {
            if self.nav(false).contains(x, y) {
                return (page > 0).then_some(Hit::Previous);
            }
            if self.nav(true).contains(x, y) {
                return (page + 1 < self.pages).then_some(Hit::Next);
            }
        }
        if let Some(i) = (0..self.slots).find(|i| self.row(*i).contains(x, y)) {
            return content
                .rows
                .get(page * self.per_page + i)
                .map(|row| Hit::Device(row.key.clone()));
        }
        Some(Hit::Toggle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(edge: &str, r: Placement, w: i32, h: i32) -> i32 {
        match edge {
            "left" => r.x,
            "right" => w - r.x - r.w,
            "bottom" => h - r.y - r.h,
            "top" => r.y,
            _ => unreachable!(),
        }
    }

    #[test]
    fn only_an_open_edge_pill_uses_the_separate_scaled_inset() {
        let (w, h) = (3840, 2160);
        for edge in ["top", "bottom", "left", "right"] {
            let gap = |r| distance(edge, r, w, h);
            for (dpi, scale, offset) in [(96, 100, 0), (144, 125, 37), (192, 175, 100)] {
                for mode in ["always", "low", "charging", "events", "edge"] {
                    for shape in ["pill", "notch"] {
                        let c = BatteryIsland {
                            edge: edge.into(),
                            visibility: mode.into(),
                            shape: shape.into(),
                            scale,
                            offset,
                            inset: 8,
                            edge_inset: 24,
                            ..Default::default()
                        };
                        let g = Geometry::fit(&c, 6, dpi, w, h).unwrap();
                        let expected = match (shape, mode) {
                            ("notch", _) => 0,
                            (_, "edge") => g.px(24),
                            _ => g.px(8),
                        };
                        assert_eq!(gap(g.compact), if mode == "edge" { 0 } else { expected });
                        assert_eq!(gap(g.peek), expected);
                        assert_eq!(gap(g.panel), expected);
                        for (width, height) in [(195, 48), (235, 61), (400, 100)] {
                            let alert = g.status_bounds(g.px(width), g.px(height), offset);
                            assert_eq!(gap(alert), expected);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_full_size_status_has_the_same_anchor_as_the_peek() {
        for edge in ["top", "bottom", "left", "right"] {
            for (w, h, dpi) in [(1920, 1080, 96), (2560, 1440, 144), (224, 116, 192)] {
                for offset in 0..=100 {
                    let c = BatteryIsland {
                        edge: edge.into(),
                        visibility: "edge".into(),
                        offset,
                        edge_inset: 24,
                        ..Default::default()
                    };
                    let g = Geometry::fit(&c, 6, dpi, w, h).unwrap();
                    assert_eq!(g.status_bounds(g.peek.w, g.peek.h, offset), g.peek);
                }
            }
        }
    }

    #[test]
    fn edge_inset_is_clamped_once_for_the_full_transition_on_small_displays() {
        for edge in ["top", "bottom", "left", "right"] {
            for (w, h) in [(224, 116), (316, 138), (800, 320)] {
                let c = BatteryIsland {
                    edge: edge.into(),
                    visibility: "edge".into(),
                    edge_inset: 64,
                    scale: 175,
                    ..Default::default()
                };
                let mut g = Geometry::fit(&c, 5, 384, w, h).unwrap();
                let gap = |r| distance(edge, r, w, h);
                let room = if g.vertical {
                    w - g.panel.w
                } else {
                    h - g.panel.h
                };
                let expected = g.px(64).min((room - g.px(6)).max(0));
                assert_eq!(gap(g.compact), 0);
                assert_eq!(gap(g.panel), expected);
                assert_eq!(gap(g.peek), expected);
                g.peek = g.status_bounds(g.px(195), g.px(48), c.offset);
                for frame in 0..=20 {
                    let r = g.at(frame as f32 / 20.);
                    assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h);
                    if frame >= 10 {
                        assert_eq!(gap(r), expected);
                    }
                }
            }
        }
    }
}
