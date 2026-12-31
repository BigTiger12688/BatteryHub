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
fn identical_bluetooth_names_can_be_selected_and_focused_independently() {
    let mut m = Monitor::default();
    let a = "bt:{60000001-2222-3333-4444-555555555555}";
    let b = "bt:{60000002-2222-3333-4444-555555555555}";
    let keyboard = |k, pct| Device {
        name: "Wireless keyboard".into(),
        kind: "keyboard".into(),
        via: "Bluetooth".into(),
        connected: true,
        ..sample(k, pct)
    };
    m.devices = vec![keyboard(a, 21), keyboard(b, 84)];
    m.settings.island.focus = Some(b.into());
    for _ in 0..2 {
        m.settings.island.devices = Some(vec![a.into(), b.into()]);
        let c = Content::capture(&m, "en");
        assert_eq!(c.rows.len(), 2);
        assert_eq!(c.rows[c.featured.unwrap()].key, b);
        for (key, value) in [(a, 21), (b, 84)] {
            m.settings.island.devices = Some(vec![key.into()]);
            let c = Content::capture(&m, "en");
            assert_eq!(c.rows.len(), 1);
            assert_eq!(c.rows[0].key, key);
            assert_eq!(c.rows[0].gauge, Some(value));
        }
        m.devices.reverse();
    }
}

#[test]
fn skipped_poll_keeps_the_featured_gauge_and_order_without_confirming_a_link() {
    let mut m = Monitor::default();
    m.settings.island.focus = Some("keyboard".into());
    m.devices = vec![sample("keyboard", 71), sample("mouse", 42)];
    let before = Content::capture(&m, "en");
    let d = &mut m.devices[0];
    d.retained_display = Some(std::sync::Arc::new(d.clone()));
    d.poll_deferred = true;
    d.cached_at = Some(100);
    let mut skipped = Content::capture(&m, "en");
    assert_eq!(skipped.rows, before.rows);
    assert_eq!(skipped.featured, Some(0));
    assert!(before.same_compact(&skipped));
    assert!(!skipped.confirmed_link("keyboard"));
    assert!(skipped.changes_from(&before).is_empty());

    m.devices[0].retained_display = None;
    let stale = Content::capture(&m, "en");
    assert_eq!(stale.rows[stale.featured.unwrap()].key, "mouse");
    assert_eq!(stale.rows[1].gauge, None);
}

#[test]
fn retained_gauges_cannot_trigger_conditional_visibility_or_outrank_a_real_match() {
    for mode in ["low", "charging"] {
        let mut m = Monitor::default();
        m.settings.island.visibility = mode.into();
        m.settings.island.focus = Some("preferred".into());
        let mut preferred = sample("preferred", 4);
        preferred.charging = mode == "charging";
        m.devices = vec![preferred.clone(), sample("other", 72)];
        let before = Content::capture(&m, "en");
        assert!(!before.transient());
        let d = &mut m.devices[0];
        d.retained_display = Some(std::sync::Arc::new(preferred));
        d.poll_deferred = true;
        d.cached_at = Some(100);
        d.charging = false;
        let skipped = Content::capture(&m, "en");
        assert_eq!(skipped.rows, before.rows);
        assert!(skipped.transient());
        m.devices[1].percent = 7;
        m.devices[1].charging = mode == "charging";
        let next = Content::capture(&m, "en");
        assert!(!next.transient());
        assert_eq!(next.rows[next.featured.unwrap()].key, "other");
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
fn conditional_island_uses_an_available_part_without_inventing_a_parent_level() {
    let mut m = Monitor::default();
    m.settings.island.visibility = "low".into();
    m.devices = vec![Device {
        batteries: vec![
            Component {
                name: "A".into(),
                online: false,
                percent: 0,
                ..Default::default()
            },
            Component {
                name: "B".into(),
                percent: 12,
                ..Default::default()
            },
        ],
        ..sample("group", -1)
    }];
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert_eq!(c.rows[0].value, "12%");
    assert_eq!(m.devices[0].percent, -1);
    m.devices[0].batteries[1].charging = true;
    assert!(Content::capture(&m, "en").transient());
    m.settings.island.visibility = "charging".into();
    assert!(!Content::capture(&m, "en").transient());
    m.devices[0].poll_deferred = true;
    m.devices[0].percent = 12;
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
    // A named level's sorting weight may be less than a measured
    // percentage. Do not let a mild warning conceal an emergency.
    m.devices[0].batteries[1].percent = 4;
    m.devices[0].batteries.push(Component {
        name: "Case".into(),
        level: "Low".into(),
        percent: 1,
        ..Default::default()
    });
    let c = Content::capture(&m, "en");
    assert!(
        c.rows[0].severity == Severity::Emergency
            && c.rows[0].value == "4%"
            && c.rows[0].subtitle.contains("Right")
    );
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
                    assert!(g.panel.contains(r.x, r.y));
                    assert!(g.panel.contains(r.x + r.w - 1, r.y + r.h - 1));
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
fn status_alerts_fit_the_edge_without_moving_the_tab_or_the_panel() {
    let mut c = BatteryIsland::default();
    for edge in ["left", "right", "top", "bottom"] {
        c.edge = edge.into();
        for mode in ["always", "edge", "events", "low", "charging"] {
            c.visibility = mode.into();
            for shape in ["pill", "notch"] {
                c.shape = shape.into();
                for (w, h, dpi, scale) in [
                    (224, 116, 96, 80),
                    (1080, 1920, 120, 100),
                    (1800, 980, 144, 175),
                    (3840, 2160, 192, 125),
                ] {
                    c.scale = scale;
                    for offset in [0, 1, 17, 50, 95, 100] {
                        c.offset = offset;
                        let g = Geometry::fit(&c, 6, dpi, w, h).unwrap();
                        for (width, height) in [(195, 48), (235, 48), (286, 61)] {
                            let mut layout = g;
                            layout.peek = g.status_bounds(g.px(width), g.px(height), offset);
                            assert_eq!(layout.at(0.), g.compact);
                            assert_eq!(layout.at(1.), g.panel);
                            for frame in 0..=20 {
                                let r = layout.at(frame as f32 / 20.);
                                assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h);
                                assert!(r.contains(g.compact.x, g.compact.y));
                                assert!(r.contains(
                                    g.compact.x + g.compact.w - 1,
                                    g.compact.y + g.compact.h - 1
                                ));
                                let anchor = |p: Placement| match edge {
                                    "left" => p.x,
                                    "right" => p.x + p.w,
                                    "bottom" => p.y + p.h,
                                    _ => p.y,
                                };
                                assert_eq!(anchor(r), anchor(g.compact));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn status_alerts_size_to_content_and_return_to_unmodified_device_controls() {
    let mut m = Monitor::default();
    m.settings.island.visibility = "edge".into();
    m.settings.island.shape = "notch".into();
    m.settings.island.show_offline = false;
    m.devices = vec![sample("Desk", 84), sample("Other", 62)];
    let online = Content::capture(&m, "zh-CN");
    m.devices[0].connected = false;
    let mut offline = Content::capture(&m, "zh-CN");
    let mut pulse = offline.changes_from(&online).pop().unwrap();
    assert_eq!(pulse.status(), Some(events::Status::Disconnected));
    assert!(pulse.0.value.is_empty() && !pulse.0.live && pulse.0.gauge.is_none());
    assert!(!offline.has_key("Desk"));
    let g = Geometry::fit(&offline.config, offline.len(), 144, 1920, 1080).unwrap();
    let ordinary = Artwork::prepare(&offline, &g, true, 0, None, None).unwrap();
    for long in [false, true] {
        if long {
            pulse.0.name = "Wireless device with a very long localized name".repeat(3);
        }
        let alert = Artwork::prepare(&offline, &g, true, 0, None, Some(&pulse)).unwrap();
        let mid = alert.placement(&g, 0.5);
        assert!(mid.w <= g.peek.w);
        assert_eq!(mid.h, g.px(if long { 61 } else { 48 }));
        for t in [0., 0.24, 0.49, 0.5, 0.54, 0.79, 1.] {
            let frame = alert.placement(&g, t);
            let bytes = alert.pixels(&g, t).unwrap();
            assert_eq!(bytes.len(), (frame.w * frame.h * 4) as usize);
            if t == 0. || t == 1. {
                assert_eq!(bytes, ordinary.pixels(&g, t).unwrap());
            }
        }
    }
    let notice = Pulse::notice(&m.settings, "zh-CN", &m.devices[1], "Other", "电量不足");
    let live = Artwork::prepare(&offline, &g, true, 0, None, Some(&notice)).unwrap();
    assert_eq!(live.placement(&g, 0.5), g.peek);
    assert!(!notice.status_only());
}

#[test]
fn status_preview_matches_actual_alerts_without_simulating_state_changes() {
    let mut m = Monitor::default();
    m.settings.island.show_offline = false;
    m.devices = vec![sample("keyboard", 77)];
    let online = Content::capture(&m, "en");
    assert!(online.preview_status().is_none());
    m.devices[0].connected = false;
    let mut offline = Content::capture(&m, "en");
    let p = offline.changes_from(&online).pop().unwrap();
    assert_eq!(offline.preview_status().as_ref(), Some(&p));
    let g = Geometry::fit(&offline.config, 0, 120, 1920, 1080).unwrap();
    let art = Artwork::prepare(&offline, &g, true, 0, None, Some(&p)).unwrap();
    let frame = art.placement(&g, 0.5);
    assert_eq!(
        Artwork::preview(&offline, &g, "event").unwrap(),
        super::super::dock::Badge::preview_pixels(frame.w, frame.h, &art.pixels(&g, 0.5).unwrap())
    );
    m.settings.island.on_connect = false;
    assert!(Content::capture(&m, "en").preview_status().is_none());
}

#[test]
fn edge_tab_ignores_telemetry_but_events_and_panels_keep_it() {
    let mut m = Monitor::default();
    m.settings.island.visibility = "edge".into();
    m.settings.island.opacity = 81;
    m.devices = vec![sample("mouse", 3)];
    for (appearance, dark, light) in [
        ("dark", false, false),
        ("light", true, true),
        ("theme", false, true),
        ("theme", true, false),
    ] {
        m.settings.island.appearance = appearance.into();
        m.settings.dark = Some(dark);
        m.devices[0].percent = 3;
        let c = Content::capture(&m, "en");
        let g = Geometry::fit(&c.config, 1, 96, 1920, 1080).unwrap();
        let idle = c.web_frame(&g, "compact", 0, None, false);
        let color = if light { [255; 3] } else { [0; 3] };
        assert_eq!(idle["paper"], serde_json::json!(color));
        assert_eq!(idle["accent"], idle["paper"]);
        assert_eq!(idle["opacity"], 81);
        assert!(idle["hero"].is_null());
        assert_eq!(idle, c.web_frame(&g, "compact", 0, None, true));
        let event = c.web_frame(&g, "event", 0, None, false);
        let panel = c.web_frame(&g, "expanded", 0, None, false);
        assert_eq!(event["hero"]["gauge"], 3);
        assert_eq!(panel["rows"][0]["gauge"], 3);
        assert_eq!(panel["accent"], serde_json::json!(c.palette().accent));
        m.devices[0].percent = 92;
        let next = Content::capture(&m, "en");
        assert_eq!(idle, next.web_frame(&g, "compact", 0, None, false));
    }
}

#[test]
fn native_edge_tab_is_flush_and_monochrome_on_all_sides() {
    let mut m = Monitor::default();
    m.devices = vec![sample("mouse", 3)];
    let mut c = Content::capture(&m, "en");
    c.config.visibility = "edge".into();
    for shape in ["pill", "notch"] {
        for appearance in ["dark", "light"] {
            c.config.shape = shape.into();
            c.config.appearance = appearance.into();
            for edge in ["top", "bottom", "left", "right"] {
                c.config.edge = edge.into();
                for dpi in [96, 120, 144, 168, 192] {
                    let g = Geometry::fit(&c.config, 1, dpi, 1920, 1080).unwrap();
                    let art = Artwork::prepare(&c, &g, false, 0, None, None).unwrap();
                    let pixels = art.pixels(&g, 0.).unwrap();
                    let (w, h) = (g.compact.w, g.compact.h);
                    let (length, depth) = if g.vertical { (h, w) } else { (w, h) };
                    assert_eq!(length, g.px(if g.vertical { 64 } else { 78 }));
                    assert_eq!(depth, g.px(6));
                    let alpha = |u: i32, v: i32| {
                        let v = if g.reverse { depth - 1 - v } else { v };
                        let (x, y) = if g.vertical { (v, u) } else { (u, v) };
                        pixels[((y * w + x) * 4 + 3) as usize]
                    };
                    for u in [0, length - 1] {
                        assert_eq!(alpha(u, depth - 1), 0);
                    }
                    for u in [length / 10, length - 1 - length / 10] {
                        assert!(alpha(u, 0) > 220);
                        assert!(alpha(u, depth - 1) < 24);
                    }
                    assert_eq!(alpha(length / 2, depth - 1), 255);
                    for &[b, g, r, a] in pixels.as_chunks::<4>().0 {
                        let shade = if appearance == "light" { a } else { 0 };
                        assert_eq!([b, g, r], [shade; 3]);
                    }
                }
            }
        }
    }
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

#[test]
fn island_link_edges_survive_hidden_rows_and_intermediate_samples() {
    let mut m = Monitor::default();
    m.settings.island.show_offline = false;
    m.devices = vec![sample("a", 62)];
    let mut old = Content::capture(&m, "en");
    for (d, expected) in [
        (
            Device {
                cached_at: Some(1),
                no_response: true,
                ..sample("a", 62)
            },
            None,
        ),
        (
            Device {
                poll_deferred: true,
                asleep: true,
                ..sample("a", 62)
            },
            None,
        ),
        (
            Device {
                sleep_hold_until: Some(10),
                cached_at: Some(1),
                asleep: true,
                ..sample("a", 62)
            },
            None,
        ),
        (
            Device {
                cached_at: Some(1),
                asleep: true,
                ..sample("a", 62)
            },
            Some("Asleep"),
        ),
        (
            Device {
                asleep: true,
                ..sample("a", -1)
            },
            None,
        ),
        (
            Device {
                cached_at: Some(1),
                ..sample("a", 62)
            },
            None,
        ),
        (sample("a", 61), Some("Woke up")),
        (
            Device {
                connected: false,
                radio_silent: true,
                ..sample("a", -1)
            },
            Some("Waiting for device"),
        ),
        (
            Device {
                connected: false,
                replayed: true,
                poll_deferred: true,
                ..sample("a", 0)
            },
            Some("Disconnected"),
        ),
        (
            Device {
                connected: false,
                ..sample("a", 61)
            },
            None,
        ),
        (
            Device {
                pending_until: Some(20),
                ..sample("a", -1)
            },
            None,
        ),
        (sample("a", 60), Some("Connected")),
        (sample("a", 59), None),
    ] {
        m.devices[0] = d;
        let mut next = Content::capture(&m, "en");
        let changes = next.changes_from(&old);
        assert_eq!(
            changes.len(),
            usize::from(expected.is_some()),
            "{expected:?}"
        );
        if let Some(text) = expected {
            let p = &changes[0];
            assert_eq!(p.0.subtitle, text);
            assert_eq!(p.status_only(), !m.devices[0].live());
            if !m.devices[0].live() {
                assert!(p.0.value.is_empty() && p.0.gauge.is_none() && !p.0.charging);
            }
            assert_eq!(p.refreshed(&next).as_ref(), Some(p));
            assert!(p.refreshed(&old).is_none());
        }
        assert_eq!(next.len(), usize::from(m.devices[0].connected));
        old = next;
    }
}

#[test]
fn identical_names_keep_independent_link_events_across_reordering() {
    let mut m = Monitor::default();
    m.devices = vec![sample("a", 62), sample("b", 62)];
    for d in &mut m.devices {
        d.name = "Wireless mouse".into();
    }
    let online = Content::capture(&m, "en");
    m.devices[0].connected = false;
    m.devices[1].asleep = true;
    m.devices.reverse();
    let mut inactive = Content::capture(&m, "en");
    let changes = inactive.changes_from(&online);
    assert_eq!(changes.len(), 2);
    let gone = changes.iter().find(|p| p.0.key == "a").unwrap();
    let asleep = changes.iter().find(|p| p.0.key == "b").unwrap();
    assert_eq!(gone.0.name, asleep.0.name);
    assert_eq!(gone.0.subtitle, "Disconnected");
    assert_eq!(asleep.0.subtitle, "Asleep");
    assert!(!gone.same_source(asleep));

    m.devices[0].asleep = false;
    let mut awake = Content::capture(&m, "en");
    let changes = awake.changes_from(&inactive);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0.subtitle, "Woke up");
    assert!(changes[0].same_source(asleep));
    assert!(asleep.refreshed(&awake).is_none());
    assert_eq!(gone.refreshed(&awake).as_ref(), Some(gone));
}

#[test]
fn charging_replaces_a_link_event_only_when_charge_alerts_are_enabled() {
    for (asleep, label) in [(true, "Woke up"), (false, "Connected")] {
        for on_charge in [false, true] {
            let mut m = Monitor::default();
            m.settings.island.on_charge = on_charge;
            m.devices = vec![Device {
                connected: asleep,
                asleep,
                ..sample("a", -1)
            }];
            let inactive = Content::capture(&m, "en");
            m.devices[0] = sample("a", 62);
            let mut online = Content::capture(&m, "en");
            let changes = online.changes_from(&inactive);
            assert_eq!(changes.len(), 1);
            let link = &changes[0];
            assert_eq!(link.0.subtitle, label);

            m.devices[0].charging = true;
            m.devices[0].percent = 63;
            let mut charging = Content::capture(&m, "en");
            let changes = charging.changes_from(&online);
            if on_charge {
                assert!(link.refreshed(&charging).is_none());
                assert_eq!(changes.len(), 1);
                assert!(changes[0].same_source(link));
                assert_eq!(changes[0].0.subtitle, "Charging");
            } else {
                assert!(changes.is_empty());
                let current = link.refreshed(&charging).unwrap();
                assert!(current.same_source(link));
                assert_eq!(current.0.subtitle, label);
                assert_eq!(current.0.gauge, Some(63));
                assert!(current.0.charging);
                let stopped = current.refreshed(&online).unwrap();
                assert_eq!(stopped.0.subtitle, label);
                assert!(!stopped.0.charging);
                assert!(current.refreshed(&inactive).is_none());
            }
        }
    }
}

#[test]
fn island_charge_transitions_do_not_follow_percentage_or_guess_full() {
    let mut m = Monitor::default();
    m.devices = vec![sample("a", 78)];
    let mut old = Content::capture(&m, "en");
    for (charging, inferred_full, full, percent, expected) in [
        (true, false, false, 79, Some("Charging")),
        (true, false, false, 100, None),
        (false, false, false, 100, Some("Charging stopped")),
        (true, false, false, 96, Some("Charging")),
        (false, true, false, 100, Some("Likely fully charged")),
        (false, false, true, 100, Some("Fully charged")),
        (false, false, true, 100, None),
        (false, false, false, 99, None),
    ] {
        m.devices[0] = Device {
            charging,
            inferred_full,
            full,
            ..sample("a", percent)
        };
        let mut next = Content::capture(&m, "en");
        let changes = next.changes_from(&old);
        assert_eq!(changes.first().map(|p| p.0.subtitle.as_str()), expected);
        old = next;
    }
}

#[test]
fn island_events_use_component_identity_and_not_the_current_featured_cell() {
    let mut m = Monitor::default();
    m.settings.island.visibility = "charging".into();
    m.devices = vec![Device {
        batteries: vec![
            Component {
                name: "A".into(),
                online: true,
                percent: 40,
                ..Default::default()
            },
            Component {
                name: "B".into(),
                online: true,
                percent: 64,
                ..Default::default()
            },
        ],
        ..sample("pair", 40)
    }];
    let old = Content::capture(&m, "en");
    m.devices[0].batteries.reverse();
    m.devices[0].batteries[0].charging = true;
    m.devices[0].batteries[1].status = "sleeping".into();
    let mut next = Content::capture(&m, "en");
    let changes = next.changes_from(&old);
    assert_eq!(changes.len(), 2);
    assert!(changes[0].0.name.ends_with("A"));
    assert_eq!(changes[0].0.subtitle, "Asleep");
    assert_eq!(changes[0].status(), Some(events::Status::Sleeping));
    assert!(changes[1].0.name.ends_with("B"));
    assert_eq!(changes[1].0.value, "64%");
    assert_eq!(changes[1].0.subtitle, "Charging");
    assert!(!changes[1].status_only());
    m.devices[0].batteries[0].online = false;
    let mut offline = Content::capture(&m, "en");
    let changes = offline.changes_from(&next);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0.subtitle, "Disconnected");
    m.devices[0].connected = false;
    let mut parent = Content::capture(&m, "en");
    let changes = parent.changes_from(&offline);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0.name, "pair");
}

#[test]
fn island_respects_selection_and_independent_switches() {
    let mut m = Monitor::default();
    m.settings.island.on_sleep = false;
    m.settings.island.devices = Some(vec!["a".into(), "b".into()]);
    m.devices = vec![sample("a", 70), sample("b", 40), sample("excluded", 60)];
    m.settings.edit("b").levels = Some([0; 3]);
    let old = Content::capture(&m, "en");
    m.devices[0].asleep = true;
    m.devices[1].connected = false;
    m.devices[2].connected = false;
    let mut quiet = Content::capture(&m, "en");
    assert!(quiet.changes_from(&old).is_empty());
    m.devices[0].asleep = false;
    assert!(Content::capture(&m, "en").changes_from(&quiet).is_empty());
    m.devices[0].connected = false;
    let mut gone = Content::capture(&m, "en");
    assert_eq!(gone.changes_from(&quiet).len(), 1);
    m.settings.island.on_connect = false;
    let baseline = Content::capture(&m, "en");
    m.devices[0].connected = true;
    assert!(
        Content::capture(&m, "en")
            .changes_from(&baseline)
            .is_empty()
    );
}

#[test]
fn expanded_list_reserves_space_for_a_live_cell_after_three_absent_slots() {
    let mut d = sample("multi", -1);
    d.batteries = (1..=4)
        .map(|idx| Component {
            name: format!("Slot {idx}"),
            percent: 36,
            online: idx == 4,
            ..Default::default()
        })
        .collect();
    let row = Row::capture(&d, &Settings::default(), "en");
    assert!(row.subtitle.starts_with("Slot 4 36%"));
    assert!(row.subtitle.ends_with("+1"));
    assert!(row.value.is_empty() && row.gauge.is_none());
}

#[test]
fn partial_reports_keep_their_own_labels_after_a_cached_aggregate() {
    let mut m = Monitor::default();
    let key = "custom:buds";
    let report = |name: &str, n: i32, aggregate| Device {
        kind: "headset".into(),
        battery_summary: batteryhub::BatterySummary::Buds,
        batteries: vec![Component {
            name: name.into(),
            percent: n,
            ..Default::default()
        }],
        grace_sec: 120,
        ..sample(key, aggregate)
    };
    let feed = batteryhub::monitor::Feed::of(key);
    m.receive(feed, vec![report("Left", 72, 72)], 100);
    m.receive(feed, vec![report("Case", 7, -1)], 106);
    for &(locale, _) in batteryhub::localize::builtin_languages() {
        m.settings.island.visibility = "always".into();
        let shown = Content::capture(&m, locale);
        assert_eq!(shown.featured, None);
        let row = &shown.rows[0];
        assert!(row.value.is_empty() && row.gauge.is_none());
        assert!(row.parts && row.subtitle.contains("7%"), "{locale} {row:?}");
        assert!(
            row.subtitle
                .contains(component_name(locale, "headset", "Case"))
        );
        m.settings.island.visibility = "low".into();
        let c = Content::capture(&m, locale);
        assert!(!c.transient());
        assert_eq!(c.rows[c.featured.unwrap()].value, "7%");
    }
}

#[test]
fn component_transitions_continue_when_the_summary_excludes_the_only_reporting_cell() {
    let mut m = Monitor::default();
    m.devices = vec![Device {
        kind: "headset".into(),
        battery_summary: batteryhub::BatterySummary::Buds,
        batteries: vec![
            Component {
                name: "Left".into(),
                online: false,
                percent: -1,
                ..Default::default()
            },
            Component {
                name: "Case".into(),
                percent: 48,
                ..Default::default()
            },
        ],
        ..sample("headset", -1)
    }];
    let old = Content::capture(&m, "en");
    m.devices[0].batteries[1].charging = true;
    let mut charging = Content::capture(&m, "en");
    let changes = charging.changes_from(&old);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0.subtitle, "Charging");
    assert_eq!(changes[0].0.value, "48%");
    assert!(changes[0].0.name.contains("Case"));
    assert_eq!(m.devices[0].percent, -1);
    m.devices[0].cached_at = Some(55);
    m.devices[0].batteries[1].charging = false;
    let mut gap = Content::capture(&m, "en");
    assert!(gap.changes_from(&charging).is_empty());
    m.devices[0].cached_at = None;
    let mut stopped = Content::capture(&m, "en");
    assert_eq!(stopped.changes_from(&gap)[0].0.subtitle, "Charging stopped");
}

#[test]
fn mixed_cells_keep_only_confirmed_transitions_across_receiver_gaps() {
    let mut m = Monitor::default();
    let pair = Device {
        batteries: vec![
            Component {
                name: "A".into(),
                percent: 39,
                charging: true,
                ..Default::default()
            },
            Component {
                name: "B".into(),
                percent: 67,
                ..Default::default()
            },
        ],
        ..sample("pair", 39)
    };
    m.devices = vec![pair.clone()];
    let mut last = Content::capture(&m, "en");
    for gap in [
        Device {
            poll_deferred: true,
            ..pair.clone()
        },
        Device {
            inventory_incomplete: true,
            connected: false,
            ..sample("pair", -1)
        },
        Device {
            replayed: true,
            ..pair.clone()
        },
        Device {
            cached_at: Some(45),
            ..sample("pair", 39)
        },
    ] {
        m.devices[0] = gap;
        let mut next = Content::capture(&m, "en");
        assert!(next.changes_from(&last).is_empty());
        last = next;
    }
    m.devices[0] = pair.clone();
    m.devices[0].batteries.reverse();
    m.devices[0].batteries[0].status = "sleeping".into();
    m.devices[0].batteries[1].charging = false;
    m.devices[0].batteries[1].percent = 52;
    let mut live = Content::capture(&m, "en");
    let changes = live.changes_from(&last);
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].0.subtitle, "Charging stopped");
    assert_eq!(changes[0].0.gauge, Some(52));
    assert_eq!(changes[1].0.subtitle, "Asleep");
    assert!(changes[1].0.gauge.is_none());
    assert!(changes.iter().all(|p| p.refreshed(&last).is_none()));
    assert!(Content::capture(&m, "en").changes_from(&live).is_empty());
    m.devices[0].connected = false;
    let mut unplugged = Content::capture(&m, "en");
    assert_eq!(unplugged.changes_from(&live).len(), 1);
    m.devices[0] = pair;
    let resumed = Content::capture(&m, "en").changes_from(&unplugged);
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].0.name, "pair");
}

#[test]
fn component_visibility_requires_a_matching_cell_and_preserves_known_status() {
    let mut m = Monitor::default();
    m.devices = vec![Device {
        batteries: vec![
            Component {
                name: "A".into(),
                percent: 6,
                charging: true,
                ..Default::default()
            },
            Component {
                name: "B".into(),
                percent: 67,
                ..Default::default()
            },
            Component {
                name: "C".into(),
                percent: 0,
                online: false,
                status: "error".into(),
                ..Default::default()
            },
        ],
        ..sample("pair", 6)
    }];
    m.settings.island.visibility = "low".into();
    assert!(!m.low_reading(&m.devices[0]));
    let c = Content::capture(&m, "en");
    assert!(c.transient(), "only the charging cell is below threshold");
    assert!(c.rows[0].subtitle.contains("C Device error"));
    m.devices[0].batteries[2].status = "unknown".into();
    m.devices[0].batteries[0].full = true;
    m.devices[0].charging = true;
    m.settings.island.visibility = "charging".into();
    let c = Content::capture(&m, "en");
    assert!(
        c.transient(),
        "a full cell and idle cell cannot prove charging"
    );
    assert!(c.rows[0].subtitle.contains("C Unknown"));
    assert!(c.rows[0].live);
    m.devices[0].batteries[1].charging = true;
    let c = Content::capture(&m, "en");
    assert!(!c.transient());
    assert_eq!(c.rows[0].gauge, Some(67));
}

#[test]
fn disabling_full_notifications_drops_active_and_queued_full_pulses() {
    for inferred in [false, true] {
        let mut m = Monitor::default();
        m.settings.full = true;
        m.devices = vec![sample("a", 98)];
        let old = Content::capture(&m, "en");
        m.devices[0] = Device {
            full: !inferred,
            inferred_full: inferred,
            ..sample("a", 100)
        };
        let mut full = Content::capture(&m, "en");
        let changes = full.changes_from(&old);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].refreshed(&full).is_some());
        m.settings.full = false;
        let mut muted = Content::capture(&m, "en");
        assert!(muted.changes_from(&full).is_empty());
        assert!(changes[0].refreshed(&muted).is_none());
    }
}

#[test]
fn independent_charge_can_reveal_a_charging_island_without_a_fabricated_gauge() {
    for ttl in [0, 180] {
        let mut m = Monitor::default();
        m.settings.island.visibility = "charging".into();
        let state = |percent, charging| Device {
            charging,
            grace_sec: ttl,
            ..sample("link", percent)
        };
        m.accept(vec![state(47, false)], 100);
        let old = Content::capture(&m, "en");
        m.accept(vec![state(-1, true)], 105);
        for &(locale, _) in batteryhub::localize::builtin_languages() {
            let now = Content::capture(&m, locale);
            assert!(!now.transient(), "{locale}, ttl={ttl}");
            let charged = &now.rows[now.featured.unwrap()];
            assert!(charged.charging && charged.gauge.is_none());
            assert!(charged.value.is_empty());
            assert_eq!(charged.compact_value(), charged.subtitle);
            assert_eq!(charged.subtitle, translate(locale, "充电中", "Charging"));
            assert_eq!(charged.severity, Severity::Normal);
        }
        let mut now = Content::capture(&m, "en");
        let changes = now.changes_from(&old);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].0.value.is_empty() && changes[0].0.gauge.is_none());
        assert!(changes[0].0.charging);
        m.accept(vec![state(48, true)], 110);
        let mut measured = Content::capture(&m, "en");
        assert!(measured.changes_from(&now).is_empty());
        assert_eq!(measured.rows[0].value, "48%");
    }
}

#[test]
fn independent_charge_does_not_win_lowest_or_survive_a_deferral() {
    let mut m = Monitor::default();
    let signal = Device {
        charging: true,
        ..sample("charge", -1)
    };
    let power = sample("meter", 67);
    m.accept(vec![signal.clone(), power.clone()], 200);
    let current = Content::capture(&m, "en");
    assert_eq!(current.rows[current.featured.unwrap()].key, power.key);
    m.settings.island.visibility = "charging".into();
    let on = Content::capture(&m, "en");
    assert_eq!(on.rows[on.featured.unwrap()].key, signal.key);
    m.accept(
        vec![
            Device {
                replayed: true,
                poll_deferred: true,
                ..signal.clone()
            },
            power.clone(),
        ],
        202,
    );
    assert!(Content::capture(&m, "en").transient());
    for stale in [
        Device {
            cached_at: Some(45),
            percent: 50,
            ..signal.clone()
        },
        Device {
            replayed: true,
            ..signal.clone()
        },
        Device {
            cached_property: true,
            ..signal.clone()
        },
        Device {
            inventory_incomplete: true,
            ..signal.clone()
        },
        Device {
            full: true,
            ..signal.clone()
        },
        Device {
            inferred_full: true,
            ..signal.clone()
        },
        Device {
            no_response: true,
            ..signal.clone()
        },
        Device {
            radio_silent: true,
            ..signal.clone()
        },
        Device {
            connected: false,
            ..signal.clone()
        },
        Device {
            asleep: true,
            ..signal
        },
    ] {
        m.devices = vec![stale];
        assert!(Content::capture(&m, "en").transient());
    }
}

#[test]
fn island_charge_without_gauge_and_unconfirmed_samples() {
    let mut m = Monitor::default();
    m.devices = vec![sample("a", 48)];
    let old = Content::capture(&m, "en");
    m.devices[0] = Device {
        charging: true,
        ..sample("a", -1)
    };
    let mut next = Content::capture(&m, "en");
    let changes = next.changes_from(&old);
    assert_eq!(changes[0].0.subtitle, "Charging");
    assert!(changes[0].0.value.is_empty() && changes[0].0.gauge.is_none());
    m.devices[0] = Device {
        inventory_incomplete: true,
        connected: false,
        ..sample("a", -1)
    };
    let mut unknown = Content::capture(&m, "en");
    assert!(unknown.changes_from(&next).is_empty());
    m.devices[0] = Device {
        charging: true,
        ..sample("a", 55)
    };
    let mut resumed = Content::capture(&m, "en");
    assert!(resumed.changes_from(&unknown).is_empty());
    m.settings.full = false;
    m.devices[0] = Device {
        full: true,
        ..sample("a", 100)
    };
    assert!(Content::capture(&m, "en").changes_from(&resumed).is_empty());
}
