//! Draw on a short-lived back buffer; the idle tray retains no bitmap or DC.
use super::*;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

fn system_dark() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .is_ok_and(|value| value == 0)
}

#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    fg: u32,
    muted: u32,
    soft: u32,
    track: u32,
    line: u32,
    border: u32,
}
impl Palette {
    fn new(dark: bool) -> Self {
        // Grayscale tokens from styles.css, in Windows COLORREF order.
        if dark {
            Self {
                bg: 0x1f1f1f,
                fg: 0xf6f6f6,
                muted: 0xaaaaaa,
                soft: 0x282828,
                track: 0x353535,
                line: 0x313131,
                border: 0x414141,
            }
        } else {
            Self {
                bg: 0xffffff,
                fg: 0x161616,
                muted: 0x656565,
                soft: 0xf4f4f4,
                track: 0xeaeaea,
                line: 0xe6e6e6,
                border: 0xdadada,
            }
        }
    }
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
fn inset(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, r.right - x, r.bottom - y)
}

#[derive(Clone, Copy)]
enum Face {
    Normal,
    Bold,
    Icon,
}
struct Canvas {
    dc: HDC,
    layout: Layout,
    pal: Palette,
    rtl: bool,
    chinese: bool,
}
impl Canvas {
    fn fill(&self, r: RECT, ink: u32, radius: i32) {
        // SAFETY: stock objects belong to Windows; restore the old selections.
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(self.dc, ink);
            if radius == 0 {
                FillRect(self.dc, &r, brush);
                return;
            }
            let prev = SelectObject(self.dc, brush);
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            RoundRect(
                self.dc,
                r.left,
                r.top,
                r.right,
                r.bottom,
                radius * 2,
                radius * 2,
            );
            SelectObject(self.dc, pen);
            SelectObject(self.dc, prev);
        }
    }
    fn text(&self, mut r: RECT, text: &str, size: i32, face: Face, ink: u32, align: u32) {
        let font = match face {
            Face::Icon => windows_sys::core::w!("Segoe MDL2 Assets"),
            _ if self.chinese && text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) => {
                windows_sys::core::w!("Microsoft YaHei UI")
            }
            Face::Bold => windows_sys::core::w!("Segoe UI Semibold"),
            Face::Normal => windows_sys::core::w!("Segoe UI"),
        };
        let chars: Vec<_> = text.encode_utf16().collect();
        let rtl = if self.rtl && !matches!(face, Face::Icon) {
            DT_RTLREADING
        } else {
            0
        };
        // SAFETY: the text and font names stay alive through synchronous GDI
        // calls. Delete only the font allocated here, after deselecting it.
        unsafe {
            let handle = CreateFontW(
                -self.layout.px(size),
                0,
                0,
                0,
                if matches!(face, Face::Bold) { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                font,
            );
            if handle.is_null() {
                return;
            }
            let old = SelectObject(self.dc, handle);
            SetTextColor(self.dc, ink);
            DrawTextW(
                self.dc,
                chars.as_ptr(),
                chars.len() as i32,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align | rtl,
            );
            SelectObject(self.dc, old);
            DeleteObject(handle);
        }
    }
    fn symbol(&self, r: RECT, glyph: &str, size: i32, ink: u32) {
        self.text(r, glyph, size, Face::Icon, ink, DT_CENTER);
    }
    fn ring(&self, r: RECT, percent: i32, bg: u32) {
        let n = r.right - r.left;
        let center = n as f32 / 2.;
        let radius = center * 0.875;
        let stroke = center * 0.075;
        let sweep = std::f32::consts::TAU * percent.clamp(0, 100) as f32 / 100.;
        // A small top-down 32-bit DIB permits subpixel coverage and rounded
        // end caps even at 100% scaling. All palette entries are neutral.
        let mut pixels = vec![bg; (n * n) as usize];
        for y in 0..n {
            for x in 0..n {
                let dx = x as f32 + 0.5 - center;
                let dy = y as f32 + 0.5 - center;
                let distance = (dx.hypot(dy) - radius).abs();
                if distance > stroke + 0.5 {
                    continue;
                }
                let shade = |base: u32, fg: u32, d: f32| {
                    let alpha = (stroke + 0.5 - d).clamp(0., 1.);
                    let a = (base & 255) as f32;
                    (a + alpha * ((fg & 255) as f32 - a)).round() as u32 * 0x010101
                };
                let track = shade(bg, self.pal.track, distance);
                let angle = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU);
                let arc = if angle <= sweep {
                    distance
                } else {
                    dx.hypot(dy + radius)
                        .min((dx - radius * sweep.sin()).hypot(dy + radius * sweep.cos()))
                };
                pixels[(y * n + x) as usize] = if percent == 0 {
                    track
                } else {
                    shade(track, self.pal.fg, arc)
                };
            }
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: exactly n rows of n u32 pixels; no row padding is needed.
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                r.left,
                r.top,
                n as u32,
                n as u32,
                0,
                0,
                0,
                n as u32,
                pixels.as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
            );
        }
    }
    fn contents(&self, s: &HoverSnapshot) {
        let l = self.layout;
        let p = self.pal;
        let px = |x| l.px(x);
        let w = l.w;
        let h = l.h;
        let hot = HOT.get();
        let outer = rect(0, 0, w, h);
        self.fill(outer, p.border, 0);
        self.fill(inset(outer, 1, 1), p.bg, px(15));
        self.fill(rect(1, px(53) - 1, w - 1, px(53)), p.line, 0);
        self.fill(
            rect(1, l.list_bottom(), w - 1, l.list_bottom() + 1),
            p.line,
            0,
        );
        let brand = rect(px(16), px(14), px(41), px(39));
        // SAFETY: this icon was loaded from the app's own embedded PNG.
        if LOGO.get().is_null()
            || unsafe {
                DrawIconEx(
                    self.dc,
                    brand.left,
                    brand.top,
                    LOGO.get(),
                    px(25),
                    px(25),
                    0,
                    null_mut(),
                    DI_NORMAL,
                )
            } == 0
        {
            self.fill(brand, p.fg, px(6));
            self.symbol(brand, "\u{e945}", 16, p.bg);
        }
        self.text(
            rect(px(49), 0, w - px(82), px(53)),
            "BatteryHub",
            14,
            Face::Bold,
            p.fg,
            DT_LEFT,
        );
        for (area, icon) in [
            (Target::Refresh, "\u{e895}"),
            (Target::Pin, if s.pinned { "\u{e77a}" } else { "\u{e840}" }),
        ] {
            let x = l.rect(area).left + px(2);
            let r = rect(x, px(10), x + px(32), px(42));
            if area == Target::Refresh && REFRESHING.get() {
                self.fill(r, p.track, px(9));
            } else if hot == area || (s.pinned && area == Target::Pin) {
                self.fill(r, p.soft, px(9));
            }
            self.symbol(
                r,
                icon,
                15,
                if area == Target::Refresh && (s.polling || REFRESHING.get()) {
                    p.muted
                } else {
                    p.fg
                },
            );
        }
        if s.rows.is_empty() {
            let caption = if s.polling {
                s.t("正在扫描设备…", "Scanning…")
            } else {
                s.t("未找到设备", "No devices found")
            };
            self.text(
                l.rect(Target::Device(0)),
                caption,
                14,
                Face::Normal,
                p.muted,
                DT_CENTER,
            );
        }
        for (i, row) in s
            .rows
            .iter()
            .skip(OFFSET.get())
            .take(l.capacity())
            .enumerate()
        {
            let area = Target::Device(i);
            let r = l.rect(area);
            let mid = (r.top + r.bottom) / 2;
            let bg = if hot == area { p.soft } else { p.bg };
            self.fill(inset(r, 1, 0), bg, 0);
            let icon = rect(px(16), mid - px(18), px(52), mid + px(18));
            self.fill(icon, if hot == area { p.track } else { p.soft }, px(9));
            self.symbol(icon, row.icon, 19, if row.quiet { p.muted } else { p.fg });
            let end = w - px(16);
            let field = if let Some(level) = row.ring {
                let n = px(42);
                let gauge = rect(end - n, mid - n / 2, end, mid - n / 2 + n);
                self.ring(gauge, level, bg);
                if row.reading.is_empty() {
                    self.symbol(gauge, "\u{e850}", 16, p.fg);
                } else {
                    self.text(
                        gauge,
                        &row.reading,
                        if row.reading.chars().count() > 3 {
                            11
                        } else {
                            13
                        },
                        Face::Bold,
                        p.fg,
                        DT_CENTER,
                    );
                }
                end - n
            } else {
                let width =
                    if row.reading.chars().count() > 5 || (row.quiet && !row.reading.is_empty()) {
                        px(82)
                    } else {
                        px(54)
                    };
                if row.reading.is_empty() {
                    self.symbol(
                        rect(end - width, r.top, end, r.bottom),
                        "\u{e850}",
                        17,
                        p.muted,
                    );
                } else if row.quiet {
                    self.text(
                        rect(end - width, mid - px(20), end, mid + px(1)),
                        &row.reading,
                        14,
                        Face::Bold,
                        p.muted,
                        DT_CENTER,
                    );
                    self.text(
                        rect(end - width, mid, end, mid + px(19)),
                        s.t("上次电量", "Last known"),
                        11,
                        Face::Normal,
                        p.muted,
                        DT_CENTER,
                    );
                } else {
                    self.text(
                        rect(end - width, r.top, end, r.bottom),
                        &row.reading,
                        13,
                        Face::Bold,
                        p.fg,
                        DT_CENTER,
                    );
                }
                end - width
            };
            let x = px(64);
            let end = field - px(7);
            let align = if self.rtl { DT_RIGHT } else { DT_LEFT };
            let y = if row.runtime.is_empty() {
                mid - px(21)
            } else {
                mid - px(28)
            };
            self.text(
                rect(x, y, end, y + px(21)),
                &row.name,
                14,
                Face::Bold,
                p.fg,
                align,
            );
            self.text(
                rect(x, y + px(21), end, y + px(39)),
                &row.summary,
                12,
                Face::Normal,
                p.muted,
                align,
            );
            if !row.runtime.is_empty() {
                self.symbol(
                    rect(x, y + px(39), x + px(13), y + px(55)),
                    "\u{e916}",
                    11,
                    p.muted,
                );
                self.text(
                    rect(x + px(17), y + px(39), end, y + px(55)),
                    &row.runtime,
                    11,
                    Face::Normal,
                    p.muted,
                    align,
                );
            }
        }
        if s.rows.len() > l.capacity() {
            let available = l.list_bottom() - l.y(0);
            let row = |i| l.y(0) + available * i as i32 / s.rows.len() as i32;
            self.fill(
                rect(
                    w - px(6),
                    row(OFFSET.get()),
                    w - px(3),
                    row(OFFSET.get() + l.capacity()),
                ),
                p.muted,
                px(1),
            );
        }
        for area in [Target::Settings, Target::Open] {
            let r = inset(l.rect(area), px(8), px(9));
            if hot == area {
                self.fill(r, p.soft, px(10));
            }
            if area == Target::Settings {
                self.symbol(rect(px(16), r.top, px(33), r.bottom), "\u{e713}", 15, p.fg);
                self.text(
                    rect(px(40), r.top, r.right, r.bottom),
                    s.t("设置", "Settings"),
                    13,
                    Face::Normal,
                    p.fg,
                    DT_LEFT,
                );
            } else {
                self.text(
                    rect(r.left, r.top, w - px(37), r.bottom),
                    s.t("打开主界面", "Open dashboard"),
                    13,
                    Face::Bold,
                    p.fg,
                    DT_RIGHT,
                );
                self.symbol(
                    rect(w - px(33), r.top, w - px(15), r.bottom),
                    "\u{e974}",
                    12,
                    p.fg,
                );
            }
        }
    }
}

pub(super) fn render(hwnd: HWND, target: HDC) {
    let layout = Layout::read(hwnd);
    if layout.w <= 0 || layout.h <= 0 {
        return;
    }
    // SAFETY: the compatible bitmap is selected into this memory DC only.
    // All GDI objects are deselected and deleted before returning to Windows.
    unsafe {
        let dc = CreateCompatibleDC(target);
        if dc.is_null() {
            return;
        }
        let bmp = CreateCompatibleBitmap(target, layout.w, layout.h);
        if !bmp.is_null() {
            let old = SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as i32);
            SNAP.with_borrow(|s| {
                Canvas {
                    dc,
                    layout,
                    pal: Palette::new(s.dark.unwrap_or_else(system_dark)),
                    rtl: matches!(s.locale.as_str(), "he" | "ar" | "fa"),
                    chinese: s.locale.starts_with("zh"),
                }
                .contents(s);
            });
            BitBlt(target, 0, 0, layout.w, layout.h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
    }
}
