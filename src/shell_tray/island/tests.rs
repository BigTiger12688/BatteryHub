use super::*;
use batteryhub::Component;

fn sample(key: &str, percent: i32) -> Device {
    Device {
        name: key.into(),
        key: key.into(),
        kind: "mouse".into(),
        percent,
        ..Default::default()
    }
}

#[test]
fn conditional_islands_ignore_old_values_and_prefer_an_eligible_battery() {
    let mut m = Monitor::default();
    m.settings.island.visibility = "low".into();
    m.settings.island.focus = Some("fine".into());
    m.settings.edit("quiet").levels = Some([30, 20, 10]);
    m.devices = vec![
        sample("fine", 80),
        Device {
            cached_at: Some(30),
            charging: true,
            ..sample("stale", 0)
        },
        Device {
            connected: false,
            ..sample("gone", 0)
        },
        sample("quiet", 29),
    ];
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert_eq!(c.rows[c.featured.unwrap()].key, "quiet");
    m.devices[3].percent = 31;
    assert!(Content::capture(&m, "en").transient());
    m.devices[3].low_signal = true;
    assert!(!Content::capture(&m, "en").transient());
    m.devices[3].charging = true;
    assert!(Content::capture(&m, "en").transient());
    m.settings.island.visibility = "charging".into();
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert_eq!(c.rows[c.featured.unwrap()].key, "quiet");
    m.devices[3].full = true;
    assert!(Content::capture(&m, "en").transient());
    m.devices[3].full = false;
    m.settings.island.devices = Some(vec!["fine".into()]);
    assert!(Content::capture(&m, "en").transient());
}

#[test]
fn conditional_island_never_combines_different_cell_values_and_charge_flags() {
    let mut m = Monitor::default();
    m.devices = vec![Device {
        kind: "headset".into(),
        batteries: vec![
            Component {
                name: "Left".into(),
                percent: 85,
                charging: true,
                ..Default::default()
            },
            Component {
                name: "Right".into(),
                percent: 8,
                ..Default::default()
            },
        ],
        ..sample("multi", 8)
    }];
    m.settings.island.visibility = "charging".into();
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert!(c.rows[0].charging && c.rows[0].value == "85%" && c.rows[0].subtitle.contains("Left"));
    m.settings.island.visibility = "low".into();
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert!(!c.rows[0].charging && c.rows[0].value == "8%" && c.rows[0].subtitle.contains("Right"));
    m.devices[0].cached_at = Some(22);
    assert!(Content::capture(&m, "en").transient());
}

#[test]
fn selection_requires_a_current_visible_value_and_respects_the_local_filter() {
    let mut m = Monitor::default();
    m.devices = vec![
        Device {
            connected: false,
            charging: true,
            ..sample("offline", 0)
        },
        Device {
            cached_at: Some(5),
            sleep_hold_until: Some(60),
            charging: true,
            ..sample("held", 1)
        },
        Device {
            asleep: true,
            ..sample("sleep", 2)
        },
        Device {
            cached_property: true,
            low_signal: true,
            ..sample("old", 3)
        },
        sample("unknown", -1),
        sample("hidden", 0),
        sample("live", 71),
        sample("second", 25),
    ];
    m.settings.edit("hidden").hidden = true;
    m.settings.edit("live").alias = "Desk\nMouse".into();
    m.settings.island.focus = Some("held".into());
    let c = Content::capture(&m, "en");
    assert_eq!(c.len(), 7);
    assert_eq!(c.rows[c.featured.unwrap()].key, "second");
    assert_eq!(c.rows[0].name, "DeskMouse");
    assert_eq!(c.rows.last().unwrap().key, "offline");
    assert_eq!(c.rows.last().unwrap().value, "0%");
    assert!(c.rows.last().unwrap().subtitle.contains("Last known"));
    assert!(
        c.rows[2..]
            .iter()
            .all(|r| r.gauge.is_none() && !r.charging && r.severity == Severity::Normal)
    );
    m.settings.island.focus = Some("live".into());
    m.settings.island.show_offline = false;
    let c = Content::capture(&m, "en");
    assert_eq!(c.rows[c.featured.unwrap()].key, "live");
    assert_eq!(c.len(), 6);
    m.settings.island.focus = None;
    m.settings.island.devices = Some(vec!["old".into(), "offline".into(), "sleep".into()]);
    let c = Content::capture(&m, "en");
    assert!(c.featured.is_none());
    assert_eq!(c.len(), 2);
    m.settings.island.devices = Some(vec![]);
    let c = Content::capture(&m, "en");
    assert_eq!(c.len(), 0);
    assert!(c.featured.is_none());
}

#[test]
fn status_and_gauge_are_independent_on_native_surfaces() {
    let mut settings = Settings::default();
    let mut d = sample("multi", 100);
    d.level = "Full".into();
    for &(locale, _) in batteryhub::localize::builtin_languages() {
        settings.language = Some(locale.into());
        d.inferred_full = false;
        d.full = false;
        let bars = translate(locale, "满格", "Full bars");
        let charged = translate(locale, "已充满", "Fully charged");
        for (full, inferred, expected) in [
            (false, false, translate(locale, "已连接", "Connected")),
            (
                false,
                true,
                translate(locale, "可能已充满", "Likely fully charged"),
            ),
            (true, false, charged),
        ] {
            d.full = full;
            d.inferred_full = inferred;
            let row = Row::capture(&d, &settings, locale);
            assert_eq!(row.value, if full { charged } else { bars }, "{locale}");
            assert_eq!(row.subtitle, expected, "{locale}");
            assert_eq!(row.value, super::super::composition::reading(&d, &settings));
        }
    }
}

#[test]
fn parts_aliases_named_levels_and_low_warnings_are_not_synthetic_percentages() {
    let mut m = Monitor::default();
    m.devices = vec![
        Device {
            level: "Low".into(),
            ..sample("coarse", 18)
        },
        Device {
            kind: "headset".into(),
            charging: true,
            batteries: vec![
                Component {
                    name: "Left".into(),
                    percent: 63,
                    charging: true,
                    ..Default::default()
                },
                Component {
                    name: "Right".into(),
                    percent: 0,
                    online: false,
                    ..Default::default()
                },
                Component {
                    name: "Case".into(),
                    percent: 5,
                    status: "unknown".into(),
                    ..Default::default()
                },
            ],
            ..sample("buds", 63)
        },
    ];
    let c = Content::capture(&m, "zh-CN");
    let row = &c.rows[c.featured.unwrap()];
    assert_eq!(row.key, "coarse");
    assert_eq!(row.gauge, None);
    assert!(!row.value.contains("18"));
    let buds = &c.rows[1];
    assert!(buds.charging);
    assert!(buds.subtitle.contains("左耳 63%"));
    assert!(buds.subtitle.contains("右耳 离线"));
    assert!(buds.subtitle.contains("充电盒 未知"));
    assert!(!buds.subtitle.contains("0%"));
    m.devices[0].connected = false;
    m.devices[1].cached_at = Some(6);
    let c = Content::capture(&m, "en");
    assert!(c.featured.is_none());
    assert_eq!(c.rows[0].subtitle, "Last known");
    assert_eq!(c.rows[1].value, "Low");
    assert!(!c.rows[0].charging);
}

#[test]
fn every_edge_expands_in_bounds_and_all_rows_are_reachable_on_small_work_areas() {
    let mut m = Monitor::default();
    m.devices = (0..23).map(|i| sample(&format!("d{i}"), i)).collect();
    let mut c = Content::capture(&m, "en");
    for edge in ["top", "right", "bottom", "left"] {
        c.config.edge = edge.into();
        for (w, h, dpi) in [
            (224, 116, 96),
            (316, 208, 384),
            (1080, 1920, 120),
            (1680, 960, 144),
            (3840, 2112, 192),
            (7680, 4200, 768),
        ] {
            for (scale, offset) in [(80, 0), (100, 50), (150, 17), (175, 100)] {
                c.config.offset = offset;
                c.config.scale = scale;
                let g = Geometry::fit(&c.config, c.len(), dpi, w, h).unwrap();
                for i in 0..=20 {
                    let r = g.at(i as f32 / 20.);
                    assert!(
                        r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h,
                        "{r:?} {g:?}"
                    );
                    assert!(r.contains(g.compact.x, g.compact.y));
                    assert!(
                        r.contains(g.compact.x + g.compact.w - 1, g.compact.y + g.compact.h - 1)
                    );
                }
                for i in 0..c.len() {
                    let page = i / g.per_page;
                    let row = g.row(i % g.per_page);
                    assert!(row.y + row.h <= g.panel.h);
                    let (x, y) = row.center();
                    assert_eq!(
                        g.hit(&c, page, x, y),
                        Some(Hit::Device(c.rows[i].key.clone()))
                    );
                    for (next, hit) in [(false, Hit::Previous), (true, Hit::Next)] {
                        let (x, y) = g.nav(next).center();
                        let enabled = if next { page + 1 < g.pages } else { page > 0 };
                        assert_eq!(g.hit(&c, page, x, y), enabled.then_some(hit));
                    }
                }
            }
        }
    }
    assert!(Geometry::fit(&c.config, 1, 96, 0, 50).is_none());
}

#[test]
fn preview_and_native_match_across_dpi_themes_and_edges() {
    let m = Monitor::open(true);
    let mut c = Content::capture(&m, "en");
    for (appearance, dpi, edge) in [
        ("light", 96, "top"),
        ("dark", 144, "left"),
        ("theme", 120, "bottom"),
        ("theme", 192, "right"),
    ] {
        c.config.edge = edge.into();
        c.config.appearance = appearance.into();
        let g = Geometry::fit(&c.config, c.len(), dpi, 1920, 1040).unwrap();
        for expanded in [false, true] {
            let t = if expanded { 1. } else { 0. };
            let r = g.at(t);
            let frame = Artwork::prepare(&c, &g, expanded, 0, None, None).unwrap();
            let native = frame.pixels(&g, t).unwrap();
            assert_eq!(native.len(), (r.w * r.h * 4) as usize);
            assert_eq!(native[3], 0);
            let mut opaque = 0;
            for p in native.as_chunks::<4>().0 {
                assert!(p[..3].iter().all(|&v| v <= p[3]));
                opaque += usize::from(p[3] == 255);
            }
            assert!(opaque > native.len() / 8);
            assert_eq!(
                Artwork::preview(&c, &g, if expanded { "expanded" } else { "compact" }).unwrap(),
                super::super::dock::Badge::preview_pixels(r.w, r.h, &native)
            );
        }
    }
}
