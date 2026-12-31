//! Win32 display bounds and Explorer taskbar clients, in physical pixels.
//! Use geometry only. Never move, resize or subclass an Explorer window.
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICEW, EnumDisplayDevicesW,
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
        MONITORINFOEXW, MonitorFromWindow,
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
    // Third-party meters can resize every second. Their geometry is available
    // synchronously and must not trigger a fresh Explorer UIA scan.
    pub widgets: Vec<Bounds>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Screen {
    // A Windows output number can change when displays are reconnected.
    // Persist the monitor interface when there is one unambiguous target.
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub area: Bounds,
    pub work: Bounds,
    pub dpi: u32,
    pub host: Option<Host>,
}

impl Screen {
    pub fn matches(&self, monitor: &str) -> bool {
        // Legacy positions used the GDI output name, e.g. \\.\DISPLAY2.
        self.id.eq_ignore_ascii_case(monitor) || self.name.eq_ignore_ascii_case(monitor)
    }

    pub fn number(&self, index: usize) -> usize {
        self.name
            .strip_prefix(r"\\.\DISPLAY")
            .and_then(|n| n.parse().ok())
            .filter(|n| *n != 0)
            .unwrap_or(index + 1)
    }

    pub fn edge(&self) -> Option<&'static str> {
        let bar = self.host.as_ref()?.area;
        Some(if bar.w >= bar.h {
            if bar.y + bar.h / 2 < self.area.y + self.area.h / 2 {
                "top"
            } else {
                "bottom"
            }
        } else if bar.x + bar.w / 2 < self.area.x + self.area.w / 2 {
            "left"
        } else {
            "right"
        })
    }
}

fn interface_name(output: &[u16; 32]) -> Option<String> {
    if !output.contains(&0) {
        return None;
    }
    let mut id = None;
    for index in 0..32 {
        let mut monitor = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: output is a terminated GDI name from MONITORINFOEXW.
        // The system copies the interface name into a stack-owned buffer.
        if unsafe {
            EnumDisplayDevicesW(
                output.as_ptr(),
                index,
                &mut monitor,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
        } == 0
        {
            break;
        }
        if monitor.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 {
            continue;
        }
        let length = monitor.DeviceID.iter().position(|v| *v == 0)?;
        let path = String::from_utf16_lossy(&monitor.DeviceID[..length]);
        // Cloned outputs can address multiple panels. Avoid binding the
        // whole group to an arbitrary member or saving a truncated path.
        if id.is_some() || path.is_empty() || path.len() > 256 {
            return None;
        }
        id = Some(path);
    }
    id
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
        let name = String::from_utf16_lossy(&info.szDevice[..n]);
        dest.push((
            hm,
            Screen {
                id: interface_name(&info.szDevice).unwrap_or_else(|| name.clone()),
                name,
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

struct ControlScan<'a> {
    host: &'a mut Host,
    shell_pid: u32,
}

// Intersect in desktop physical pixels. A full-client container does not
// describe the space consumed by the widgets it contains.
fn occupied(bar: Bounds, r: Bounds) -> Option<Bounds> {
    let x = bar.x.max(r.x);
    let y = bar.y.max(r.y);
    let right = (bar.x + bar.w).min(r.x + r.w);
    let bottom = (bar.y + bar.h).min(r.y + r.h);
    if x >= right || y >= bottom {
        return None;
    }
    let clipped = Bounds {
        x,
        y,
        w: right - x,
        h: bottom - y,
    };
    (clipped != bar).then_some(clipped)
}

fn on_taskbar(hwnd: HWND, bar: HWND, shell: bool) -> bool {
    // GetParent can report the owner of an embedded WS_POPUP. Follow the
    // real parent tree. Explorer's nested XAML surfaces use UIA instead.
    // SAFETY: only compare handles. A vanished window yields a null handle.
    unsafe { GetAncestor(hwnd, GA_PARENT) == bar || (!shell && GetAncestor(hwnd, GA_ROOT) == bar) }
}

unsafe extern "system" fn control(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumChildWindows calls synchronously with exclusive access to
    // the scan. Query geometry only, never send messages to the other app.
    unsafe {
        let scan = &mut *(data as *mut ControlScan<'_>);
        let host = &mut scan.host;
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let shell = pid == scan.shell_pid;
        if !on_taskbar(hwnd, host.hwnd as HWND, shell) {
            return 1;
        }
        if shell {
            let mut name = [0u16; 128];
            let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
            if name[..n as usize]
                .iter()
                .copied()
                .eq("Windows.UI.Composition.DesktopWindowContentBridge".encode_utf16())
            {
                return 1;
            }
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) != 0
            && let Some(r) = occupied(host.area, Bounds::from(rect))
        {
            if shell {
                host.controls.push(r);
            } else {
                host.widgets.push(r);
            }
        }
    }
    1
}

pub(super) fn list(with_controls: bool) -> Vec<Screen> {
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
                    widgets: Vec::new(),
                };
                if with_controls {
                    let mut shell_pid = 0;
                    GetWindowThreadProcessId(h, &mut shell_pid);
                    let mut scan = ControlScan {
                        host: &mut host,
                        shell_pid,
                    };
                    EnumChildWindows(h, Some(control), (&raw mut scan) as LPARAM);
                    for regions in [&mut host.controls, &mut host.widgets] {
                        regions.sort_unstable_by_key(|b| (b.x, b.y, b.w, b.h));
                        regions.dedup();
                    }
                }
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
// Each successful host gets an entry, even when empty. An absent host could
// not be read and must not be confused with a taskbar that gained space.
pub(super) type ButtonAreas = Vec<(isize, Vec<Bounds>)>;

pub(super) fn buttons(hosts: &[isize]) -> ButtonAreas {
    use windows::Win32::{Foundation::HWND as Handle, System::Com::*, UI::Accessibility::*};
    unsafe fn read(hosts: &[isize]) -> windows::core::Result<ButtonAreas> {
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
                let Ok(count) = items.Length() else {
                    continue;
                };
                let Ok(rects) = (0..count.min(1024))
                    .map(|i| items.GetElement(i)?.CachedBoundingRectangle())
                    .collect::<windows::core::Result<Vec<_>>>()
                else {
                    continue;
                };
                let valid = rects
                    .into_iter()
                    .filter_map(|r| {
                        let w = r.right.checked_sub(r.left)?;
                        let h = r.bottom.checked_sub(r.top)?;
                        (w > 0 && h > 0).then_some(Bounds {
                            x: r.left,
                            y: r.top,
                            w,
                            h,
                        })
                    })
                    .collect();
                areas.push((host, valid));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_popup_keeps_its_owner_but_belongs_to_its_actual_host() {
        // SAFETY: create only hidden STATIC windows on this test thread.
        // No Explorer windows or external applications are changed.
        unsafe {
            let create = |style, owner| {
                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    std::ptr::null(),
                    style,
                    0,
                    0,
                    24,
                    24,
                    owner,
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                );
                assert!(!hwnd.is_null());
                hwnd
            };
            let bar = create(WS_POPUP, null_mut());
            let owner = create(WS_POPUP, null_mut());
            let wrapper = create(WS_CHILD, bar);
            let meter = create(WS_POPUP, owner);
            assert!(!on_taskbar(meter, bar, false));
            SetParent(meter, bar);
            assert_eq!(GetParent(meter), owner);
            assert!(on_taskbar(meter, bar, false));
            assert!(on_taskbar(meter, bar, true));
            assert!(!on_taskbar(meter, owner, false));
            SetParent(meter, wrapper);
            assert!(on_taskbar(meter, bar, false));
            assert!(!on_taskbar(meter, bar, true));
            DestroyWindow(meter);
            DestroyWindow(bar);
            DestroyWindow(owner);
        }
    }

    #[test]
    fn taskbar_occupancy_is_clipped_to_the_owning_client() {
        let bar = Bounds {
            x: -2560,
            y: -96,
            w: 2560,
            h: 96,
        };
        assert_eq!(occupied(bar, bar), None);
        assert_eq!(occupied(bar, Bounds { x: 0, ..bar }), None);
        assert_eq!(occupied(bar, Bounds { y: 0, ..bar }), None);
        assert_eq!(occupied(bar, Bounds { w: 0, ..bar }), None);
        assert_eq!(
            occupied(
                bar,
                Bounds {
                    x: -120,
                    y: -100,
                    w: 180,
                    h: 68
                }
            ),
            Some(Bounds {
                x: -120,
                y: -96,
                w: 120,
                h: 64
            })
        );
    }

    #[test]
    fn a_renumbered_monitor_matches_its_interface_and_current_legacy_name() {
        let mut display = Screen {
            id: r"\\?\DISPLAY#panel-a".into(),
            name: r"\\.\DISPLAY4".into(),
            primary: true,
            dpi: 144,
            area: Bounds {
                x: -1920,
                y: -120,
                w: 1920,
                h: 1080,
            },
            work: Bounds::default(),
            host: None,
        };
        assert!(display.matches(r"\\?\display#PANEL-A"));
        assert!(display.matches(r"\\.\DISPLAY4"));
        assert!(!display.matches(r"\\?\DISPLAY#panel-b"));
        assert_eq!(display.number(0), 4);
        assert_eq!(display.edge(), None);
        display.name = r"\\.\DISPLAY9".into();
        assert!(display.matches(r"\\?\DISPLAY#panel-a"));
        assert!(!display.matches(r"\\.\DISPLAY4"));
        assert_eq!(display.number(1), 9);
        for (edge, x, y, w, h) in [
            ("left", -1920, -120, 60, 1080),
            ("top", -1920, -120, 1920, 60),
            ("bottom", -1920, 900, 1920, 60),
            ("right", -60, -120, 60, 1080),
        ] {
            display.host = Some(Host {
                hwnd: 1,
                area: Bounds { x, y, w, h },
                controls: vec![],
                widgets: Vec::new(),
            });
            assert_eq!(display.edge(), Some(edge));
        }
    }

    #[test]
    #[ignore = "requires Explorer and an active Windows desktop"]
    fn read_taskbar_regions_without_opening_or_moving_any_windows() {
        let screens = list(true);
        let hosts: Vec<_> = screens
            .iter()
            .filter_map(|s| s.host.as_ref().map(|h| h.hwnd))
            .collect();
        assert!(!hosts.is_empty());
        let results = buttons(&hosts);
        for host in hosts {
            let regions = results
                .iter()
                .find(|(id, _)| *id == host)
                .expect("Explorer accessibility provider");
            eprintln!("Taskbar reports {} usable button regions", regions.1.len());
            assert!(regions.1.iter().all(|b| b.w > 0 && b.h > 0));
        }
    }

    #[test]
    #[ignore = "requires an active Windows desktop"]
    fn attached_output_metadata_matches_the_taskbar_placement_scan() {
        let visible = list(false);
        let native = list(true);
        assert!(visible.first().is_some_and(|s| s.primary));
        assert_eq!(visible.len(), native.len());
        for (index, screen) in visible.iter().enumerate() {
            eprintln!(
                "Display {} primary={} DPI={} x={} y={} {}x{} edge={:?} interface={}",
                screen.number(index),
                screen.primary,
                screen.dpi,
                screen.area.x,
                screen.area.y,
                screen.area.w,
                screen.area.h,
                screen.edge(),
                screen.id != screen.name
            );
            assert_eq!(screen.id, native[index].id);
            assert_eq!(screen.edge(), native[index].edge());
            assert!(screen.id.len() <= 256 && !screen.id.is_empty());
            assert_eq!(visible.iter().filter(|s| s.matches(&screen.id)).count(), 1);
            assert_eq!(
                visible.iter().filter(|s| s.matches(&screen.name)).count(),
                1
            );
        }
    }
}
