//! Exercise a real layered window without showing it on the user's desktop,
//! capturing any input, changing the active desktop or sending keystrokes.
use super::super::shortcuts::Hotkey;
use super::*;
use batteryhub::monitor::{GameOverlay, Monitor};
use std::{
    ptr::{null, null_mut},
    thread,
};
use windows_sys::Win32::{
    Foundation::RECT,
    System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
        DESKTOP_WRITEOBJECTS, SetThreadDesktop,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
    },
};

fn exercise() {
    // SAFETY: all windows, positions and hotkeys below are owned by this worker.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let before = GetForegroundWindow();
        super::quick::verify_quick_window();
        let mut m = Monitor::open(true);
        m.settings.island.enabled = true;
        m.devices = batteryhub::demo();
        let desktop = Bounds {
            x: 0,
            y: 0,
            w: 992,
            h: 704,
        };
        let monitor = Screen {
            id: "qa".into(),
            name: "private".into(),
            primary: true,
            area: desktop,
            work: desktop,
            dpi: 120,
            host: None,
        };
        // Exercise real layered windows with the last device hidden on
        // disconnect. Other display updates must not dismiss the pulse.
        {
            let mut events = Monitor::open(true);
            events.devices.truncate(2);
            for d in &mut events.devices {
                d.connected = true;
                d.asleep = false;
                d.percent = 65;
                d.batteries.clear();
            }
            events.settings.island.enabled = true;
            events.settings.island.show_offline = false;
            events.settings.island.visibility = "events".into();
            let rt = crate::desktop::desktop_runtime(events, false);
            let bar = super::super::Bar::default();
            let mut controller = Island::default();
            let now = Instant::now();
            controller.refresh(&rt, &bar, now);
            assert!(!controller.ui.pulsing());
            {
                let mut m = rt.guard();
                m.devices[0].asleep = true;
                m.devices[1].connected = false;
            }
            controller.refresh(&rt, &bar, now);
            assert!(controller.ui.pulsing());
            assert_eq!(controller.changes.len(), 1);
            controller.screen = Some(monitor.clone());
            assert!(controller.position());
            assert!(controller.paint(0.5));
            let first = controller.pulse.clone().unwrap();
            assert!(first.status_only());
            let geometry = controller.geometry.unwrap();
            let placement = controller.art.as_ref().unwrap().placement(&geometry, 0.5);
            assert!(placement.h < geometry.peek.h);
            let expected = absolute(monitor.work, placement);
            let mut bounds = RECT::default();
            assert_ne!(
                GetWindowRect(controller.surface.as_ref().unwrap().handle, &mut bounds),
                0
            );
            assert_eq!(
                (
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top
                ),
                (expected.x, expected.y, expected.w, expected.h)
            );
            controller.refresh(&rt, &bar, now + Duration::from_millis(100));
            assert_eq!(controller.changes.len(), 1);
            assert_eq!(controller.pulse.as_ref(), Some(&first));
            controller.advance(now + Duration::from_secs(5));
            assert!(controller.ui.pulsing() && controller.changes.is_empty());
            assert!(!controller.pulse.as_ref().unwrap().same_source(&first));
            assert!(controller.paint(0.5));
            {
                let mut m = rt.guard();
                m.devices[0].connected = false;
                m.devices[0].asleep = false;
            }
            controller.refresh(&rt, &bar, now + Duration::from_secs(6));
            assert_eq!(controller.view.as_ref().unwrap().len(), 0);
            assert!(controller.position());
            controller.advance(now + Duration::from_secs(10));
            assert!(controller.ui.pulsing());
            assert!(controller.paint(0.5));
            let last = controller.pulse.clone().unwrap();
            let previous = controller.surface.as_ref().unwrap().handle;
            controller.display_changed();
            assert_eq!(IsWindow(previous), 0);
            assert!(controller.ui.pulsing() && controller.surface.is_none());
            controller.screen = Some(Screen {
                dpi: 168,
                ..monitor.clone()
            });
            controller.refresh(&rt, &bar, now + Duration::from_secs(11));
            assert_eq!(controller.pulse.as_ref(), Some(&last));
            assert!(controller.position() && controller.paint(0.5));
            let hwnd = controller.surface.as_ref().unwrap().handle;
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(GetForegroundWindow(), before);
            for progress in [0.51, 0.68, 0.83, 1.] {
                assert!(controller.paint(progress));
                assert_eq!(GetForegroundWindow(), before);
            }
            assert_eq!(
                controller.surface.as_ref().unwrap().rect.w,
                controller.geometry.unwrap().panel.w
            );
            controller.close();
        }
        // Pass synthetic wheel messages straight to the controller on this
        // private desktop, never to the user's keyboard or active window.
        {
            let mut catalog = Monitor::default();
            catalog.settings.island.enabled = true;
            catalog.settings.island.interaction = "hover".into();
            let mut device = batteryhub::demo().remove(0);
            device.connected = true;
            device.asleep = false;
            for i in 0..16 {
                device.key = format!("test-device-{i}");
                catalog.devices.push(device.clone());
            }
            let mut island = Island {
                view: Some(Content::capture(&catalog, "en")),
                screen: Some(monitor.clone()),
                ..Default::default()
            };
            island.ui.set_open(Instant::now(), true, false);
            assert!(island.position() && island.paint(1.));
            assert_eq!(island.geometry.unwrap().pages, 4);
            let window = island.surface.as_ref().unwrap();
            let rect = window.rect;
            let hwnd = window.handle;
            let event = |delta: i16, x: i32| MSG {
                hwnd,
                message: WM_MOUSEWHEEL,
                wParam: (delta as u16 as usize) << 16,
                pt: POINT {
                    x,
                    y: rect.y + rect.h / 2,
                },
                ..Default::default()
            };
            let x = rect.x + rect.w / 2;
            assert!(island.handle(&event(-240, rect.x - 1)));
            for _ in 0..3 {
                assert!(island.handle(&event(-30, x)));
                island.apply_scroll();
                assert_eq!(island.page, 0);
            }
            for delta in [-30, -240, 120] {
                assert!(island.handle(&event(delta, x)));
            }
            island.apply_scroll();
            assert_eq!(island.page, 2);
            assert!(island.paint(1.));
            assert!(island.handle(&event(120, x)));
            island.foreground_changed();
            island.apply_scroll();
            assert_eq!(island.page, 2);
            assert_eq!(GetForegroundWindow(), before);
        }
        for (i, edge) in ["top", "bottom", "left", "right"].into_iter().enumerate() {
            for visibility in ["always", "edge", "events"] {
                let c = &mut m.settings.island;
                c.edge = edge.into();
                c.visibility = visibility.into();
                c.offset = [50, 0, 36, 100][i];
                c.edge_inset = 48;
                let through = visibility == "events";
                c.interaction = if through { "through" } else { "hover" }.into();
                c.shape = if i % 2 == 0 { "pill" } else { "notch" }.into();
                let mut controller = Island {
                    view: Some(Content::capture(&m, "en")),
                    screen: Some(monitor.clone()),
                    ..Default::default()
                };
                assert!(controller.position());
                let g = controller.geometry.unwrap();
                for t in [0., 0.16, 0.35, 0.5, 0.86, 1., 1., 0.61, 0.29, 0.] {
                    assert!(
                        controller.paint(t),
                        "{edge} {visibility} {t} {:?}",
                        std::io::Error::last_os_error()
                    );
                    if through && t == 0. {
                        assert!(controller.surface.is_none());
                        continue;
                    }
                    let win = controller.surface.as_ref().unwrap();
                    if t == 0.5 {
                        super::super::tests::expect_dpi_refresh(win.handle);
                    }
                    let expected = absolute(desktop, g.at(t));
                    let mut bounds = RECT::default();
                    assert_ne!(GetWindowRect(win.handle, &mut bounds), 0);
                    assert_eq!(
                        (
                            bounds.left,
                            bounds.top,
                            bounds.right - bounds.left,
                            bounds.bottom - bounds.top
                        ),
                        (expected.x, expected.y, expected.w, expected.h)
                    );
                    assert_ne!(IsWindowVisible(win.handle), 0);
                    let flags = GetWindowLongW(win.handle, GWL_EXSTYLE) as u32;
                    let required =
                        WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
                    assert_eq!(flags & required, required);
                    assert_eq!(flags & WS_EX_TRANSPARENT != 0, through);
                    assert_eq!(
                        SendMessageW(win.handle, WM_MOUSEACTIVATE, 0, 0),
                        MA_NOACTIVATE as isize
                    );
                    if through {
                        assert_eq!(
                            SendMessageW(win.handle, WM_NCHITTEST, 0, 0),
                            HTTRANSPARENT as isize
                        )
                    }
                    assert_eq!(GetForegroundWindow(), before)
                }
                let handle = controller.surface.as_ref().map(|s| s.handle);
                controller.display_changed();
                assert!(controller.surface.is_none() && controller.screen.is_none());
                if let Some(h) = handle {
                    // The old monitor must not have a stale, clickable
                    // surface while Windows is still enumerating outputs.
                    assert_eq!(IsWindow(h), 0);
                    controller.screen = Some(monitor.clone());
                    assert!(controller.position());
                    assert!(controller.paint(0.));
                    assert!(controller.surface.is_some());
                    assert_eq!(GetForegroundWindow(), before);
                    controller.close();
                }
            }
        }
        m.devices = batteryhub::demo();
        super::super::overlay::verify_game_window(&m, monitor);
        assert_eq!(GetForegroundWindow(), before);
        // The key deliberately conflicts with our own reservation, never
        // anyone else's. Test a retry and release, without synthesizing input.
        const TEST_ID: i32 = 0x44BB;
        assert_ne!(RegisterHotKey(null_mut(), TEST_ID, 7, 0x7A), 0);
        let cfg = GameOverlay {
            shortcut: Some("Ctrl+Alt+Shift+F11".into()),
            ..Default::default()
        };
        let mut hot = Hotkey::default();
        hot.update(Some(&cfg), false);
        assert!(hot.conflict());
        assert_ne!(UnregisterHotKey(null_mut(), TEST_ID), 0);
        hot.update(Some(&cfg), true);
        assert!(hot.bound());
        drop(hot);
        assert_ne!(RegisterHotKey(null_mut(), TEST_ID, 7, 0x7A), 0);
        assert_ne!(UnregisterHotKey(null_mut(), TEST_ID), 0);
    }
}

#[test]
#[ignore = "requires an interactive Windows session with permission to create a private desktop"]
fn island_window_and_shortcut_lifetimes() {
    let name: Vec<_> = format!("BatteryHubIslandTest-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    let access = DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
    // SAFETY: the desktop is private, no desktop switching rights requested.
    let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null()) };
    assert!(!desktop.is_null(), "{:?}", std::io::Error::last_os_error());
    let id = desktop as usize;
    let result = thread::spawn(move || {
        // SAFETY: desktop outlives the worker, which has no other UI.
        assert_ne!(unsafe { SetThreadDesktop(id as _) }, 0);
        exercise()
    })
    .join();
    // SAFETY: all the worker's HWNDs have now been released.
    assert_ne!(unsafe { CloseDesktop(desktop) }, 0);
    result.unwrap()
}
