//! Optional Game Bar transport. No device access, hooks or game process reads.
use super::{Badge, Bounds, Frame, GameOverlay, Screen, Severity, layout};
use std::{
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::{
        FreeSid,
        Isolation::{DeriveAppContainerSidFromAppContainerName, GetAppContainerNamedObjectPath},
    },
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    System::{
        Memory::{
            FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            OpenFileMappingW, UnmapViewOfFile,
        },
        SystemInformation::GetTickCount,
    },
};

const MAX_W: i32 = 1536;
const MAX_H: i32 = 768;
const HEADER: usize = 64;
const CAPACITY: usize = HEADER + (MAX_W * MAX_H * 4) as usize;
const MAGIC: u32 = 0x42485732;
const STORE: &str = "BigTiger.BatteryHubbyBigTiger_j8zxvp9c2gpvg";
const LOCAL: &str = "BigTiger.BatteryHub.GameBar_n8aefmf1hrkhg";
const XBOX: &str = "Microsoft.XboxGamingOverlay_8wekyb3d8bbwe";
const WIDGET: &str = "BatteryHubWidget.exe";

fn installed(family: &str, widget: bool) -> bool {
    let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
    let mut names = [ptr::null_mut(); 32];
    let mut count = names.len() as u32;
    let mut data = [0u16; 8192];
    let mut size = data.len() as u32;
    // SAFETY: all fixed capacities are passed in UTF-16 units. The returned
    // pointers live in data and are consumed before the buffer goes away.
    unsafe {
        if GetPackagesByPackageFamily(
            name.as_ptr(),
            &mut count,
            names.as_mut_ptr(),
            &mut size,
            data.as_mut_ptr(),
        ) != 0
        {
            return false;
        }
        names.iter().take(count as usize).any(|&p| {
            if !widget {
                return true;
            }
            let mut path = [0u16; 2048];
            let mut len = path.len() as u32;
            if GetPackagePathByFullName(p, &mut len, path.as_mut_ptr()) != 0 || len < 2 {
                return false;
            }
            let root =
                std::path::PathBuf::from(String::from_utf16_lossy(&path[..len as usize - 1]));
            root.join(WIDGET).is_file() && root.join("BatteryHubWidget.v2").is_file()
        })
    }
}
pub(crate) fn manage(action: &str) -> Result<&'static str, String> {
    let xbox = installed(XBOX, false);
    let family = [STORE, LOCAL].into_iter().find(|f| installed(f, true));
    let state = if !xbox {
        "missing"
    } else if family.is_none() {
        "install"
    } else {
        "ready"
    };
    let uri = match action {
        "check" => return Ok(state),
        "install" if !xbox => "ms-windows-store://pdp/?ProductId=9NZKPSTSNW4P".to_owned(),
        "install" => "ms-windows-store://pdp/?ProductId=9NZNK4HHV1Z3".to_owned(),
        "open" if state == "ready" => format!(
            "ms-gamebar://launch/activate/{}_Widget_Batteries",
            family.unwrap()
        ),
        _ => return Err("unavailable".into()),
    };
    super::super::super::platform::open_page(&uri).map_err(|e| e.to_string())?;
    Ok(state)
}
fn channel(package: &str) -> Option<Vec<u16>> {
    let family: Vec<u16> = package.encode_utf16().chain([0]).collect();
    let mut sid = ptr::null_mut();
    let mut path = [0u16; 512];
    let mut used = 0;
    // SAFETY: family is NUL terminated. The SID belongs to this call and is
    // freed after asking Windows for this logon session's container path.
    unsafe {
        if DeriveAppContainerSidFromAppContainerName(family.as_ptr(), &mut sid) < 0 {
            return None;
        }
        let ok = GetAppContainerNamedObjectPath(
            ptr::null_mut(),
            sid,
            path.len() as u32,
            path.as_mut_ptr(),
            &mut used,
        );
        FreeSid(sid);
        if ok == 0 {
            return None;
        }
    }
    let len = path.iter().position(|&x| x == 0)?;
    let mut name = path[..len].to_vec();
    name.extend("\\BatteryHub.Hud.v2\0".encode_utf16());
    Some(name)
}

fn channels() -> &'static [Vec<u16>] {
    static NAMES: OnceLock<Vec<Vec<u16>>> = OnceLock::new();
    NAMES.get_or_init(|| [STORE, LOCAL].into_iter().filter_map(channel).collect())
}
struct View(MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: only constructed for a successful, uniquely owned mapping.
        unsafe {
            UnmapViewOfFile(self.0);
        }
    }
}
impl View {
    fn alive(&self, now: u32) -> bool {
        now.wrapping_sub(self.get(10)) <= 1800 && self.get(12) != 0
    }

    fn open(index: usize) -> Option<Self> {
        let name = channels().get(index)?;
        // SAFETY: the NUL-terminated path comes from Windows. Only map
        // existing sections, and require our complete bounded capacity.
        unsafe {
            let access = FILE_MAP_WRITE | FILE_MAP_READ;
            let h = OpenFileMappingW(access, 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            let v = MapViewOfFile(h, access, 0, 0, CAPACITY);
            CloseHandle(h);
            if v.Value.is_null() {
                return None;
            }
            let view = Self(v);
            (view.get(0) == MAGIC).then_some(view)
        }
    }
    fn word(&self, i: usize) -> &AtomicU32 {
        assert!(i < HEADER / 4);
        // SAFETY: views are page aligned and the header remains mapped for self.
        unsafe { AtomicU32::from_ptr(self.0.Value.cast::<u32>().add(i)) }
    }
    fn get(&self, i: usize) -> u32 {
        self.word(i).load(SeqCst)
    }
    fn put(&self, i: usize, v: u32) {
        self.word(i).store(v, SeqCst);
    }
    fn clear(&self) {
        let next = next_seq(self.get(4));
        self.put(4, next - 1);
        self.put(5, 0);
        self.put(6, 0);
        self.put(7, 2);
        self.put(4, next);
    }
}
fn next_seq(seq: u32) -> u32 {
    (seq & !1).wrapping_add(2).max(2)
}
fn display_id(id: &str) -> u32 {
    id.to_ascii_uppercase()
        .encode_utf16()
        .fold(2166136261, |hash, ch| {
            (hash ^ u32::from(ch)).wrapping_mul(16777619)
        })
}
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Route {
    pub hud: Option<usize>,
    pub edge: Option<usize>,
    pub count: usize,
    pub pending: bool,
    pub connected: bool,
    pub positioning: bool,
}
fn locate(screens: &[Screen], key: u32) -> Option<usize> {
    if screens.len() == 1 {
        return Some(0);
    }
    if key == 0 {
        return None;
    }
    let mut found = screens
        .iter()
        .enumerate()
        .filter(|(_, s)| display_id(&s.id) == key);
    let (i, _) = found.next()?;
    found.next().is_none().then_some(i)
}

#[derive(PartialEq, Eq)]
struct Picture {
    hud: Option<Frame>,
    signal: Option<Frame>,
    size: (i32, i32),
    bar: Bounds,
    origin: (i32, i32),
    alpha: u8,
    preview: bool,
}
impl Picture {
    fn build(
        c: &GameOverlay,
        tiles: &[Badge],
        level: Severity,
        area: Bounds,
        dpi: u32,
        preview: bool,
    ) -> Option<Self> {
        let signal = Frame::signal(c, dpi, area, level);
        let (dx, dy) = signal
            .as_ref()
            .map(|s| {
                if matches!(c.edge_side.as_str(), "left" | "right") {
                    (s.size.0 + 2, 0)
                } else {
                    (0, s.size.1 + 2)
                }
            })
            .unwrap_or_default();
        let usable = |w: i32, h: i32| Bounds {
            x: 0,
            y: 0,
            w: w - dx,
            h: h - dy,
        };
        let mut hud = Frame::build(c, tiles, dpi, usable(area.w, area.h), false);
        for density in [dpi, 96, 48] {
            if hud.as_ref().map_or(0, Frame::count) == tiles.len() {
                break;
            }
            let candidate = Frame::build(c, tiles, density, usable(MAX_W, MAX_H), false);
            if candidate.as_ref().map(Frame::count) > hud.as_ref().map(Frame::count) {
                hud = candidate;
            }
        }
        if hud.is_none() && signal.is_none() {
            return None;
        }
        let (w, h) = hud.as_ref().map(|f| f.size).unwrap_or_default();
        let (width, height) = if signal.is_some() {
            (area.w.max(w + dx), area.h.max(h + dy))
        } else {
            (w, h)
        };
        let origin = (
            (width - dx - w) / 2 + if c.edge_side == "left" { dx } else { 0 },
            (height - dy - h) / 2 + if c.edge_side == "top" { dy } else { 0 },
        );
        let bar = signal
            .as_ref()
            .map(|s| {
                layout::place_signal(
                    Bounds {
                        w: width,
                        h: height,
                        ..area
                    },
                    s.size,
                    c,
                )
            })
            .unwrap_or_default();
        Some(Self {
            hud,
            signal,
            size: (width, height),
            bar,
            origin,
            alpha: c.opacity,
            preview,
        })
    }
    fn draw(&self) -> Vec<u8> {
        let (w, h) = self.size;
        if self.signal.is_none() {
            return self.hud.as_ref().unwrap().draw();
        }
        let mut out = vec![0; (w * h * 4) as usize];
        let mut copy = |frame: &Frame, x: i32, y: i32, opacity: u8| {
            let mut bytes = frame.draw();
            if opacity < 100 {
                for b in &mut bytes {
                    *b = ((u16::from(*b) * u16::from(opacity) + 50) / 100) as u8;
                }
            }
            for (i, row) in bytes.chunks_exact(frame.size.0 as usize * 4).enumerate() {
                let at = ((y as usize + i) * w as usize + x as usize) * 4;
                out[at..at + row.len()].copy_from_slice(row);
            }
        };
        if let Some(f) = &self.hud {
            copy(f, self.origin.0, self.origin.1, self.alpha);
        }
        if let Some(f) = &self.signal {
            copy(f, self.bar.x, self.bar.y, 100);
        }
        out
    }
}

#[derive(Default)]
pub(super) struct Publisher {
    last: Option<Picture>,
    sequence: u32,
    owner: Option<usize>,
}
impl Drop for Publisher {
    fn drop(&mut self) {
        self.clear();
    }
}
pub(super) struct Output<'a> {
    pub config: &'a GameOverlay,
    pub tiles: &'a [Badge],
    pub level: Severity,
    pub screens: &'a [Screen],
    pub selected: usize,
    pub edges: &'a [usize],
}
impl Publisher {
    pub(super) fn clear(&mut self) {
        if let Some(i) = self.owner.take()
            && let Some(v) = View::open(i)
            && v.get(4) == self.sequence
        {
            v.clear();
        }
        self.last = None;
    }
    pub(super) fn send(
        &mut self,
        output: Output<'_>,
        preview: impl FnOnce() -> Vec<Badge>,
    ) -> Route {
        if output.config.backend == "desktop" {
            self.clear();
            return Route::default();
        }
        // SAFETY: GetTickCount has no preconditions. Both processes use its wrapping clock.
        let now = unsafe { GetTickCount() };
        for index in 0..channels().len() {
            let Some(view) = View::open(index) else {
                continue;
            };
            if !view.alive(now) {
                continue;
            }
            let flags = view.get(13);
            if !matches!(flags, 0 | 2 | 3) {
                continue;
            }
            if self.owner != Some(index) {
                self.clear();
                self.owner = Some(index);
            }
            let positioning = flags & 1 == 0;
            let tiles = positioning.then(preview);
            return self.update(&view, now, output, tiles.as_deref());
        }
        self.clear();
        Route::default()
    }
    fn update(&mut self, v: &View, now: u32, out: Output<'_>, preview: Option<&[Badge]>) -> Route {
        let Output {
            config: c,
            tiles,
            level,
            screens,
            selected,
            edges,
        } = out;
        let positioning = preview.is_some();
        let mut route = Route {
            connected: true,
            positioning,
            ..Route::default()
        };
        let actual = locate(screens, v.get(14));
        // An explicit desktop target must not silently move to another screen.
        // In Game Bar mode placement is owned by the pinned widget itself.
        let widget_first = c.backend == "gamebar";
        let hud_ok = widget_first || actual.map_or(c.monitor.is_empty(), |i| i == selected);
        let idx = actual.unwrap_or(selected);
        let edge_ok = match c.edge_monitors.as_ref() {
            None => hud_ok,
            Some(ids) => {
                actual.is_some_and(|i| edges.contains(&i))
                    || (ids.is_empty() && actual.is_none() && widget_first)
            }
        };
        let requested = preview.unwrap_or(if hud_ok { tiles } else { &[] });
        let level = if edge_ok && !positioning {
            level
        } else {
            Severity::Normal
        };
        let area = Bounds {
            x: 0,
            y: 0,
            w: v.get(1).clamp(96, MAX_W as u32) as i32,
            h: v.get(2).clamp(48, MAX_H as u32) as i32,
        };
        let dpi = v.get(3).clamp(96, 768);
        let Some(frame) = Picture::build(c, requested, level, area, dpi, positioning) else {
            if self.last.take().is_some() || matches!(v.get(7), 1 | 3) {
                v.clear();
            }
            return route;
        };
        let seq = v.get(4);
        let same =
            seq == self.sequence && seq != 0 && seq & 1 == 0 && self.last.as_ref() == Some(&frame);
        let acknowledged = seq != 0
            && seq == self.sequence
            && v.get(11) == seq
            && v.get(15) != 0
            && v.get(13) == 3;
        if !positioning
            && acknowledged
            && let Some(old) = &self.last
            && !old.preview
        {
            if frame.hud.is_some() && old.hud.is_some() {
                route.hud = Some(idx);
                route.count = frame.hud.as_ref().map_or(0, Frame::count);
            }
            if frame.signal.is_some() && old.signal.is_some() {
                route.edge = Some(idx);
            }
        }
        route.pending = !positioning && !acknowledged && !same;
        if same {
            v.put(9, now);
            return route;
        }
        let bytes = frame.draw();
        let (w, h) = frame.size;
        assert!((1..=MAX_W).contains(&w) && (1..=MAX_H).contains(&h));
        assert_eq!(bytes.len(), (w * h * 4) as usize);
        let next = next_seq(seq);
        v.put(4, next - 1);
        // SAFETY: dimensions come from bounded local layout and bytes covers
        // exactly the pixel area. No remote pointer, offset or size is trusted.
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                v.0.Value.cast::<u8>().add(HEADER),
                bytes.len(),
            );
        }
        v.put(5, w as u32);
        v.put(6, h as u32);
        v.put(7, if positioning { 3 } else { 1 });
        v.put(
            8,
            if frame.signal.is_some() {
                100
            } else {
                u32::from(c.opacity)
            },
        );
        v.put(9, now);
        v.put(4, next);
        self.sequence = next;
        self.last = Some(frame);
        route
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use batteryhub::monitor::Monitor;
    fn sample() -> Badge {
        let m = Monitor::open(true);
        Badge::game(
            &batteryhub::demo()[0],
            &m,
            crate::shell_tray::dock::GamePalette::resolve(&m.settings),
        )
    }

    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Memory::{CreateFileMappingW, PAGE_READWRITE},
    };

    fn view() -> View {
        // SAFETY: unnamed private test section with the full required capacity.
        let v = unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE,
                0,
                CAPACITY as u32,
                ptr::null(),
            );
            assert!(!handle.is_null());
            let mapped = MapViewOfFile(handle, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, CAPACITY);
            CloseHandle(handle);
            assert!(!mapped.Value.is_null());
            View(mapped)
        };
        for (i, value) in [
            (0, MAGIC),
            (1, 320),
            (2, 140),
            (3, 96),
            (10, 100),
            (12, 100),
            (13, 3),
        ] {
            v.put(i, value);
        }
        v
    }
    fn inputs<'a>(config: &'a GameOverlay, tiles: &'a [Badge]) -> Output<'a> {
        Output {
            config,
            tiles,
            level: Severity::Normal,
            screens: &[],
            selected: 0,
            edges: &[],
        }
    }
    fn screen(id: &str, x: i32, dpi: u32) -> Screen {
        Screen {
            id: id.into(),
            name: id.into(),
            primary: x == 0,
            dpi,
            area: Bounds {
                x,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work: Bounds::default(),
            host: None,
        }
    }
    #[test]
    fn no_takeover_before_render_ack_and_foreground_preview_never_survives_pin() {
        let v = view();
        let mut p = Publisher::default();
        let c = GameOverlay::default();
        let tiles = [sample()];
        let visible = || inputs(&c, &tiles);
        let r = p.update(&v, 100, inputs(&c, &[]), Some(&tiles));
        assert!(r.positioning && r.hud.is_none());
        assert_eq!(v.get(7), 3);
        v.put(11, v.get(4));
        v.put(15, 1);
        assert_eq!(p.update(&v, 101, visible(), None).hud, None);
        assert_eq!(v.get(7), 1);
        assert_eq!(p.update(&v, 111, visible(), None).hud, None);
        v.put(11, v.get(4));
        let seq = v.get(4);
        assert_eq!(p.update(&v, 112, visible(), None).hud, Some(0));
        assert_eq!(v.get(4), seq);
        assert_eq!(v.get(9), 112);
        v.put(4, 0);
        v.put(11, 0);
        assert_eq!(p.update(&v, 120, visible(), None).hud, None);
        assert_eq!(v.get(4), 2);
        assert_eq!(p.update(&v, 130, inputs(&c, &[]), None).hud, None);
        assert_eq!((v.get(5), v.get(6), v.get(7)), (0, 0, 2));
        // A pinned, blank widget can re-enter placement without a foreground
        // event. Keep its control channel live until the reader goes away.
        let idle = p.update(&v, 131, inputs(&c, &[]), None);
        assert!(idle.connected && !idle.positioning && idle.hud.is_none());
        v.put(13, 2);
        let reopened = p.update(&v, 132, inputs(&c, &[]), Some(&tiles));
        assert!(reopened.positioning && reopened.hud.is_none());
        assert_eq!(v.get(7), 3);
    }
    #[test]
    fn automatic_respects_monitor_while_pinned_override_keeps_other_signals() {
        let screens = [screen("left", -1920, 192), screen("right", 0, 96)];
        let v = view();
        v.put(14, display_id("LEFT"));
        let mut p = Publisher::default();
        let mut c = GameOverlay {
            monitor: "right".into(),
            edge_monitors: Some(vec![]),
            ..Default::default()
        };
        let tiles = [sample()];
        for backend in ["auto", "gamebar"] {
            c.backend = backend.into();
            let send = || Output {
                config: &c,
                tiles: &tiles,
                level: Severity::Critical,
                screens: &screens,
                selected: 1,
                edges: &[0, 1],
            };
            p.update(&v, 100, send(), None);
            v.put(11, v.get(4));
            v.put(15, 1);
            let route = p.update(&v, 150, send(), None);
            assert_eq!(route.hud, (backend == "gamebar").then_some(0));
            assert_eq!(route.edge, Some(0));
        }
        assert_eq!(locate(&screens, 0), None);
        assert_eq!(locate(&screens[..1], 0), Some(0));
        assert_eq!(
            locate(
                &[screens[0].clone(), screens[0].clone()],
                display_id("left")
            ),
            None
        );
    }
    #[test]
    fn bounded_layout_preserves_signal_and_badges_at_mixed_dpi() {
        let tiles = vec![sample(); 5];
        for dpi in [96, 120, 144, 192, 288, 768] {
            for (w, h) in [(96, 48), (320, 140), (1536, 768)] {
                for side in ["left", "right", "top", "bottom"] {
                    let c = GameOverlay {
                        edge_side: side.into(),
                        edge_length: 240,
                        edge_thickness: 12,
                        opacity: 20,
                        ..Default::default()
                    };
                    let area = Bounds { x: 0, y: 0, w, h };
                    let pic =
                        Picture::build(&c, &tiles, Severity::Emergency, area, dpi, false).unwrap();
                    assert!(pic.size.0 <= MAX_W && pic.size.1 <= MAX_H);
                    let size = pic.hud.as_ref().unwrap().size;
                    let rect = Bounds {
                        x: pic.origin.0,
                        y: pic.origin.1,
                        w: size.0,
                        h: size.1,
                    };
                    assert!(!rect.overlaps(pic.bar));
                    let bytes = pic.draw();
                    assert_eq!(bytes.len(), (pic.size.0 * pic.size.1 * 4) as usize);
                    assert!(bytes.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
                }
            }
        }
    }
    #[test]
    fn stale_reader_clock_wrap_and_corrupt_bounds() {
        let v = view();
        assert!(v.alive(110));
        assert!(!v.alive(3000));
        v.put(10, u32::MAX - 4);
        assert!(v.alive(50));
        v.put(12, 0);
        assert!(!v.alive(50));
        v.put(1, u32::MAX);
        v.put(2, 0);
        v.put(3, u32::MAX);
        v.put(4, u32::MAX);
        let mut p = Publisher::default();
        p.update(&v, 10, inputs(&GameOverlay::default(), &[sample()]), None);
        assert_eq!(v.get(4), 2);
        assert!(v.get(5) <= 1536 && v.get(6) <= 768);
    }
    #[test]
    fn profiles_and_widget_commands_are_closed_sets() {
        let legacy: GameOverlay = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.backend, "auto");
        for backend in ["auto", "desktop", "gamebar", "other"] {
            let cfg = GameOverlay {
                backend: backend.into(),
                ..Default::default()
            };
            assert_eq!(cfg.valid(), backend != "other");
        }
        assert_eq!(channels().len(), 2);
        assert_ne!(channels()[0], channels()[1]);
        assert!(manage("untrusted").is_err());
    }
    #[test]
    #[ignore = "Reads this user's local Game Bar package registrations"]
    fn installed_widget() {
        let state = manage("check").unwrap();
        println!("Game Bar registration: {state}");
        assert_eq!(state, "ready");
    }
}
