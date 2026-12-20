//! Small double-buffered GDI canvas. UI geometry is expressed in 96-DPI units.
use super::*;

pub(super) const WHITE: u32 = 0xffffff;
pub(super) const BLUE: u32 = 0x1672e8;
pub(super) const LEFT: u32 = DT_LEFT;
pub(super) const CENTER: u32 = DT_CENTER;
pub(super) const RIGHT: u32 = DT_RIGHT;
pub(super) fn color(rgb: u32) -> u32 {
    (rgb & 255) << 16 | (rgb & 0xff00) | rgb >> 16
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub soft: u32,
    pub ink: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub tint: u32,
    pub ok: u32,
    pub danger: u32,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: 0x101114,
                panel: 0x1c1d21,
                soft: 0x282a30,
                ink: 0xf6f7f8,
                muted: 0xa0a6b0,
                border: 0x33363d,
                accent: 0x6ba8ff,
                tint: 0x203759,
                ok: 0x45c891,
                danger: 0xff7385,
            }
        } else {
            Self {
                bg: 0xf4f5f7,
                panel: WHITE,
                soft: 0xf1f3f6,
                ink: 0x1a1d22,
                muted: 0x656c79,
                border: 0xe5e8ed,
                accent: 0x0765d7,
                tint: 0xe7f1ff,
                ok: 0x0b9065,
                danger: 0xd52d4c,
            }
        }
    }
    pub fn charge(&self, d: &Device, settings: &Settings) -> u32 {
        if !d.connected || (settings.dim_sleep && d.asleep) {
            return self.muted;
        }
        if d.charging {
            return if d.percent == 100 {
                self.ok
            } else {
                self.accent
            };
        }
        if (0..=20).contains(&d.percent) {
            return self.danger;
        }
        if let Some(col) = settings.devices.get(&d.key).and_then(|p| p.color) {
            return col & 0xffffff;
        }
        if settings.brand {
            let name = d.name.to_lowercase();
            for (pattern, c) in [
                ("logitech", 0x009ed3),
                ("razer", 0x19b745),
                ("hyperx", 0xd83b51),
                ("xbox", 0x29994a),
                ("sony", 0x4078ef),
                ("steelseries", 0xe76722),
                ("corsair", 0xc79a00),
                ("vgn", 0x8662dc),
                ("keychron", 0xe26432),
                ("samsung", 0x5268ee),
            ] {
                if name.contains(pattern) {
                    return c;
                }
            }
        }
        self.ok
    }
}
pub(super) struct Canvas {
    pub dc: HDC,
    pub sc: f32,
    pub palette: Palette,
    pub hits: Vec<Hit>,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    fonts: std::collections::BTreeMap<(i32, bool, bool), HFONT>,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        for font in self.fonts.values() {
            unsafe {
                DeleteObject(*font);
            }
        }
    }
}
impl Canvas {
    pub fn new(dc: HDC, sc: f32, dark: bool) -> Self {
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
        }
        Self {
            dc,
            sc,
            palette: Palette::new(dark),
            hits: vec![],
            hover: None,
            focus: None,
            fonts: Default::default(),
        }
    }
    fn r(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: px(x, self.sc),
            top: px(y, self.sc),
            right: px(x + w, self.sc),
            bottom: px(y + h, self.sc),
        }
    }
    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let b = CreateSolidBrush(color(c));
            FillRect(self.dc, &self.r(x, y, w, h), b);
            DeleteObject(b);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn round(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let b = CreateSolidBrush(color(c));
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let old = SelectObject(self.dc, b);
            let a = self.r(x, y, w, h);
            let radius = px(r * 2, self.sc);
            RoundRect(
                self.dc,
                a.left,
                a.top,
                a.right + 1,
                a.bottom + 1,
                radius,
                radius,
            );
            SelectObject(self.dc, old);
            SelectObject(self.dc, pen);
            DeleteObject(b);
        }
    }
    pub fn line(&self, from: (i32, i32), to: (i32, i32), thick: i32, c: u32) {
        unsafe {
            let pen = CreatePen(PS_SOLID, px(thick, self.sc), color(c));
            let old = SelectObject(self.dc, pen);
            MoveToEx(
                self.dc,
                px(from.0, self.sc),
                px(from.1, self.sc),
                null_mut(),
            );
            LineTo(self.dc, px(to.0, self.sc), px(to.1, self.sc));
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
    }
    pub fn text(&mut self, area: [i32; 4], s: &str, size: i32, bold: bool, c: u32, align: u32) {
        self.label(area, s, size, bold, c, align, false)
    }
    pub fn glyph(&mut self, area: [i32; 4], s: &str, size: i32, c: u32) {
        self.label(area, s, size, false, c, CENTER, true)
    }
    #[allow(clippy::too_many_arguments)]
    fn label(
        &mut self,
        [x, y, w, h]: [i32; 4],
        s: &str,
        size: i32,
        bold: bool,
        c: u32,
        align: u32,
        symbol: bool,
    ) {
        let mut r = self.r(x, y, w, h);
        let sc = self.sc;
        unsafe {
            let font = self.fonts.entry((size, bold, symbol)).or_insert_with(|| {
                let face = if symbol {
                    "Segoe MDL2 Assets"
                } else {
                    "Microsoft YaHei UI"
                };
                CreateFontW(
                    -px(size, sc),
                    0,
                    0,
                    0,
                    if bold { 650 } else { 400 },
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    wide(face).as_ptr(),
                )
            });
            let old = SelectObject(self.dc, *font);
            SetTextColor(self.dc, color(c));
            let mut text = wide(s);
            DrawTextW(
                self.dc,
                text.as_mut_ptr(),
                -1,
                &mut r,
                align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(self.dc, old);
        }
    }
    pub fn hit(&mut self, [x, y, w, h]: [i32; 4], a: Action) -> bool {
        let i = self.hits.len();
        let area = self.r(x, y, w, h);
        if Some(i) == self.focus {
            self.round(x - 2, y - 2, w + 4, h + 4, 10, self.palette.accent);
            self.round(x, y, w, h, 8, self.palette.panel);
        }
        self.hits.push(Hit { area, action: a });
        Some(i) == self.hover
    }
    pub fn button(&mut self, area: [i32; 4], s: &str, active: bool, a: Action) {
        let [x, y, w, h] = area;
        let p = self.palette;
        let hover = self.hit(area, a);
        self.round(
            x,
            y,
            w,
            h,
            8,
            if active {
                BLUE
            } else if hover {
                p.tint
            } else {
                p.soft
            },
        );
        self.text(
            area,
            s,
            13,
            active,
            if active {
                WHITE
            } else if hover {
                p.accent
            } else {
                p.ink
            },
            CENTER,
        )
    }
    pub fn ring(&self, x: i32, y: i32, size: i32, level: i32, c: u32) {
        let radius = size as f32 / 2.0 - 2.0;
        let pos = |i: i32| {
            let a = i as f32 * std::f32::consts::TAU / 100.0;
            (
                x + size / 2 + (radius * a.sin()).round() as i32,
                y + size / 2 - (radius * a.cos()).round() as i32,
            )
        };
        for i in 0..100 {
            self.line(
                pos(i),
                pos(i + 1),
                3,
                if i < level { c } else { self.palette.border },
            )
        }
    }
}

pub(super) fn symbol(d: &Device) -> &'static str {
    match d.kind.as_str() {
        "mouse" => "\u{e962}",
        "headset" => "\u{e7f6}",
        "keyboard" => "\u{e765}",
        "gamepad" => "\u{e7fc}",
        "phone" => "\u{e8ea}",
        "speaker" => "\u{e7f5}",
        "microphone" => "\u{e720}",
        _ => "\u{e83f}",
    }
}
/// Produce a small opaque, high-contrast tile with a numeric level, including 0.
pub(super) fn icon(s: &str, bg: u32) -> HICON {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut data = null_mut();
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 32;
        info.bmiHeader.biHeight = -32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if bitmap.is_null() || data.is_null() {
            DeleteDC(dc);
            return null_mut();
        }
        let old = SelectObject(dc, bitmap);
        {
            let mut cv = Canvas::new(dc, 1.0, false);
            cv.fill(0, 0, 32, 32, bg);
            if s == "ϟ" {
                cv.glyph([0, 0, 32, 32], "\u{e945}", 24, WHITE)
            } else if let Some(glyph) = s.strip_prefix('\u{e000}') {
                cv.glyph([0, 0, 32, 32], glyph, 23, WHITE)
            } else {
                cv.text(
                    [0, 0, 32, 31],
                    s,
                    if s.len() > 2 { 16 } else { 23 },
                    true,
                    WHITE,
                    CENTER,
                )
            }
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(data.cast::<u32>(), 1024);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let x = (i % 32).min(31 - i % 32);
            let y = (i / 32).min(31 - i / 32);
            if x + y < 4 {
                *pixel = 0
            } else {
                *pixel |= 0xff000000
            }
        }
        SelectObject(dc, old);
        DeleteDC(dc);
        let mask = CreateBitmap(32, 32, 1, 1, [0u8; 128].as_ptr().cast());
        let ico = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            hbmColor: bitmap,
            hbmMask: mask,
            ..Default::default()
        });
        DeleteObject(bitmap);
        DeleteObject(mask);
        ico
    }
}

impl App {
    pub(super) fn paint(&mut self, hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let screen = BeginPaint(hwnd, &mut ps);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let (w, h) = (area.right, area.bottom);
            let dc = CreateCompatibleDC(screen);
            let bm = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bm);
            {
                let sc = dpi(hwnd);
                let mut cv = Canvas::new(dc, sc, self.dark);
                cv.fill(0, 0, w, h, cv.palette.bg);
                if hwnd == self.window {
                    cv.hover = self.hover;
                    cv.focus = self.focus;
                    self.dashboard(&mut cv);
                    self.hits = std::mem::take(&mut cv.hits);
                } else if hwnd == self.tip {
                    self.tip_content(&mut cv);
                } else if hwnd == self.media_window {
                    cv.fill(0, 0, w, h, cv.palette.panel);
                    self.media_content(&mut cv, (h as f32 / sc).round() as i32);
                    self.media_hits = std::mem::take(&mut cv.hits)
                } else {
                    self.strip_content(
                        &mut cv,
                        (w as f32 / sc).round() as i32,
                        (h as f32 / sc).round() as i32,
                    );
                    if hwnd == self.strip {
                        self.strip_hits = std::mem::take(&mut cv.hits)
                    } else {
                        self.mirror_hits
                            .insert(hwnd as usize, std::mem::take(&mut cv.hits));
                    }
                }
            }
            BitBlt(screen, 0, 0, w, h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bm);
            DeleteDC(dc);
            EndPaint(hwnd, &ps);
        }
    }
}
