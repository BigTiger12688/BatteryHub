use super::{
    Item,
    screens::{Bounds, Screen},
};
use batteryhub::monitor::DockPosition;
use windows_sys::Win32::Foundation::POINT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub parent: isize,
    pub rect: Bounds,
    pub saved: DockPosition,
}

fn encode(offset: i32, travel: i32) -> u16 {
    if travel <= 0 {
        return 0;
    }
    ((f64::from(offset) / f64::from(travel)).clamp(0., 1.) * 10_000.).round() as u16
}

fn decode(origin: i32, travel: i32, fraction: u16) -> i32 {
    origin.saturating_add(
        (f64::from(travel.max(0)) * f64::from(fraction.min(10000)) / 10000.).round() as i32,
    )
}

fn saved(screen: &Screen, rect: Bounds) -> DockPosition {
    let s = screen.area;
    DockPosition {
        monitor: screen.id.clone(),
        x: encode(rect.x - s.x, s.w - rect.w),
        y: encode(rect.y - s.y, s.h - rect.h),
    }
}

// Find the closest unoccupied start along either axis. Always clamp the
// entire badge, not just its centre. Compensate for near-touching controls.
fn nearest(
    start: i32,
    span: i32,
    width: i32,
    at: i32,
    mut occupied: Vec<(i32, i32)>,
    gap: i32,
) -> Option<i32> {
    let end = start + span;
    let mut pos = start;
    let mut options = vec![];
    occupied.sort_unstable();
    occupied.push((end + gap, end + gap));
    for (left, right) in occupied {
        if right <= start || left > end + gap {
            continue;
        }
        let last = (left - gap).min(end) - width;
        if pos <= last {
            options.push(at.clamp(pos, last));
        }
        pos = pos.max(right + gap);
    }
    options
        .into_iter()
        .min_by_key(|&p| (p.abs_diff(at), p < at))
}

pub(super) struct Target<'a> {
    pub screen: &'a Screen,
    pub buttons: &'a [(isize, Bounds)],
    pub taken: &'a [Bounds],
}

impl Target<'_> {
    pub fn place(
        &self,
        item: &Item,
        anchor: Option<&DockPosition>,
        drag: Option<(POINT, f64, f64)>,
        floating: bool,
    ) -> Place {
        let screen = self.screen;
        let s = screen.area;
        let gap = (screen.dpi as i32 / 48).max(2);
        // A wide canvas can exceed a vertical taskbar or even a narrow HiDPI
        // desktop. Fit both axes before applying the grab point or saved anchor.
        let size = |max_width: i32, max_height: i32| {
            let (w, h) = item.badge.size(screen.dpi, max_height.max(1) as u32);
            let width = max_width.max(1);
            if w <= width {
                (w, h)
            } else {
                (width, ((h * width + w / 2) / w).max(1))
            }
        };
        let goal = |w, h| match drag {
            Some((pt, fx, fy)) => (
                pt.x - (fx * w as f64).round() as i32,
                pt.y - (fy * h as f64).round() as i32,
            ),
            None => (
                decode(s.x, s.w - w, anchor.map_or(1000, |p| p.x)),
                decode(s.y, s.h - h, anchor.map_or(10000, |p| p.y)),
            ),
        };
        if let Some(host) = &screen.host
            && !floating
        {
            let bar = host.area;
            let horizontal = bar.w >= bar.h;
            let (w, h) = size(bar.w, if horizontal { bar.h - gap } else { bar.h });
            let (x, y) = goal(w, h);
            let axis = |r: Bounds| {
                if horizontal {
                    (r.x, r.x + r.w)
                } else {
                    (r.y, r.y + r.h)
                }
            };
            let busy = host
                .controls
                .iter()
                .chain(
                    self.buttons
                        .iter()
                        .filter_map(|(id, b)| (*id == host.hwnd).then_some(b)),
                )
                .chain(self.taken)
                .filter(|b| bar.overlaps(**b))
                .copied()
                .map(axis)
                .collect();
            let along = if horizontal {
                nearest(bar.x, bar.w, w, x, busy, gap)
            } else {
                nearest(bar.y, bar.h, h, y, busy, gap)
            };
            if let Some(p) = along {
                let rect = if horizontal {
                    Bounds {
                        x: p,
                        y: bar.y + (bar.h - h) / 2,
                        w,
                        h,
                    }
                } else {
                    Bounds {
                        x: bar.x + (bar.w - w) / 2,
                        y: p,
                        w,
                        h,
                    }
                };
                return Place {
                    parent: host.hwnd,
                    rect,
                    saved: saved(screen, rect),
                };
            }
        }
        // A display may have no taskbar, or Explorer can be rebuilding it.
        // Keep the user's dock preference so we will retry on the next refresh.
        let area = if floating { s } else { screen.work };
        let (w, h) = size(area.w, area.h);
        let (x, y) = goal(w, h);
        let x = x.clamp(area.x, area.x + (area.w - w).max(0));
        let y = y.clamp(area.y, area.y + (area.h - h).max(0));
        let mut rect = Bounds { x, y, w, h };
        for dy in 0..=self.taken.len() as i32 {
            rect.y = y - (h + gap) * dy;
            if rect.y < area.y {
                rect.y = y + (h + gap) * dy;
            }
            if rect.y + h > area.y + area.h {
                continue;
            }
            let busy = self
                .taken
                .iter()
                .filter(|b| b.y < rect.y + h && b.y + b.h > rect.y)
                .map(|b| (b.x, b.x + b.w))
                .collect();
            if let Some(left) = nearest(area.x, area.w, w, x, busy, gap) {
                rect.x = left;
                return Place {
                    parent: 0,
                    rect,
                    saved: saved(screen, rect),
                };
            }
        }
        rect.y = y;
        Place {
            parent: 0,
            rect,
            saved: saved(screen, rect),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::screens::Host;
    use super::*;
    use crate::shell_tray::dock::Badge;

    fn example() -> Item {
        let d = &batteryhub::demo()[0];
        Item {
            key: d.key.clone(),
            title: d.name.clone(),
            badge: Badge::new(d, &Default::default()),
            anchor: None,
            floating: false,
        }
    }

    #[test]
    fn physical_drop_fits_taskbar_at_each_dpi_and_restores_independently() {
        let item = example();
        for dpi in [96, 120, 144, 192, 240, 384] {
            let bar_height = dpi as i32 / 2;
            let screen = Screen {
                id: "left".into(),
                primary: false,
                dpi,
                area: Bounds {
                    x: -3840,
                    y: 0,
                    w: 3840,
                    h: 2160,
                },
                work: Bounds {
                    x: -3840,
                    y: 0,
                    w: 3840,
                    h: 2160 - bar_height,
                },
                host: Some(Host {
                    hwnd: 7,
                    area: Bounds {
                        x: -3840,
                        y: 2160 - bar_height,
                        w: 3840,
                        h: bar_height,
                    },
                    controls: vec![],
                }),
            };
            let t = Target {
                screen: &screen,
                buttons: &[],
                taken: &[],
            };
            let at = Some((POINT { x: -980, y: 2159 }, 0.45, 0.5));
            let first = t.place(&item, None, at, false);
            assert_eq!(first.parent, 7);
            assert!(first.rect.y >= screen.work.h && first.rect.y + first.rect.h <= 2160);
            assert_eq!(first.saved.monitor, "left");
            assert_eq!(first, t.place(&item, Some(&first.saved), None, false));
            let other = Target {
                taken: &[first.rect],
                ..t
            }
            .place(&item, None, at, false);
            assert!(!first.rect.overlaps(other.rect));
            let desktop = t.place(
                &item,
                None,
                Some((POINT { x: -1800, y: 980 }, 0.5, 0.5)),
                true,
            );
            assert_eq!(desktop.parent, 0);
            assert_eq!(desktop, t.place(&item, Some(&desktop.saved), None, true));
            let busy = Target {
                buttons: &[(7, screen.host.as_ref().unwrap().area)],
                ..t
            }
            .place(&item, None, at, false);
            assert_eq!(busy.parent, 0);
            assert!(busy.rect.y + busy.rect.h <= screen.work.h);
        }
    }

    #[test]
    fn vertical_taskbar_uses_y_and_keeps_badge_in_client_area() {
        let item = example();
        let area = Bounds {
            x: 0,
            y: -1080,
            w: 48,
            h: 1080,
        };
        let screen = Screen {
            id: "upper".into(),
            primary: false,
            dpi: 96,
            area: Bounds {
                x: 0,
                y: -1080,
                w: 1920,
                h: 1080,
            },
            work: Bounds {
                x: 48,
                y: -1080,
                w: 1872,
                h: 1080,
            },
            host: Some(Host {
                hwnd: 8,
                area,
                controls: vec![],
            }),
        };
        let t = Target {
            screen: &screen,
            buttons: &[],
            taken: &[],
        };
        let pos = t.place(
            &item,
            None,
            Some((POINT { x: 20, y: -900 }, 0.5, 0.5)),
            false,
        );
        assert_eq!(pos.parent, 8);
        assert!(pos.rect.x >= 0 && pos.rect.x + pos.rect.w <= area.w);
        assert_eq!(t.place(&item, Some(&pos.saved), None, false), pos);
    }

    #[test]
    fn wide_custom_layout_fits_a_narrow_high_dpi_monitor_and_its_side_taskbar() {
        let mut item = example();
        let mut settings = batteryhub::monitor::Settings::default();
        settings.edit(&item.key).dock_layout =
            Some(crate::shell_tray::dock::example_layout(320, 48, "shape"));
        item.badge = Badge::new(&batteryhub::demo()[0], &settings);
        let screen = Screen {
            id: "portrait".into(),
            primary: false,
            dpi: 384,
            area: Bounds {
                x: -960,
                y: -1440,
                w: 960,
                h: 1440,
            },
            work: Bounds {
                x: -800,
                y: -1440,
                w: 800,
                h: 1440,
            },
            host: Some(Host {
                hwnd: 11,
                area: Bounds {
                    x: -960,
                    y: -1440,
                    w: 160,
                    h: 1440,
                },
                controls: vec![],
            }),
        };
        let target = Target {
            screen: &screen,
            buttons: &[],
            taken: &[],
        };
        let docked = target.place(&item, None, None, false);
        assert_eq!(docked.parent, 11);
        assert_eq!(
            (docked.rect.x, docked.rect.w, docked.rect.h),
            (-960, 160, 24)
        );
        let desktop = target.place(&item, None, None, true);
        assert_eq!(
            (desktop.rect.x, desktop.rect.w, desktop.rect.h),
            (-960, 960, 144)
        );
        assert_eq!(
            desktop,
            target.place(&item, Some(&desktop.saved), None, true)
        );
        let busy = Target {
            buttons: &[(11, screen.host.as_ref().unwrap().area)],
            ..target
        }
        .place(&item, None, None, false);
        assert_eq!(busy.parent, 0);
        assert_eq!((busy.rect.x, busy.rect.w, busy.rect.h), (-800, 800, 120));
    }

    #[test]
    fn roundtrip_preserves_physical_points_and_edges_on_mixed_displays() {
        for (origin, pixels) in [(-3840, 3420), (0, 1830), (1920, 2152), (-900, 0)] {
            for offset in 0..=pixels {
                assert_eq!(
                    decode(origin, pixels, encode(offset, pixels)),
                    origin + offset
                );
            }
        }
        assert_eq!(decode(-2560, 2200, 10000), -360);
        assert_eq!(encode(-19, 1800), 0);
        assert_eq!(encode(1980, 1800), 10000);
        assert_eq!(decode(0, 1200, encode(800, 1600)), 600);
    }

    #[test]
    fn nearest_free_space_avoids_notifications_and_other_devices() {
        let busy = vec![(930, 1000), (10, 500), (400, 540), (612, 680)];
        assert_eq!(nearest(0, 1000, 70, 360, busy.clone(), 2), Some(682));
        assert_eq!(nearest(0, 1000, 60, 360, busy.clone(), 2), Some(542));
        assert_eq!(nearest(0, 1000, 70, 930, busy.clone(), 2), Some(858));
        assert_eq!(nearest(0, 1000, 290, 700, busy, 2), None);
        assert_eq!(nearest(-1920, 1920, 96, -800, vec![], 3), Some(-800));
    }
}
