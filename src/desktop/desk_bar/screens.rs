//! Win32 display bounds and Explorer taskbar clients, in physical pixels.
//! Use geometry only. Never move, resize or subclass an Explorer window.
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
        MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::w;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Bounds {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Bounds {
    pub fn contains(self, point: POINT) -> bool {
        (self.x..self.x + self.w).contains(&point.x) && (self.y..self.y + self.h).contains(&point.y)
    }

    pub fn overlaps(self, b: Bounds) -> bool {
        self.x < b.x + b.w && self.x + self.w > b.x && self.y < b.y + b.h && self.y + self.h > b.y
    }
}

impl From<RECT> for Bounds {
    fn from(r: RECT) -> Self {
        Self {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Host {
    pub hwnd: isize,
    pub area: Bounds,
    pub controls: Vec<Bounds>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Screen {
    pub id: String,
    pub primary: bool,
    pub area: Bounds,
    pub work: Bounds,
    pub dpi: u32,
    pub host: Option<Host>,
}

unsafe extern "system" fn screen(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut dpi = 96;
    let mut y = 96;
    // SAFETY: EnumDisplayMonitors calls synchronously with the exclusive output vector.
    unsafe {
        if GetMonitorInfoW(hm, &mut info.monitorInfo) == 0 {
            return 1;
        }
        GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
        let dest = &mut *(data as *mut Vec<(HMONITOR, Screen)>);
        let n = info
            .szDevice
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.szDevice.len());
        dest.push((
            hm,
            Screen {
                id: String::from_utf16_lossy(&info.szDevice[..n]),
                primary: info.monitorInfo.dwFlags & 1 != 0,
                area: info.monitorInfo.rcMonitor.into(),
                work: info.monitorInfo.rcWork.into(),
                dpi: dpi.clamp(96, 768),
                host: None,
            },
        ));
    }
    1
}

unsafe extern "system" fn control(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumChildWindows is synchronous. Inspect only direct shell controls.
    unsafe {
        let host = &mut *(data as *mut Host);
        if GetParent(hwnd) as isize != host.hwnd || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut name = [0u16; 128];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == std::process::id()
            || String::from_utf16_lossy(&name[..n as usize])
                == "Windows.UI.Composition.DesktopWindowContentBridge"
        {
            return 1;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) != 0 {
            let r = Bounds::from(rect);
            if r.w > 0 && r.h > 0 && (r.w < host.area.w || r.h < host.area.h) {
                host.controls.push(r);
            }
        }
    }
    1
}

pub(super) fn list() -> Vec<Screen> {
    let mut screens: Vec<(HMONITOR, Screen)> = Vec::new();
    // SAFETY: use shell HWNDs as opaque values only. The callbacks finish before
    // their output vectors leave scope. A shell restart can invalidate any HWND.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(screen),
            (&raw mut screens) as LPARAM,
        );
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut h = null_mut();
            loop {
                h = FindWindowExW(null_mut(), h, class, std::ptr::null());
                if h.is_null() {
                    break;
                }
                let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                let Some((_, s)) = screens.iter_mut().find(|(hm, _)| *hm == monitor) else {
                    continue;
                };
                let mut rect = RECT::default();
                let mut p = POINT::default();
                if GetClientRect(h, &mut rect) == 0
                    || ClientToScreen(h, &mut p) == 0
                    || rect.right < 16
                    || rect.bottom < 16
                {
                    continue;
                }
                let mut host = Host {
                    hwnd: h as isize,
                    area: Bounds {
                        x: p.x,
                        y: p.y,
                        w: rect.right,
                        h: rect.bottom,
                    },
                    controls: Vec::new(),
                };
                EnumChildWindows(h, Some(control), (&raw mut host) as LPARAM);
                host.controls.sort_unstable_by_key(|b| (b.x, b.y, b.w, b.h));
                s.host = Some(host);
            }
        }
    }
    screens.sort_by_key(|(_, s)| (!s.primary, s.area.x, s.area.y));
    screens.into_iter().map(|(_, s)| s).collect()
}

// XAML taskbar buttons on Windows 11 share one full-width surface. Their
// native placeholder windows do not describe the real occupied area.
// Only fetch button rectangles, never application titles or contents.
pub(super) fn buttons(hosts: &[isize]) -> Vec<(isize, Bounds)> {
    use windows::Win32::{Foundation::HWND as Handle, System::Com::*, UI::Accessibility::*};
    unsafe fn read(hosts: &[isize]) -> windows::core::Result<Vec<(isize, Bounds)>> {
        let mut areas = vec![];
        // SAFETY: all COM objects are created, used and dropped on this MTA worker.
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let buttons = ui.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &UIA_ButtonControlTypeId.0.into(),
            )?;
            let cache = ui.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            for &host in hosts {
                let Ok(bar) = ui.ElementFromHandle(Handle(host as HWND)) else {
                    continue;
                };
                let Ok(items) = bar.FindAllBuildCache(TreeScope_Descendants, &buttons, &cache)
                else {
                    continue;
                };
                for i in 0..items.Length()?.min(1024) {
                    if let Ok(r) = items
                        .GetElement(i)
                        .and_then(|el| el.CachedBoundingRectangle())
                        && r.right > r.left
                        && r.bottom > r.top
                    {
                        areas.push((
                            host,
                            Bounds {
                                x: r.left,
                                y: r.top,
                                w: r.right - r.left,
                                h: r.bottom - r.top,
                            },
                        ));
                    }
                }
            }
        }
        Ok(areas)
    }
    // SAFETY: balance every successful CoInitializeEx after releasing the interfaces.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return vec![];
        }
        let areas = read(hosts).unwrap_or_default();
        CoUninitialize();
        areas
    }
}
