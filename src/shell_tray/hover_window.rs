//! The popup is an unowned, non-activating tool window on the tray thread.
//! No monitor lock or thread-local borrow may span an action or menu loop.
use super::{AppHandle, HoverSnapshot, PANEL, hide, hover_title, wide};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{
            TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_DELTOOLW, TTM_SETMAXTIPWIDTH,
            TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
        },
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        WindowsAndMessaging::*,
    },
};
mod paint;
const REFRESH_FEEDBACK: usize = 0x4248;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Target {
    #[default]
    None,
    Move,
    Refresh,
    Pin,
    Device(usize),
    Settings,
    Open,
}

thread_local! {
    static WINDOW: Cell<HWND> = const {Cell::new(null_mut())};
    static APP: RefCell<Option<AppHandle>> = const {RefCell::new(None)};
    static SNAP: RefCell<HoverSnapshot> = RefCell::default();
    static HOT: Cell<Target> = const {Cell::new(Target::None)};
    static DOWN: Cell<Target> = const {Cell::new(Target::None)};
    static OFFSET: Cell<usize> = const {Cell::new(0)};
    static WHEEL: Cell<i32> = const {Cell::new(0)};
    static REFRESHING: Cell<bool> = const {Cell::new(false)};
    static TIP: Cell<HWND> = const {Cell::new(null_mut())};
    static LOGO: Cell<HICON> = const {Cell::new(null_mut())};
    static TOOLS: RefCell<Vec<Vec<u16>>> = const {RefCell::new(Vec::new())};
}

pub(super) fn handle() -> Option<HWND> {
    let h = WINDOW.get();
    (!h.is_null()).then_some(h)
}

pub(super) fn title(locale: &str) {
    if let Some(hwnd) = handle() {
        // SAFETY: strings are terminated and copied synchronously.
        unsafe {
            SetWindowTextW(hwnd, wide::<128>(&hover_title(locale)).as_ptr());
        }
    }
}

pub(super) fn create(app: &AppHandle, locale: &str) {
    if handle().is_some() {
        return;
    }
    // SAFETY: all handles here belong to the UI thread. Windows owns the
    // subclass and the tooltip child is destroyed with its owner.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = windows_sys::core::w!("BatteryHub.NativePreview");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            wide::<128>(&hover_title(locale)).as_ptr(),
            WS_POPUP,
            0,
            0,
            344,
            166,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            batteryhub::trace(&format!(
                "native tray preview failed: {}",
                std::io::Error::last_os_error()
            ));
            return;
        }
        WINDOW.set(hwnd);
        APP.set(Some(app.clone()));
        let png = include_bytes!("../../icons/128x128.png");
        LOGO.set(CreateIconFromResourceEx(
            png.as_ptr(),
            png.len() as u32,
            1,
            0x30000,
            0,
            0,
            LR_DEFAULTCOLOR,
        ));
        let tip = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            hwnd,
            null_mut(),
            instance,
            null(),
        );
        TIP.set(tip);
    }
}

#[derive(Clone, Copy)]
struct Layout {
    w: i32,
    h: i32,
    dpi: i32,
}
impl Layout {
    fn read(hwnd: HWND) -> Self {
        let mut r = RECT::default();
        // SAFETY: read only the actual client rect and DPI of the popup.
        unsafe {
            GetClientRect(hwnd, &mut r);
            Self {
                w: r.right,
                h: r.bottom,
                dpi: GetDpiForWindow(hwnd).clamp(48, 768) as i32,
            }
        }
    }
    fn px(self, x: i32) -> i32 {
        (x * self.dpi + 48) / 96
    }
    fn list_bottom(self) -> i32 {
        self.h - self.px(51)
    }
    fn y(self, i: usize) -> i32 {
        self.px(53 + 62 * i as i32)
    }
    fn capacity(self) -> usize {
        (1..=7)
            .rev()
            .find(|&i| self.y(i) <= self.list_bottom() + 1)
            .unwrap_or(1)
    }
    fn rect(self, area: Target) -> RECT {
        let px = |x| self.px(x);
        let (left, top, right, bottom) = match area {
            Target::Move => (0, 0, self.w - px(80), px(53)),
            Target::Refresh => (self.w - px(80), 0, self.w - px(44), px(53)),
            Target::Pin => (self.w - px(44), 0, self.w, px(53)),
            Target::Settings => (0, self.list_bottom(), self.w * 2 / 5, self.h),
            Target::Open => (self.w * 2 / 5, self.list_bottom(), self.w, self.h),
            Target::Device(i) => (0, self.y(i), self.w, self.y(i + 1).min(self.list_bottom())),
            Target::None => (0, 0, 0, 0),
        };
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    fn hit(self, p: POINT, len: usize) -> Target {
        [
            Target::Move,
            Target::Refresh,
            Target::Pin,
            Target::Settings,
            Target::Open,
        ]
        .into_iter()
        .chain((0..self.capacity().min(len)).map(Target::Device))
        .find(|&t| super::Bounds::from(self.rect(t)).contains(p))
        .unwrap_or_default()
    }
    fn rounded(self, hwnd: HWND) {
        // SAFETY: SetWindowRgn takes ownership only on success.
        unsafe {
            let d = self.px(30);
            let region = CreateRoundRectRgn(0, 0, self.w + 1, self.h + 1, d, d);
            if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
                DeleteObject(region);
            }
        }
    }
}

fn tips(hwnd: HWND, layout: Layout) {
    let tip = TIP.get();
    if tip.is_null() {
        return;
    }
    let entries = SNAP.with_borrow(|s| {
        let mut entries = vec![
            (Target::Refresh, s.t("刷新", "Refresh").to_owned()),
            (
                Target::Pin,
                super::menu_labels(&s.locale, s.pinned)[3].to_owned(),
            ),
            (Target::Settings, s.t("设置", "Settings").to_owned()),
            (Target::Open, s.t("打开主界面", "Open dashboard").to_owned()),
        ];
        entries.extend(
            s.rows
                .iter()
                .skip(OFFSET.get())
                .take(layout.capacity())
                .enumerate()
                .map(|(i, row)| (Target::Device(i), row.tooltip.clone())),
        );
        entries
    });
    // SAFETY: tooltip strings stay allocated until their corresponding tools
    // are removed. All messages are synchronous and use this window's HWND.
    unsafe {
        let mut tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            hwnd,
            uFlags: TTF_SUBCLASS,
            ..Default::default()
        };
        let mut strings = TOOLS.take();
        for i in 0..strings.len() {
            tool.uId = i + 1;
            SendMessageW(tip, TTM_DELTOOLW, 0, (&tool as *const _) as isize);
        }
        strings.clear();
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, layout.px(370) as isize);
        for (area, text) in entries {
            let mut buffer: Vec<_> = text.encode_utf16().chain([0]).collect();
            tool.uId = strings.len() + 1;
            tool.rect = layout.rect(area);
            tool.lpszText = buffer.as_mut_ptr();
            SendMessageW(tip, TTM_ADDTOOLW, 0, (&tool as *const _) as isize);
            strings.push(buffer);
        }
        TOOLS.set(strings);
    }
}

fn redraw(hwnd: HWND) {
    // SAFETY: redraw is queued for this popup only, with no background erase.
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
}

pub(super) fn refresh(hwnd: HWND) {
    if handle() != Some(hwnd) {
        return;
    }
    let Some(app) = APP.with_borrow(Clone::clone) else {
        return;
    };
    let current = crate::desktop::hover_snapshot(&app);
    if SNAP.with_borrow(|s| s == &current) {
        return;
    }
    let layout = Layout::read(hwnd);
    OFFSET.set(
        OFFSET
            .get()
            .min(current.rows.len().saturating_sub(layout.capacity())),
    );
    SNAP.set(current);
    DOWN.set(Target::None);
    tips(hwnd, layout);
    redraw(hwnd);
}

pub(super) fn hidden(hwnd: HWND) {
    if handle() != Some(hwnd) {
        return;
    }
    SNAP.take();
    if REFRESHING.replace(false) {
        // SAFETY: only our brief button feedback timer is cancelled.
        unsafe {
            KillTimer(hwnd, REFRESH_FEEDBACK);
        }
    }
    HOT.set(Target::None);
    DOWN.set(Target::None);
    WHEEL.set(0);
    OFFSET.set(0);
}

fn at(layout: Layout, l: LPARAM) -> Target {
    let p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    let available = SNAP.with_borrow(|s| s.rows.len().saturating_sub(OFFSET.get()));
    layout.hit(p, available)
}

fn activate(hwnd: HWND, target: Target) {
    let action = match target {
        Target::Refresh => "refresh".to_owned(),
        Target::Pin => "pin".to_owned(),
        Target::Open => "open".to_owned(),
        Target::Settings => "settings".to_owned(),
        Target::Device(i) => {
            let Some(key) =
                SNAP.with_borrow(|s| s.rows.get(OFFSET.get() + i).map(|r| r.key.clone()))
            else {
                return;
            };
            format!("device:{key}")
        }
        _ => return,
    };
    if !PANEL.get().pinned && !matches!(target, Target::Refresh | Target::Pin) {
        hide(hwnd);
    }
    // The manual refresh is queued before the worker starts polling. Show
    // immediate feedback even if the device list ultimately stays identical.
    if target == Target::Refresh {
        // SAFETY: a private window timer, distinct from the pointer timer.
        if unsafe { SetTimer(hwnd, REFRESH_FEEDBACK, 520, None) } != 0 {
            REFRESHING.set(true);
            redraw(hwnd);
        }
    }
    if let Some(app) = APP.with_borrow(Clone::clone) {
        // Do not create a WebView or write a setting inside the window procedure.
        tauri::async_runtime::spawn_blocking(move || crate::desktop::tray_action(&app, &action));
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: this callback runs on the popup's creating thread. Never hold
    // Rust borrows across actions which can dispatch nested Windows messages.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                if !dc.is_null() {
                    paint::render(hwnd, dc);
                }
                EndPaint(hwnd, &ps);
            }
            WM_PRINTCLIENT => paint::render(hwnd, w as HDC),
            WM_SIZE => {
                let layout = Layout::read(hwnd);
                layout.rounded(hwnd);
                if handle() == Some(hwnd) {
                    let max = SNAP.with_borrow(|s| s.rows.len().saturating_sub(layout.capacity()));
                    OFFSET.set(OFFSET.get().min(max));
                    tips(hwnd, layout);
                }
                redraw(hwnd);
            }
            WM_DPICHANGED => {
                // Keep the logical panel size on a drag across displays.
                if IsWindowVisible(hwnd) != 0 {
                    super::present(hwnd, PANEL.get(), true);
                }
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => redraw(hwnd),
            WM_TIMER if w == REFRESH_FEEDBACK => {
                KillTimer(hwnd, REFRESH_FEEDBACK);
                REFRESHING.set(false);
                redraw(hwnd);
            }
            WM_MOUSEMOVE => {
                let target = at(Layout::read(hwnd), l);
                if HOT.replace(target) != target {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    TrackMouseEvent(&mut track);
                    redraw(hwnd);
                }
                SetCursor(LoadCursorW(
                    null_mut(),
                    if matches!(target, Target::None | Target::Move) {
                        IDC_ARROW
                    } else {
                        IDC_HAND
                    },
                ));
            }
            WM_MOUSELEAVE => {
                HOT.set(Target::None);
                redraw(hwnd);
            }
            WM_LBUTTONDOWN => {
                let target = at(Layout::read(hwnd), l);
                if target == Target::Move {
                    let mut p = POINT::default();
                    GetCursorPos(&mut p);
                    SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        HTCAPTION as usize,
                        (p.x as u16 as isize) | ((p.y as u16 as isize) << 16),
                    );
                } else {
                    SetCapture(hwnd);
                    DOWN.set(target);
                }
            }
            WM_LBUTTONUP => {
                let down = DOWN.replace(Target::None);
                ReleaseCapture();
                if down == at(Layout::read(hwnd), l) {
                    activate(hwnd, down);
                }
            }
            WM_CAPTURECHANGED => DOWN.set(Target::None),
            WM_MOUSEWHEEL => {
                let layout = Layout::read(hwnd);
                let max = SNAP.with_borrow(|s| s.rows.len().saturating_sub(layout.capacity()));
                let delta = WHEEL.get() + ((w >> 16) as i16 as i32);
                WHEEL.set(delta % 120);
                let next = OFFSET
                    .get()
                    .saturating_add_signed(-(delta / 120) as isize)
                    .min(max);
                if OFFSET.replace(next) != next {
                    DOWN.set(Target::None);
                    tips(hwnd, layout);
                    redraw(hwnd);
                }
            }
            WM_CLOSE => {
                if PANEL.get().pinned {
                    activate(hwnd, Target::Pin);
                }
                hide(hwnd);
            }
            WM_NCDESTROY => {
                let icon = LOGO.replace(null_mut());
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                WINDOW.set(null_mut());
                APP.take();
                TIP.set(null_mut());
                TOOLS.take();
                SNAP.take();
                return DefWindowProcW(hwnd, msg, w, l);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scaling_preserves_click_targets_and_reserves_footer() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let mut l = Layout { dpi, w: 0, h: 0 };
            l.w = l.px(344);
            l.h = l.px(104 + 62 * 7);
            assert_eq!(l.capacity(), 7);
            for t in [
                Target::Pin,
                Target::Refresh,
                Target::Settings,
                Target::Open,
                Target::Move,
                Target::Device(0),
                Target::Device(6),
            ] {
                let p = super::super::Bounds::from(l.rect(t)).center();
                assert_eq!(l.hit(p, 7), t);
                if matches!(t, Target::Device(_)) {
                    assert_eq!(l.hit(p, 0), Target::None);
                }
            }
        }
    }
}
