//! A shortcut-owned overlay. RegisterHotKey delivers the start. Only while
//! held do we check for release, and the HWND is destroyed before the next
//! wait. It cannot activate itself or intercept game input.
use super::super::{Runtime, shortcuts::DesktopKeys};
use super::{Screen, Surface, absolute, screens, target};
use crate::shell_tray::{dock::Badge, island::QuickList};
use std::time::Instant;

pub(in crate::desktop::desk_bar) fn preview(view: &QuickList, dpi: u32) -> Option<Vec<u8>> {
    let dpi = dpi.clamp(96, 768);
    let displays = screens::list(false);
    let (width, height) = target(&displays, &view.config.monitor).map_or((1920, 1040), |s| {
        let scaled = |v: i32| (i64::from(v) * i64::from(dpi) / i64::from(s.dpi.max(1))) as i32;
        (scaled(s.work.w), scaled(s.work.h))
    });
    let (frame, bytes, _) = view.draw(dpi, width, height, 0)?;
    Some(Badge::preview_pixels(frame.w, frame.h, &bytes))
}

#[derive(Default)]
pub(in crate::desktop::desk_bar) struct QuickOverlay {
    started: Option<Instant>,
    view: Option<QuickList>,
    screen: Option<Screen>,
    surface: Option<Surface>,
    pages: usize,
    page: usize,
    dirty: bool,
}

impl QuickOverlay {
    pub fn display_changed(&mut self) {
        self.screen = None;
        // A mode switch can move the real HWND even if the same work area
        // comes back. Keep the current hold, but reapply its position.
        if let Some(surface) = &mut self.surface {
            surface.rect = Default::default();
        }
    }

    pub fn release(&mut self) {
        if self.started.is_some() {
            *self = Self::default();
        }
    }

    pub fn check_release(&mut self, keys: &DesktopKeys) {
        if self.started.is_some() && !keys.quick_down() {
            self.release()
        }
    }

    fn restore_layer(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        if let Some(surface) = &self.surface
            && let raised = super::super::LAST_RAISED.replace(std::ptr::null_mut())
            && !raised.is_null()
            && raised != surface.handle
        {
            // SAFETY: the held list belongs to this GUI thread. Do not move,
            // activate, rasterize, or change the input mode of the window.
            unsafe {
                SetWindowPos(
                    surface.handle,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }

    fn paint(&mut self, held: impl Fn() -> bool) -> bool {
        let (Some(view), Some(screen)) = (&self.view, &self.screen) else {
            return false;
        };
        let work = screen.work;
        let Some((frame, bytes, pages)) = view.draw(screen.dpi, work.w, work.h, self.page) else {
            return false;
        };
        self.pages = pages;
        // Release may have happened during monitor enumeration or rasterization.
        // Do not flash the list after a very short tap.
        if !held() {
            return false;
        }
        if self.surface.is_none() {
            self.surface = Surface::new(true)
        }
        self.surface
            .as_mut()
            .is_some_and(|s| s.present(absolute(work, frame), Some(&bytes), 100))
    }

    pub fn tick(&mut self, rt: &Runtime, keys: &DesktopKeys, notified: bool, pressed: bool) -> u32 {
        if pressed && self.started.is_none() {
            self.started = Some(Instant::now());
            self.dirty = true;
        }
        self.check_release(keys);
        let Some(started) = self.started else {
            return u32::MAX;
        };
        let mut redraw = self.surface.is_none();
        if self.dirty || notified {
            let Ok(m) = rt.monitor.try_lock() else {
                self.dirty = true;
                return 8;
            };
            let next = QuickList::capture(&m, &super::super::super::language(&m.settings));
            drop(m);
            self.dirty = false;
            if self.view.as_ref() != Some(&next) {
                if self
                    .view
                    .as_ref()
                    .is_none_or(|v| v.config.monitor != next.config.monitor)
                {
                    self.screen = None;
                }
                self.view = Some(next);
                redraw = true;
            }
        }
        if self.screen.is_none() {
            let monitors = screens::list(false);
            self.screen = self
                .view
                .as_ref()
                .and_then(|v| target(&monitors, &v.config.monitor))
                .cloned();
            redraw = true;
        }
        let page = ((started.elapsed().as_secs() / 5) as usize) % self.pages.max(1);
        if page != self.page {
            self.page = page;
            redraw = true;
        }
        if redraw && !self.paint(|| keys.quick_down()) {
            self.release();
            return u32::MAX;
        }
        self.restore_layer();
        8
    }
}

// Run only on the test's private desktop, never on the interactive desktop.
#[cfg(test)]
pub(super) fn verify_quick_window() {
    use super::Bounds;
    use batteryhub::monitor::Monitor;
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
    let mut m = Monitor::default();
    m.devices = batteryhub::demo();
    // SAFETY: no parameters, captures only a handle for a focus assertion.
    let before = unsafe { GetForegroundWindow() };
    for (dpi, x, y, w, h) in [
        (96, 0, 0, 1920, 1040),
        (120, -1536, -368, 1536, 824),
        (144, 1920, -720, 1080, 1860),
        (216, 0, -1440, 2560, 1440),
    ] {
        let work = Bounds { x, y, w, h };
        let screen = Screen {
            id: "qa".into(),
            name: "qa".into(),
            primary: true,
            area: work,
            work,
            dpi,
            host: None,
        };
        let mut ctrl = QuickOverlay {
            started: Some(Instant::now()),
            screen: Some(screen.clone()),
            ..Default::default()
        };
        let positions = [0, 50, 100]
            .into_iter()
            .flat_map(|x| [0, 50, 100].map(|y| (x, y)))
            .chain([(8, 93), (49, 1)]);
        for (x, y) in positions {
            m.settings.quick_view.x = x;
            m.settings.quick_view.y = y;
            ctrl.view = Some(QuickList::capture(&m, "en"));
            assert!(ctrl.paint(|| true));
            let s = ctrl.surface.as_ref().unwrap();
            let rect = s.rect;
            assert!(
                rect.x >= work.x
                    && rect.y >= work.y
                    && rect.x + rect.w <= work.x + work.w
                    && rect.y + rect.h <= work.y + work.h
            );
            if x == 50 {
                assert!((2 * (rect.x - work.x) + rect.w - work.w).abs() <= 1)
            }
            if y == 50 {
                assert!((2 * (rect.y - work.y) + rect.h - work.h).abs() <= 1)
            }
            // SAFETY: s is our own live layered window on this thread.
            unsafe {
                let mut bounds = RECT::default();
                assert_ne!(GetWindowRect(s.handle, &mut bounds), 0);
                assert_eq!(Bounds::from(bounds), rect);
                assert_eq!(
                    SendMessageW(s.handle, WM_NCHITTEST, 0, 0),
                    HTTRANSPARENT as isize
                );
                assert_eq!(
                    SendMessageW(s.handle, WM_MOUSEACTIVATE, 0, 0),
                    MA_NOACTIVATE as isize
                );
                assert_eq!(GetForegroundWindow(), before);
            }
        }
        let hwnd = ctrl.surface.as_ref().unwrap().handle;
        let expected = ctrl.surface.as_ref().unwrap().rect;
        assert_eq!(super::super::LAST_RAISED.get(), hwnd);
        ctrl.restore_layer();
        let mut island = Surface::new(false).unwrap();
        let pixels = vec![255; (expected.w * expected.h * 4) as usize];
        assert!(island.present(expected, Some(&pixels), 100));
        // SAFETY: both real windows are on the isolated test desktop.
        unsafe {
            assert_eq!(GetWindow(hwnd, GW_HWNDPREV), island.handle);
            ctrl.restore_layer();
            assert_eq!(GetWindow(island.handle, GW_HWNDPREV), hwnd);
            assert_eq!(GetForegroundWindow(), before);
            assert!(super::super::LAST_RAISED.get().is_null());
            assert!(island.present(expected, None, 100));
            assert!(super::super::LAST_RAISED.get().is_null());
        }
        drop(island);
        // SAFETY: only relocate this test's window on its isolated desktop.
        unsafe {
            assert_ne!(
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x + 5,
                    y + 5,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
                ),
                0
            );
        }
        ctrl.display_changed();
        assert!(ctrl.started.is_some() && ctrl.screen.is_none());
        ctrl.screen = Some(screen.clone());
        assert!(ctrl.paint(|| true));
        let mut actual = RECT::default();
        // SAFETY: query our own window after the display refresh.
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut actual) }, 0);
        assert_eq!(Bounds::from(actual), expected);
        assert_eq!(unsafe { GetForegroundWindow() }, before);
        ctrl.check_release(&DesktopKeys::default());
        assert!(ctrl.started.is_none() && ctrl.surface.is_none());
        // SAFETY: Windows validates a handle to a window we just dropped.
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        ctrl.view = Some(QuickList::capture(&m, "en"));
        ctrl.screen = Some(screen);
        assert!(!ctrl.paint(|| false));
        assert!(ctrl.surface.is_none());
    }
}
