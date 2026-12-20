use super::*;
use draw::*;
use windows_sys::Win32::UI::Shell::*;

fn copy(dst: &mut [u16], s: &str) {
    let mut n = 0;
    for ch in s.chars() {
        if n + ch.len_utf16() >= dst.len() {
            break;
        }
        n += ch.encode_utf16(&mut dst[n..]).len();
    }
    dst[n] = 0
}
fn icon_data(hwnd: HWND, i: usize) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: i as u32 + 1,
        ..Default::default()
    }
}

fn taskbar() -> HWND {
    unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()) }
}
fn media_width(app: &App) -> i32 {
    if app.settings().media && app.audio.title.is_some() {
        260
    } else {
        0
    }
}
fn slot(style: u8) -> i32 {
    match style {
        1 => 50,
        2 => 40,
        3 => 50,
        _ => 84,
    }
}
impl App {
    pub(super) fn remove_icons(&mut self) {
        for i in 0..self.icons.len() {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(self.window, i));
            }
        }
        self.icons.clear()
    }
    pub(super) fn tray(&mut self) {
        let keys: Vec<_> = self.monitor.visible().map(|d| d.key.clone()).collect();
        let keys = if keys.is_empty() {
            vec![String::new()]
        } else {
            keys
        };
        let reset = keys != self.icons;
        if reset {
            self.remove_icons()
        }
        let palette = Palette::new(self.dark);
        for (i, k) in keys.iter().enumerate() {
            let d = self.monitor.devices.iter().find(|d| &d.key == k);
            let mut data = icon_data(self.window, i);
            data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
            data.uCallbackMessage = TRAY;
            if let Some(d) = d {
                let text = if self.settings().style == 5 {
                    format!("\u{e000}{}", symbol(d))
                } else if !d.connected {
                    "×".into()
                } else if d.percent < 0 {
                    "?".into()
                } else {
                    d.percent.to_string()
                };
                data.hIcon = icon(&text, palette.charge(d, self.settings().brand));
                let tip = format!(
                    "{} · {}\n{}  {}  {}",
                    self.settings().name(d),
                    d.display_level(),
                    d.via,
                    d.detail,
                    if d.asleep {
                        self.t("上次读数", "Last known")
                    } else {
                        ""
                    }
                );
                copy(&mut data.szTip, tip.trim());
            } else {
                data.hIcon = icon("ϟ", BLUE);
                copy(
                    &mut data.szTip,
                    self.t("BatteryHub · 打开设备概览", "BatteryHub · Open dashboard"),
                );
            }
            unsafe {
                if reset || Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                    Shell_NotifyIconW(NIM_ADD, &data);
                }
                DestroyIcon(data.hIcon);
            }
        }
        self.icons = keys;
    }
    pub(super) fn notify(&self, title: &str, body: &str) {
        let mut data = icon_data(self.window, 0);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        copy(&mut data.szInfoTitle, title);
        copy(&mut data.szInfo, body);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
    pub(super) fn position(&mut self) {
        if self.dragging.is_some() {
            return;
        }
        let bars = placement::bars();
        let copies = if self.settings().all_monitors && !self.settings().floating {
            &bars[1..]
        } else {
            &[]
        };
        self.mirrors.retain(|&(bar, hwnd)| {
            if copies.contains(&bar) {
                true
            } else {
                unsafe {
                    DestroyWindow(hwnd);
                }
                false
            }
        });
        for &bar in copies {
            if !self.mirrors.iter().any(|&(old, _)| old == bar) {
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                        wide(STRIP_CLASS).as_ptr(),
                        wide("BatteryHub").as_ptr(),
                        WS_POPUP,
                        0,
                        0,
                        1,
                        1,
                        null_mut(),
                        null_mut(),
                        GetModuleHandleW(null()),
                        null(),
                    )
                };
                if !hwnd.is_null() {
                    self.mirrors.push((bar, hwnd));
                }
            }
        }
        self.place(bars[0], self.strip);
        for &(bar, hwnd) in &self.mirrors {
            self.place(bar, hwnd)
        }
        self.keep_visible()
    }
    fn place(&self, task: HWND, strip: HWND) {
        let s = self.settings();
        let n = self.monitor.visible().count().min(8) as i32;
        let width = if s.strip { n * slot(s.style) } else { 0 } + media_width(self);
        unsafe {
            if width == 0 {
                ShowWindow(strip, SW_HIDE);
                return;
            }
            let bar = rect(task);
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(task, MONITOR_DEFAULTTOPRIMARY),
                &mut monitor,
            );
            let work = monitor.rcWork;
            let sc = if s.floating { dpi(strip) } else { dpi(task) };
            let w = px(width + 12, sc);
            let h = px(40, sc);
            let mut x = work.right - w - px(12, sc);
            let mut y = work.bottom - h - px(12, sc);
            if s.floating {
                if let Some((cx, cy)) = s.position {
                    let r = RECT {
                        left: cx,
                        top: cy,
                        right: cx.saturating_add(w),
                        bottom: cy.saturating_add(h),
                    };
                    if !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() {
                        x = cx;
                        y = cy
                    }
                }
            } else if !task.is_null()
                && bar.right - bar.left > bar.bottom - bar.top
                && bar.bottom - bar.top >= h
            {
                let notify =
                    FindWindowExW(task, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
                let limit = if notify.is_null() {
                    bar.right - px(140, sc)
                } else {
                    rect(notify).left
                };
                if let Some(start) = self.placement.spot(
                    task,
                    bar.left + px(12, sc),
                    limit - px(8, sc),
                    w,
                    px(6, sc),
                ) {
                    x = start;
                    y = bar.top + (bar.bottom - bar.top - h) / 2;
                }
            }
            SetWindowPos(
                strip,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(strip, null(), 0);
        }
    }
    pub(super) fn keep_visible(&self) {
        if self.settings().floating {
            return;
        }
        self.visibility(taskbar(), self.strip);
        for &(bar, hwnd) in &self.mirrors {
            self.visibility(bar, hwnd)
        }
    }
    fn visibility(&self, bar: HWND, strip: HWND) {
        unsafe {
            let hwnd = GetForegroundWindow();
            let r = rect(bar);
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(strip, MONITOR_DEFAULTTOPRIMARY),
                &mut monitor,
            ) == 0
            {
                return;
            }
            let screen = monitor.rcMonitor;
            let f = rect(hwnd);
            let hide = !hwnd.is_null()
                && hwnd != bar
                && hwnd != GetShellWindow()
                && f.left <= screen.left
                && f.top <= screen.top
                && f.right >= screen.right
                && f.bottom >= screen.bottom;
            let off = !bar.is_null() && (r.top >= screen.bottom - 3 || r.bottom <= screen.top + 3);
            if hide || off {
                if IsWindowVisible(strip) != 0 {
                    ShowWindow(strip, SW_HIDE);
                }
            } else if self.settings().strip && self.monitor.visible().next().is_some()
                || media_width(self) > 0
            {
                if IsWindowVisible(strip) == 0 {
                    ShowWindow(strip, SW_SHOWNOACTIVATE);
                }
                if hwnd == bar {
                    SetWindowPos(
                        strip,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    );
                }
            }
        }
    }
    pub(super) fn strip_content(&self, cv: &mut Canvas, w: i32, h: i32) {
        let p = cv.palette;
        cv.fill(0, 0, w, h, p.panel);
        let mut x = 6;
        if media_width(self) > 0 {
            cv.text(
                [x + 6, 0, 150, h],
                self.audio.title.as_deref().unwrap_or(""),
                13,
                true,
                p.ink,
                LEFT,
            );
            for (i, (cmd, g)) in [
                ("previous", "\u{e892}"),
                ("toggle", "\u{e768}"),
                ("next", "\u{e893}"),
            ]
            .iter()
            .enumerate()
            {
                let a = [x + 156 + i as i32 * 32, 0, 32, h];
                cv.glyph(a, g, 15, p.ink);
                cv.hit(a, Action::Media(cmd));
            }
            x += 260;
        }
        if !self.settings().strip {
            return;
        }
        let style = self.settings().style;
        let width = slot(style);
        for (i, d) in self
            .monitor
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| self.settings().visible(d))
            .take(8)
        {
            let c = p.charge(d, self.settings().brand);
            cv.hit([x, 0, width, h], Action::Select(i));
            let value = if !d.connected {
                "×".to_owned()
            } else if d.percent < 0 {
                "—".into()
            } else {
                format!("{}%", d.percent)
            };
            let icon = if d.charging { "\u{e945}" } else { symbol(d) };
            match style {
                1 | 2 => {
                    cv.glyph(
                        [x, 0, width, if style == 1 { 21 } else { 32 }],
                        icon,
                        if style == 1 { 15 } else { 19 },
                        c,
                    );
                    if style == 1 {
                        cv.text([x, 18, width, 18], &value, 12, true, p.ink, CENTER)
                    }
                }
                3 => {
                    cv.ring(x + 8, 3, 34, d.percent, c);
                    cv.glyph([x, 0, width, h], icon, 15, c);
                }
                _ => {
                    cv.glyph([x, 0, 30, h - 2], icon, 18, c);
                    cv.text(
                        [x + 28, 0, width - 32, h - 2],
                        &value,
                        15,
                        true,
                        if d.asleep || d.percent <= 20 {
                            c
                        } else {
                            p.ink
                        },
                        CENTER,
                    );
                }
            }
            if style != 3 {
                cv.round(x + 6, h - 5, width - 12, 3, 2, p.border);
                cv.round(x + 6, h - 5, (width - 12) * d.percent.max(0) / 100, 3, 2, c);
            }
            x += width;
        }
    }
}
