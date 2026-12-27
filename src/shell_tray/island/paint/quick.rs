//! Momentary, read-only list. It shares the device row renderer with the
//! island but has its own screen, scale, visibility and placement.
use super::*;
use batteryhub::{
    localize::translate,
    monitor::{BatteryIsland, Monitor, QuickView},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickList {
    pub config: QuickView,
    view: Content,
    title: String,
}

#[derive(Debug)]
struct Grid {
    g: Geometry,
    frame: Placement,
    rows: usize,
    columns: usize,
    pages: usize,
}

impl Grid {
    fn fit(config: &QuickView, count: usize, dpi: u32, w: i32, h: i32) -> Option<Self> {
        let base = BatteryIsland {
            scale: config.scale,
            ..Default::default()
        };
        let g = Geometry::fit(&base, 0, dpi, w, h)?;
        let px = |d| g.px(d);
        let margin = px(12).min(w / 16).min(h / 16);
        let available = w - margin * 2;
        let width = available.min(px(354));
        let header = px(43);
        let pad = px(9);
        let line = px(56);
        // Limit the backing store even for a wall of 8K monitors. The next
        // page can be shown while held; no off-screen rows or scrolling.
        let vertical = (h - margin * 2).min(2560);
        let max_rows = ((vertical - header - pad) / line).max(1) as usize;
        let max_cols = (available.min(2560) / width).clamp(1, 3) as usize;
        let entries = count.max(1);
        let columns = entries.div_ceil(max_rows).min(max_cols);
        let rows = entries.div_ceil(columns).min(max_rows);
        let pages = entries.div_ceil(rows * columns);
        let width = columns as i32 * width;
        let height = header + line * rows as i32 + pad;
        if height > h || width > w {
            return None;
        }
        let align = |space: i32, pos: u8| {
            let inset = margin.min(space / 2);
            inset + ((i64::from(space - 2 * inset) * i64::from(pos.min(100)) + 50) / 100) as i32
        };
        Some(Self {
            frame: Placement {
                x: align(w - width, config.x),
                y: align(h - height, config.y),
                w: width,
                h: height,
            },
            g,
            rows,
            columns,
            pages,
        })
    }

    fn page(&self, number: usize, count: usize) -> std::ops::Range<usize> {
        let capacity = self.rows * self.columns;
        let from = (number % self.pages) * capacity;
        from..(from + capacity).min(count)
    }
}

impl QuickList {
    pub(crate) fn capture(m: &Monitor, locale: &str) -> Self {
        let config = m.settings.quick_view.clone();
        let list = BatteryIsland {
            show_offline: config.show_offline,
            appearance: "theme".into(),
            ..Default::default()
        };
        let view = Content::capture_for(m, locale, &list);
        Self {
            config,
            view,
            title: translate(locale, "设备总览", "Dashboard").into(),
        }
    }

    pub(crate) fn draw(
        &self,
        dpi: u32,
        w: i32,
        h: i32,
        number: usize,
    ) -> Option<(Placement, Vec<u8>, usize)> {
        let grid = Grid::fit(&self.config, self.view.len(), dpi, w, h)?;
        let frame = grid.frame;
        let g = &grid.g;
        let px = |n| g.px(n);
        let mut palette = self.view.palette();
        palette.ink = icons::fine_stroke(palette.ink, palette.paper);
        let mut layer = Layer {
            map: Pixmap::new(frame.w as u32, frame.h as u32)?,
            g,
            palette,
            muted: icons::fine_stroke(mix(palette.paper, palette.ink, 65), palette.paper),
            accent: icons::fine_stroke(palette.accent, palette.paper),
        };
        silhouette(&mut layer.map, g, 1., palette.paper);
        let divider = mix(palette.paper, palette.ink, 12);
        layer.text(
            &self.title,
            Placement {
                x: px(21),
                y: px(4),
                w: frame.w - px(143),
                h: px(38),
            },
            15,
            650,
            "left",
            palette.ink,
        );
        let page = if grid.pages > 1 {
            format!("{} / {}", number % grid.pages + 1, grid.pages)
        } else {
            self.view.len().to_string()
        };
        layer.text(
            &page,
            Placement {
                x: frame.w - px(119),
                y: px(4),
                w: px(98),
                h: px(38),
            },
            13,
            550,
            "right",
            layer.muted,
        );
        let top = px(43) as f32;
        layer.line(
            &[(px(18) as f32, top), ((frame.w - px(18)) as f32, top)],
            1.,
            divider,
        );
        let col = frame.w / grid.columns as i32;
        for i in 1..grid.columns {
            let x = (i as i32 * col) as f32;
            layer.line(
                &[(x, top + px(9) as f32), (x, (frame.h - px(18)) as f32)],
                1.,
                divider,
            );
        }
        let indices = grid.page(number, self.view.len());
        if indices.is_empty() {
            layer.text(
                &self.view.empty,
                Placement {
                    x: px(12),
                    y: px(43),
                    w: frame.w - px(24),
                    h: px(56),
                },
                14,
                500,
                "center",
                layer.muted,
            );
        }
        for (index, row) in self.view.rows[indices].iter().enumerate() {
            let x = (index / grid.rows) as i32 * col;
            let y = px(43) + px(56) * (index % grid.rows) as i32 + px(28);
            layer.device_row(row, x, y, col);
        }
        let mut bytes = layer.map.take();
        for pixel in bytes.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2)
        }
        Some((frame, bytes, grid.pages))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_list_never_clips_rows_and_every_selected_device_is_visible() {
        let mut config = QuickView::default();
        for (w, h) in [
            (290, 150),
            (720, 1280),
            (1920, 1032),
            (2400, 1080),
            (3840, 2160),
            (7680, 4320),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240, 288, 384, 768] {
                for scale in [80, 100, 175] {
                    config.scale = scale;
                    for (x, y) in [(0, 0), (0, 100), (50, 50), (61, 15), (100, 0), (100, 100)] {
                        (config.x, config.y) = (x, y);
                        for count in [0, 1, 2, 7, 15, 29, 92, 270] {
                            let grid = Grid::fit(&config, count, dpi, w, h).expect("display");
                            let r = grid.frame;
                            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h);
                            if x == 50 {
                                assert!(
                                    (w - r.w - 2 * r.x).abs() <= 1
                                        && (h - r.h - 2 * r.y).abs() <= 1
                                )
                            }
                            assert!(r.w <= 2560 && r.h <= 2560);
                            assert!(
                                (0..grid.pages)
                                    .flat_map(|p| grid.page(p, count))
                                    .eq(0..count)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn quick_list_is_independent_of_island_device_filter_and_uses_live_status() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        m.settings.island.devices = Some(vec![]);
        let list = QuickList::capture(&m, "zh-CN");
        assert!(!list.view.rows.is_empty());
        let (rect, bytes, _) = list.draw(144, 1920, 1040, 0).unwrap();
        assert_eq!(bytes.len(), (rect.w * rect.h * 4) as usize);
        assert_eq!(bytes[3], 0);
        assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        m.settings.quick_view.show_offline = false;
        let filtered = QuickList::capture(&m, "en");
        assert!(filtered.view.rows.iter().all(|r| r.connected));
    }
}
