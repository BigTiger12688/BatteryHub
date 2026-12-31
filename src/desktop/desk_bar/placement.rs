use super::{
    Badge, Item, Surface,
    screens::{Bounds, Host, Screen},
};
use batteryhub::monitor::DockPosition;
use windows_sys::Win32::Foundation::POINT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub parent: isize,
    pub rect: Bounds,
    pub saved: DockPosition,
}

impl Place {
    /// Borderless games sometimes extend a pixel onto another monitor.
    /// Check the final badge after docking, collision resolution or fallback.
    pub fn covered_by(&self, game: Option<Bounds>) -> bool {
        game.is_some_and(|area| area.overlaps(self.rect))
    }

    // A moving Explorer boundary must not push a row of unrelated devices.
    // Rank previously docked children by whether their own slot is still
    // usable, applying the same axis, host and clearance as actual placement.
    pub fn displaced(&self, screens: &[Screen], buttons: &[(isize, Bounds)]) -> bool {
        let Some(screen) = screens.iter().find(|s| s.matches(&self.saved.monitor)) else {
            return true;
        };
        let Some(host) = screen.host.as_ref().filter(|h| h.hwnd == self.parent) else {
            return true;
        };
        let bar = host.area;
        let gap = (screen.dpi as i32 / 48).max(2);
        let (start, end) = along(bar, self.rect);
        let (left, right) = along(bar, bar);
        start < left
            || end > right
            || controls(host, buttons).any(|r| {
                let (a, b) = along(bar, r);
                a < end + gap && b + gap > start
            })
    }
}

fn along(bar: Bounds, r: Bounds) -> (i32, i32) {
    if bar.w >= bar.h {
        (r.x, r.x + r.w)
    } else {
        (r.y, r.y + r.h)
    }
}

fn controls<'a>(
    host: &'a Host,
    buttons: &'a [(isize, Bounds)],
) -> impl Iterator<Item = Bounds> + 'a {
    host.controls
        .iter()
        .chain(&host.widgets)
        .copied()
        .chain(
            buttons
                .iter()
                .filter_map(|(id, b)| (*id == host.hwnd).then_some(*b)),
        )
        .filter(|r| host.area.overlaps(*r))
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

// The closest free row is either the requested row or immediately above
// or below an obstacle. Compare actual pixel distances across those rows
// so a slight vertical overlap never forces a long horizontal jump.
fn desktop_position(area: Bounds, at: Bounds, taken: &[Bounds], gap: i32) -> Bounds {
    let mut best = at;
    let mut distance = i64::MAX;
    let edges = taken
        .iter()
        .filter(|b| area.overlaps(**b))
        .flat_map(|b| [b.y - gap - at.h, b.y + b.h + gap]);
    for y in std::iter::once(at.y).chain(edges) {
        let dy = i64::from(y - at.y);
        if y < area.y || y + at.h > area.y + area.h || dy * dy >= distance {
            continue;
        }
        let busy = taken
            .iter()
            .filter(|b| area.overlaps(**b) && b.y < y + at.h + gap && b.y + b.h + gap > y)
            .map(|b| (b.x, b.x + b.w))
            .collect();
        let Some(x) = nearest(area.x, area.w, at.w, at.x, busy, gap) else {
            continue;
        };
        let dx = i64::from(x - at.x);
        let score = dx * dx + dy * dy;
        if score == 0 {
            return at;
        }
        if score < distance {
            distance = score;
            best = Bounds { x, y, ..at };
        }
    }
    best
}

impl Surface {
    pub(super) fn for_screen(screen: &Screen, floating: bool) -> Self {
        let area = if !floating && let Some(host) = &screen.host {
            let mut bar = host.area;
            if bar.w >= bar.h {
                bar.h -= (screen.dpi as i32 / 48).max(2);
            }
            bar
        } else {
            screen.work
        };
        Self {
            dpi: screen.dpi,
            width: area.w,
            height: area.h,
        }
    }

    // Both actual placement and the preview fit the same physical pixel
    // grid. A vertical taskbar can require shrinking both axes again.
    pub(in crate::desktop) fn fit(self, badge: &Badge) -> (i32, i32) {
        self.fit_with(|dpi, height| badge.size(dpi, height))
    }

    pub(in crate::desktop) fn fit_layout(
        self,
        design: &batteryhub::monitor::IconLayout,
    ) -> (i32, i32) {
        self.fit_with(|dpi, height| Badge::layout_size(design, dpi, height))
    }

    fn fit_with(self, size: impl FnOnce(u32, u32) -> (i32, i32)) -> (i32, i32) {
        let (w, h) = size(self.dpi.clamp(1, 768), self.height.max(1) as u32);
        let width = self.width.max(1);
        if w <= width {
            (w, h)
        } else {
            (width, ((h * width + w / 2) / w).max(1))
        }
    }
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
            let (w, h) = Surface::for_screen(screen, false).fit(&item.badge);
            let (x, y) = goal(w, h);
            let auto = item.auto.filter(|_| drag.is_none());
            let spacing = auto.map_or(gap, |(_, dip)| {
                (i32::from(dip) * screen.dpi as i32 + 48) / 96
            });
            // Keep Explorer controls clear even when inter-badge spacing is zero.
            let busy = controls(host, self.buttons)
                .map(|r| along(bar, r))
                .map(|(a, b)| (a - gap, b + gap))
                .chain(
                    self.taken
                        .iter()
                        .copied()
                        .filter(|r| bar.overlaps(*r))
                        .map(|r| along(bar, r))
                        .map(|(a, b)| (a - spacing, b + spacing)),
                )
                .collect();
            let along = if horizontal {
                nearest(
                    bar.x,
                    bar.w,
                    w,
                    if auto.is_some() { bar.x + bar.w } else { x },
                    busy,
                    0,
                )
            } else {
                nearest(
                    bar.y,
                    bar.h,
                    h,
                    if auto.is_some() { bar.y + bar.h } else { y },
                    busy,
                    0,
                )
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
        // Even when the pointer is just outside the taskbar, a floating
        // badge must leave the full strip of Explorer controls accessible.
        let area = screen.work;
        let (w, h) = Surface::for_screen(screen, true).fit(&item.badge);
        let (x, y) = goal(w, h);
        let x = x.clamp(area.x, area.x + (area.w - w).max(0));
        let y = y.clamp(area.y, area.y + (area.h - h).max(0));
        let rect = desktop_position(area, Bounds { x, y, w, h }, self.taken, gap);
        Place {
            parent: 0,
            rect,
            saved: saved(screen, rect),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Item {
        let d = &batteryhub::demo()[0];
        Item {
            key: d.key.clone(),
            title: d.name.clone(),
            badge: Badge::new(d, &Default::default()),
            anchor: None,
            auto: None,
            floating: false,
        }
    }

    #[test]
    fn embedded_meters_reserve_space_for_auto_and_manual_across_displays() {
        for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
            let scale = |n: i32| (n * dpi as i32 + 48) / 96;
            for vertical in [false, true] {
                for opposite_edge in [false, true] {
                    let area = Bounds {
                        x: -3000,
                        y: -2600,
                        w: 2800,
                        h: 2400,
                    };
                    let cross = scale(48);
                    let bar = if vertical {
                        Bounds {
                            x: area.x + if opposite_edge { area.w - cross } else { 0 },
                            w: cross,
                            ..area
                        }
                    } else {
                        Bounds {
                            y: area.y + if opposite_edge { area.h - cross } else { 0 },
                            h: cross,
                            ..area
                        }
                    };
                    let (_, end) = along(bar, bar);
                    let obstacle = |offset, width| {
                        if vertical {
                            Bounds {
                                x: bar.x + scale(8),
                                y: end - offset - width,
                                w: scale(32),
                                h: width,
                            }
                        } else {
                            Bounds {
                                x: end - offset - width,
                                y: bar.y + scale(8),
                                w: width,
                                h: scale(32),
                            }
                        }
                    };
                    let tray = obstacle(0, scale(120));
                    let mut screen = Screen {
                        id: "left".into(),
                        name: "left".into(),
                        primary: false,
                        area,
                        work: area,
                        dpi,
                        host: Some(Host {
                            hwnd: 1,
                            area: bar,
                            controls: vec![tray],
                            widgets: Vec::new(),
                        }),
                    };
                    let mut item = example();
                    item.auto = Some((0, 0));
                    let buttons = [(2, bar)]; // a different monitor's stale UIA result
                    let place = |screen: &Screen, item: &Item, taken: &[Bounds], drag| {
                        Target {
                            screen,
                            buttons: &buttons,
                            taken,
                        }
                        .place(item, None, drag, false)
                    };
                    let before = place(&screen, &item, &[], None);
                    for width in [94, 163, 76] {
                        let meter = obstacle(scale(118), scale(width));
                        screen.host.as_mut().unwrap().widgets = vec![meter, meter];
                        assert!(before.displaced(std::slice::from_ref(&screen), &buttons));
                        let last = place(&screen, &item, &[], None);
                        let first = place(&screen, &item, &[last.rect], None);
                        assert_eq!(last.parent, 1);
                        assert_eq!(
                            along(bar, last.rect).1,
                            along(bar, meter).0 - (dpi as i32 / 48).max(2)
                        );
                        assert_eq!(along(bar, first.rect).1, along(bar, last.rect).0);
                        assert!(!last.displaced(std::slice::from_ref(&screen), &buttons));
                        let mut manual = item.clone();
                        manual.auto = None;
                        let drop = Some((
                            POINT {
                                x: meter.x,
                                y: meter.y,
                            },
                            0.,
                            0.,
                        ));
                        let moved = place(&screen, &manual, &[last.rect], drop);
                        assert_eq!(moved.parent, 1);
                        assert!(!moved.rect.overlaps(last.rect));
                        assert!(!moved.rect.overlaps(meter));
                        assert!(!moved.rect.overlaps(tray));
                    }
                    screen.host.as_mut().unwrap().widgets.clear();
                    assert_eq!(place(&screen, &item, &[], None), before);
                }
            }
        }
    }

    #[test]
    fn automatic_row_follows_tray_resizes_and_preserves_user_positions() {
        for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
            for vertical in [false, true] {
                let span = 1600;
                let cross = dpi as i32 / 2;
                let area = Bounds {
                    x: -1800,
                    y: -1700,
                    w: span,
                    h: span,
                };
                let bar = if vertical {
                    Bounds { w: cross, ..area }
                } else {
                    Bounds { h: cross, ..area }
                };
                let (start, end) = along(bar, bar);
                let mut item = example();
                item.auto = Some((0, 8));
                for width in [190, 380, 60] {
                    let tray = if vertical {
                        Bounds {
                            y: end - width,
                            h: width,
                            ..bar
                        }
                    } else {
                        Bounds {
                            x: end - width,
                            w: width,
                            ..bar
                        }
                    };
                    let screen = Screen {
                        id: "a".into(),
                        name: "a".into(),
                        primary: false,
                        dpi,
                        area,
                        work: area,
                        host: Some(Host {
                            hwnd: 1,
                            area: bar,
                            controls: vec![tray],
                            widgets: Vec::new(),
                        }),
                    };
                    let place = |i: &Item, taken: &[Bounds]| {
                        Target {
                            screen: &screen,
                            buttons: &[],
                            taken,
                        }
                        .place(i, None, None, false)
                    };
                    let last = place(&item, &[]);
                    let first = place(&item, &[last.rect]);
                    assert_eq!(last.parent, 1);
                    assert_eq!(first.parent, 1);
                    assert_eq!(along(bar, last.rect).1, end - width - cross / 24);
                    assert_eq!(
                        along(bar, first.rect).1,
                        along(bar, last.rect).0 - (dpi as i32 * 8 + 48) / 96
                    );
                    let mut manual = item.clone();
                    manual.auto = None;
                    let saved = DockPosition {
                        monitor: screen.id.clone(),
                        x: 1000,
                        y: 1000,
                    };
                    let reserved = Target {
                        screen: &screen,
                        buttons: &[],
                        taken: &[],
                    }
                    .place(&manual, Some(&saved), None, false);
                    assert!(along(bar, reserved.rect).0 < start + span / 2);
                    assert_eq!(place(&item, &[reserved.rect]), last);
                    item.auto = Some((0, 0));
                    assert_eq!(
                        along(bar, place(&item, &[last.rect]).rect).1,
                        along(bar, last.rect).0
                    );
                    item.auto = Some((0, 8));
                }
            }
        }
    }

    #[test]
    fn game_coverage_is_per_badge_on_docked_and_detached_outputs() {
        let item = example();
        let area = Bounds {
            x: -2560,
            y: -170,
            w: 2560,
            h: 1440,
        };
        let adjacent = Bounds {
            x: -1,
            y: -240,
            w: 3841,
            h: 2160,
        };
        assert!(area.overlaps(adjacent));
        for dpi in [96, 120, 144, 192, 240, 288, 384] {
            let strip = (dpi as i32) / 2;
            let bar = Bounds {
                y: area.y + area.h - strip,
                h: strip,
                ..area
            };
            let screen = Screen {
                id: "left".into(),
                name: "left".into(),
                primary: false,
                dpi,
                area,
                work: Bounds {
                    h: area.h - strip,
                    ..area
                },
                host: Some(Host {
                    hwnd: 12,
                    area: bar,
                    controls: vec![],
                    widgets: Vec::new(),
                }),
            };
            let target = Target {
                screen: &screen,
                buttons: &[],
                taken: &[],
            };
            for floating in [true, false] {
                let badge = target.place(&item, None, None, floating);
                assert_eq!(badge.parent == 0, floating);
                assert!(!badge.covered_by(Some(adjacent)));
                let across = Bounds {
                    x: badge.rect.x + badge.rect.w - 1,
                    ..adjacent
                };
                assert!(badge.covered_by(Some(across)));
                assert!(badge.covered_by(Some(area)));
                assert!(!badge.covered_by(None));
            }
        }
    }

    #[test]
    fn a_growing_taskbar_keeps_neighbours_and_releases_the_original_slot() {
        for dpi in [96, 120, 144, 192, 240, 384] {
            for vertical in [false, true] {
                let strip = dpi as i32 / 2;
                let area = Bounds {
                    x: -1920,
                    y: -1080,
                    w: 1920,
                    h: 1080,
                };
                let bar = if vertical {
                    Bounds { w: strip, ..area }
                } else {
                    Bounds { h: strip, ..area }
                };
                let mut screen = Screen {
                    id: "left".into(),
                    name: "left".into(),
                    primary: false,
                    dpi,
                    area,
                    work: if vertical {
                        Bounds {
                            x: area.x + strip,
                            w: area.w - strip,
                            ..area
                        }
                    } else {
                        Bounds {
                            y: area.y + strip,
                            h: area.h - strip,
                            ..area
                        }
                    },
                    host: Some(Host {
                        hwnd: 7,
                        area: bar,
                        controls: vec![],
                        widgets: Vec::new(),
                    }),
                };
                let dock = |s: &Screen, item: &Item, taken: &[Bounds]| {
                    Target {
                        screen: s,
                        buttons: &[],
                        taken,
                    }
                    .place(item, item.anchor.as_ref(), None, false)
                };
                let mut first = example();
                let mut next = example();
                first.anchor = Some(saved(&screen, Bounds { w: 0, h: 0, ..area }));
                let a = dock(&screen, &first, &[]);
                next.anchor = Some(a.saved.clone());
                let b = dock(&screen, &next, &[a.rect]);
                assert_eq!((a.parent, b.parent), (7, 7));
                next.anchor = Some(b.saved.clone());
                // XAML (Windows 11) and regular child HWNDs (Windows 10) must
                // reserve the same gap and never reuse another display's x/y.
                let screens = std::slice::from_ref(&screen);
                assert!(!a.displaced(screens, &[(42, a.rect)]));
                assert!(a.displaced(screens, &[(7, a.rect)]));
                assert!(!b.displaced(screens, &[(7, a.rect)]));
                screen.host.as_mut().unwrap().controls.push(a.rect);
                let monitors = std::slice::from_ref(&screen);
                assert!(
                    next.priority(Some((&next, 1, &b)), monitors, &[])
                        < first.priority(Some((&first, 0, &a)), monitors, &[]),
                    "the app buttons cover only the first indicator at {dpi} DPI, vertical={vertical}"
                );
                assert_eq!(dock(&screen, &next, &[]).rect, b.rect);
                let moved = dock(&screen, &first, &[b.rect]);
                assert_eq!(moved.parent, 7);
                assert!(!moved.rect.overlaps(a.rect) && !moved.rect.overlaps(b.rect));
                screen.host.as_mut().unwrap().controls.clear();
                assert_eq!(dock(&screen, &first, &[b.rect]).rect, a.rect);
            }
        }
    }

    #[test]
    fn physical_drop_fits_taskbar_at_each_dpi_and_restores_independently() {
        let item = example();
        for dpi in [96, 120, 144, 192, 240, 384] {
            let bar_height = dpi as i32 / 2;
            let screen = Screen {
                id: "left".into(),
                name: "left".into(),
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
                    widgets: Vec::new(),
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
            let edge = t.place(
                &item,
                None,
                Some((
                    POINT {
                        x: -1800,
                        y: screen.work.h - 1,
                    },
                    0.5,
                    0.5,
                )),
                true,
            );
            assert_eq!(edge.parent, 0);
            assert_eq!(edge.rect.y + edge.rect.h, screen.work.h);
            assert_eq!(edge, t.place(&item, Some(&edge.saved), None, true));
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
    fn previews_fit_the_current_host_without_reusing_the_previous_badge_size() {
        let mut item = example();
        let d = &batteryhub::demo()[0];
        let mut settings = batteryhub::monitor::Settings::default();
        let mut screen = Screen {
            id: "display".into(),
            name: "display".into(),
            primary: true,
            dpi: 96,
            area: Bounds {
                w: 1920,
                h: 1080,
                ..Default::default()
            },
            work: Bounds {
                w: 1920,
                h: 1040,
                ..Default::default()
            },
            host: Some(Host {
                hwnd: 7,
                area: Bounds {
                    y: 1040,
                    w: 1920,
                    h: 40,
                    ..Default::default()
                },
                controls: vec![],
                widgets: Vec::new(),
            }),
        };
        for dpi in [96, 120, 144, 192] {
            screen.dpi = dpi;
            let target = Target {
                screen: &screen,
                buttons: &[],
                taken: &[],
            };
            for floating in [false, true] {
                let area = Surface::for_screen(&screen, floating);
                for size in ["compact", "large"] {
                    settings.dock_size = size.into();
                    item.badge = Badge::new(d, &settings);
                    let placed = target.place(&item, None, None, floating);
                    let (w, h) = (placed.rect.w, placed.rect.h);
                    if dpi == 96 {
                        assert_eq!(
                            h,
                            match (size, floating) {
                                ("compact", _) => 26,
                                (_, true) => 42,
                                (_, false) => 38,
                            }
                        );
                    }
                    let expected = item.badge.render(w, h, false, false, floating);
                    let actual = item
                        .badge
                        .preview_at(area.fit(&item.badge), false, floating);
                    assert_eq!(actual, Badge::preview_pixels(w, h, &expected));
                }
            }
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
            name: "upper".into(),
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
                widgets: Vec::new(),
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
        let size = Surface::for_screen(&screen, false).fit(&item.badge);
        assert_eq!(size, (pos.rect.w, pos.rect.h));
        assert_eq!(size.0, 48);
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
            name: "portrait".into(),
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
                widgets: Vec::new(),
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
            (-800, 800, 120)
        );
        assert_eq!(
            desktop,
            target.place(&item, Some(&desktop.saved), None, true)
        );
        let pref = settings.devices.get(&item.key).unwrap();
        let layout = pref.dock_layout.as_ref().unwrap();
        for (floating, placed) in [(false, &docked), (true, &desktop)] {
            let area = Surface::for_screen(&screen, floating);
            let size = area.fit_layout(layout);
            assert_eq!(size, (placed.rect.w, placed.rect.h));
            assert_eq!(size, area.fit(&item.badge));
        }
        let busy = Target {
            buttons: &[(11, screen.host.as_ref().unwrap().area)],
            ..target
        }
        .place(&item, None, None, false);
        assert_eq!(busy.parent, 0);
        assert_eq!((busy.rect.x, busy.rect.w, busy.rect.h), (-800, 800, 120));
        let free = Target {
            screen: &Screen {
                work: screen.area,
                host: None,
                ..screen.clone()
            },
            ..target
        }
        .place(&item, None, None, true);
        assert_eq!((free.rect.x, free.rect.w, free.rect.h), (-960, 960, 144));
    }

    #[test]
    fn a_small_vertical_overlap_uses_the_nearest_free_edge() {
        let area = Bounds {
            x: 0,
            y: 0,
            w: 1920,
            h: 1000,
        };
        let other = Bounds {
            x: 400,
            y: 100,
            w: 120,
            h: 32,
        };
        let at = Bounds { y: 131, ..other };
        let resolved = desktop_position(area, at, &[other], 2);
        assert_eq!(resolved, Bounds { y: 134, ..at });
        assert_eq!(desktop_position(area, resolved, &[other], 2), resolved);
        let beside = Bounds { x: 519, ..other };
        assert_eq!(
            desktop_position(area, beside, &[other], 2),
            Bounds { x: 522, ..beside }
        );
        let below = Bounds { y: 134, ..other };
        assert_eq!(
            desktop_position(area, at, &[other, below], 2),
            Bounds { y: 168, ..at }
        );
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
        // Only the final insertion may switch sides of this button group.
        assert_eq!(nearest(0, 1920, 120, 739, vec![(400, 1200)], 2), Some(278));
        assert_eq!(nearest(0, 1920, 120, 740, vec![(400, 1200)], 2), Some(1202));
        let busy = vec![(930, 1000), (10, 500), (400, 540), (612, 680)];
        assert_eq!(nearest(0, 1000, 70, 360, busy.clone(), 2), Some(682));
        assert_eq!(nearest(0, 1000, 60, 360, busy.clone(), 2), Some(542));
        assert_eq!(nearest(0, 1000, 70, 930, busy.clone(), 2), Some(858));
        assert_eq!(nearest(0, 1000, 290, 700, busy, 2), None);
        assert_eq!(nearest(-1920, 1920, 96, -800, vec![], 3), Some(-800));
    }
}
