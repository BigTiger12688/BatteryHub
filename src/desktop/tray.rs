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

fn media_width(app: &App) -> i32 {
    if app.settings().media && !app.settings().media_float && app.audio.title.is_some() {
        296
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
    pub(super) fn extra_tip(&self, d: &Device) -> String {
        let summary = self.monitor.history.summary(d, self.monitor.updated, 7);
        let mut extra = String::new();
        for part in &d.batteries {
            if part.percent >= 0 {
                extra.push_str(&format!("  {} {}%", part.name, part.percent));
            }
        }
        if let Some(m) = summary.minutes_to_full {
            extra.push_str(&format!("\n{} {m} min", self.t("充满还需", "Until full")))
        } else if let Some(h) = summary.remaining_hours {
            extra.push_str(&format!(
                "\n{} {h:.1} h",
                self.t("预计可用", "Estimated remaining")
            ))
        }
        if let Some(v) = d.health() {
            extra.push_str(&format!("  {} {v}%", self.t("健康度", "Health")))
        }
        extra
    }
    fn place_media(&self, bars: &[HWND]) {
        let s = self.settings();
        unsafe {
            if !(s.media && s.media_float && self.audio.title.is_some()) {
                ShowWindow(self.media_window, SW_HIDE);
                return;
            }
            let bar = *bars.get(s.media_monitor as usize).unwrap_or(&bars[0]);
            let mut m = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY), &mut m);
            let sc = dpi(self.media_window);
            let (w, h) = (px(308, sc), px(40, sc));
            let r = m.rcWork;
            let x = match s.media_align {
                1 => r.left + 12,
                2 => (r.left + r.right - w) / 2,
                _ => r.right - w - 12,
            };
            let (x, y) = s
                .media_pos
                .filter(|&(x, y)| {
                    !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_null()
                })
                .unwrap_or((x, r.bottom - h - 64));
            SetWindowPos(
                self.media_window,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    pub(super) fn media_content(&self, cv: &mut Canvas, h: i32) {
        let Some(track) = &self.audio.title else {
            return;
        };
        if let Some(pixels) = &track.art {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = 48;
            bi.bmiHeader.biHeight = -48;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            unsafe {
                StretchDIBits(
                    cv.dc,
                    px(6, cv.sc),
                    px(4, cv.sc),
                    px(32, cv.sc),
                    px(32, cv.sc),
                    0,
                    0,
                    48,
                    48,
                    pixels.as_ptr().cast(),
                    &bi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        } else {
            cv.glyph([6, 0, 32, h], "\u{e8d6}", 18, cv.palette.accent);
        }
        cv.text(
            [44, 0, 151, h],
            &track.label,
            13,
            true,
            cv.palette.ink,
            LEFT,
        );
        cv.hit([6, 0, 190, h], Action::Media("toggle"));
        for (i, (cmd, glyph)) in [
            ("previous", "\u{e892}"),
            ("toggle", if track.paused { "\u{e768}" } else { "\u{e769}" }),
            ("next", "\u{e893}"),
        ]
        .into_iter()
        .enumerate()
        {
            let a = [198 + 34 * i as i32, 0, 34, h];
            cv.glyph(a, glyph, 15, cv.palette.ink);
            cv.hit(a, Action::Media(cmd));
        }
    }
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
        let mut keys = if keys.is_empty() {
            vec![String::new()]
        } else {
            keys
        };
        if self.settings().mic_icon {
            keys.push("@mic".into());
        }
        if self.settings().mixer_icon {
            keys.push("@volume".into());
        }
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
                data.hIcon = icon(&text, palette.charge(d, self.settings()));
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
                let tip = format!("{}{}", tip.trim(), self.extra_tip(d));
                copy(&mut data.szTip, &tip);
            } else if k == "@mic" {
                let muted = self.audio.mic;
                data.hIcon = icon(
                    match muted {
                        Some(true) => "\u{e000}\u{ec54}",
                        Some(false) => "\u{e000}\u{e720}",
                        None => "?",
                    },
                    if muted == Some(true) {
                        palette.danger
                    } else {
                        palette.ok
                    },
                );
                copy(
                    &mut data.szTip,
                    self.t("麦克风 · 点击切换静音", "Microphone · Click to toggle mute"),
                );
            } else if k == "@volume" {
                let volume = self
                    .audio
                    .sessions
                    .iter()
                    .find(|s| s.key == "master")
                    .map_or_else(
                        || "—".into(),
                        |s| {
                            if s.muted {
                                "×".into()
                            } else {
                                s.volume.to_string()
                            }
                        },
                    );
                data.hIcon = icon(&volume, BLUE);
                copy(&mut data.szTip, self.t("打开应用音量", "Open app volumes"));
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
        let mut bars = placement::bars(self.settings().display_fusion, self.settings().finder);
        self.place_media(&bars);
        let index = self.settings().display_number as usize;
        if !self.settings().all_monitors && index < bars.len() {
            bars.swap(0, index)
        }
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
        let width = if s.strip { n * slot(s.style) } else { 0 }
            + media_width(self)
            + if s.mic_widget { 40 } else { 0 };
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
            if s.strip_align == 1 {
                x = work.left + px(12, sc)
            }
            if s.strip_align == 2 {
                x = (work.left + work.right - w) / 2
            }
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
                if let Some(start) = self
                    .placement
                    .spot(
                        task,
                        bar.left + px(12, sc),
                        limit - px(8, sc),
                        w,
                        px(6, sc),
                        s.strip_align,
                    )
                    .or_else(|| (s.finder || s.display_fusion).then_some(limit - w - px(18, sc)))
                {
                    x = start;
                    y = bar.top + (bar.bottom - bar.top - h) / 2;
                }
            }
            if !s.floating || s.position.is_none() {
                x = (x + px(s.strip_offset.clamp(-3000, 3000), sc))
                    .clamp(work.left, (work.right - w).max(work.left));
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
        let bars = placement::bars(self.settings().display_fusion, self.settings().finder);
        let idx = if self.settings().all_monitors {
            0
        } else {
            self.settings().display_number as usize
        };
        self.visibility(*bars.get(idx).unwrap_or(&bars[0]), self.strip);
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
                || self.settings().mic_widget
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
            self.media_content(cv, h);
            x += 296;
        }
        if self.settings().mic_widget {
            let muted = self.audio.mic == Some(true);
            let a = [x, 0, 40, h];
            cv.glyph(
                a,
                if muted { "\u{ec54}" } else { "\u{e720}" },
                18,
                if muted { p.danger } else { p.ink },
            );
            cv.hit(a, Action::Mic);
            x += 40;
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
            let c = p.charge(d, self.settings());
            cv.hit([x, 0, width, h], Action::Select(i));
            let pref = self.settings().pref(&d.key);
            let value = if !d.connected {
                "×".to_owned()
            } else if d.percent < 0 {
                "—".into()
            } else {
                if let Some(hours) = pref
                    .forecast
                    .then(|| {
                        self.monitor
                            .history
                            .summary(d, self.monitor.updated, 7)
                            .remaining_hours
                    })
                    .flatten()
                {
                    format!("{hours:.0}h")
                } else {
                    format!("{}%", d.percent)
                }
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
                    if !pref.caption.is_empty() {
                        cv.text([x, 0, 32, h - 2], &pref.caption, 11, true, c, CENTER)
                    } else {
                        cv.glyph([x, 0, 30, h - 2], icon, 18, c);
                    }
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
