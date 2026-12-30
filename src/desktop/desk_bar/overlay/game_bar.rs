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
const STORE: &str = "BigTiger.BatteryHubGameBarWidget_j8zxvp9c2gpvg";
const LOCAL: &str = "BigTiger.BatteryHub.GameBar_n8aefmf1hrkhg";
const XBOX: &str = "Microsoft.XboxGamingOverlay_8wekyb3d8bbwe";
const STORE_APP: &str = "Microsoft.WindowsStore_8wekyb3d8bbwe";
const WIDGET: &str = "BatteryHubWidget.exe";

const PRODUCT: &str = "9PH2K2WKGSBD";
const XBOX_PRODUCT: &str = "9NZKPSTSNW4P";

#[derive(serde::Serialize, Debug)]
pub(crate) struct WidgetState {
    xbox: bool,
    widget: bool,
    strip: bool,
    ready: bool,
    version: Option<String>,
    removable: bool,
}

struct Package {
    full: String,
    strip: bool,
    ready: bool,
}
impl Package {
    fn version(&self) -> Option<String> {
        self.full.split('_').nth(1).map(str::to_owned)
    }
}

// Query the current user's registrations, not running processes or provisioned
// packages for other users. Neither the Xbox PC app nor its services host widgets.
fn registered(family: &str) -> Result<bool, String> {
    let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
    let (mut count, mut size) = (0, 0);
    // SAFETY: size-only query with no output buffers and a terminated family.
    let result = unsafe {
        GetPackagesByPackageFamily(
            name.as_ptr(),
            &mut count,
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
        )
    };
    match result as u32 {
        0 | windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER => Ok(count > 0),
        _ => Err("unavailable".into()),
    }
}

fn installed(family: &str) -> Result<Option<Package>, String> {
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
            return Err("unavailable".into());
        }
        if count == 0 {
            return Ok(None);
        }
        // A registered package may be temporarily inaccessible during an
        // update. Don't advertise a fresh installation in that case.
        names
            .iter()
            .take(count as usize)
            .filter_map(|&p| {
                let full = windows::core::PCWSTR(p).to_string().ok()?;
                let mut path = [0u16; 2048];
                let mut len = path.len() as u32;
                if GetPackagePathByFullName(p, &mut len, path.as_mut_ptr()) != 0 || len < 2 {
                    return None;
                }
                let root =
                    std::path::PathBuf::from(String::from_utf16_lossy(&path[..len as usize - 1]));
                Some(Package {
                    full,
                    strip: std::fs::read_to_string(root.join("AppxManifest.xml"))
                        .is_ok_and(|xml| xml.contains(r#"Id="Strip""#)),
                    ready: root.join(WIDGET).is_file()
                        && root.join("BatteryHubWidget.v2").is_file(),
                })
            })
            .max_by_key(|p| p.ready)
            .map(Some)
            .ok_or_else(|| "unavailable".into())
    }
}

fn open_product(
    product: &str,
    native: bool,
    mut open: impl FnMut(&str) -> std::io::Result<()>,
) -> Result<(), String> {
    if native && open(&format!("ms-windows-store://pdp/?ProductId={product}")).is_ok() {
        return Ok(());
    }
    open(&format!("https://apps.microsoft.com/detail/{product}")).map_err(|e| e.to_string())
}

fn store_product(action: &str, xbox: bool, store_widget: bool) -> Option<&'static str> {
    match action {
        "xbox" if !xbox => Some(XBOX_PRODUCT),
        "install" if xbox && !store_widget => Some(PRODUCT),
        "update" if xbox && store_widget => Some(PRODUCT),
        _ => None,
    }
}
fn standalone(full: &str) -> bool {
    let Some((name, publisher)) = STORE.split_once('_') else {
        return false;
    };
    matches!(full.split('_').collect::<Vec<_>>().as_slice(),[n,v,"x64","",p]
        if *n==name && *p==publisher && v.split('.').count()==4 && v.split('.').all(|part|part.parse::<u16>().is_ok()))
}

fn remove_widget(full: &str) -> Result<(), String> {
    use windows::{Management::Deployment::PackageManager, core::HSTRING};
    if !standalone(full) || installed(STORE)?.is_none_or(|p| p.full != full) {
        return Err("unavailable".into());
    }
    let result = PackageManager::new()
        .and_then(|manager| manager.RemovePackageAsync(&HSTRING::from(full)))
        .and_then(|op| op.join())
        .and_then(|result| result.ExtendedErrorCode())
        .map_err(|_| "remove")?;
    if result.is_err() || installed(STORE)?.is_some() {
        return Err("remove".into());
    }
    Ok(())
}

pub(crate) fn manage(action: &str) -> Result<WidgetState, String> {
    // A version-bound confirmation cannot remove a newly updated package.
    // Never accept a URL, package name, path or family from the renderer.
    if action != "check" {
        batteryhub::account::desktop_needs_elevation().map_err(|_| "account")?;
        if !matches!(action, "open" | "open-strip") && super::super::super::game::fullscreen() {
            return Err("playing".into());
        }
    }
    let xbox = registered(XBOX)?;
    let store = installed(STORE)?;
    let local = if store.is_none() {
        installed(LOCAL)?
    } else {
        None
    };
    let selected = store.as_ref().or(local.as_ref());
    let widget = selected.is_some_and(|p| p.ready);
    let state = WidgetState {
        xbox,
        widget,
        strip: widget && selected.is_some_and(|p| p.strip),
        ready: xbox && widget,
        version: selected.and_then(Package::version),
        removable: store.as_ref().is_some_and(|p| standalone(&p.full)),
    };
    if let Some(product) = store_product(action, xbox, store.is_some()) {
        open_product(
            product,
            registered(STORE_APP).unwrap_or(true),
            super::super::super::platform::open_page,
        )?;
        return Ok(state);
    }
    let uri = match action {
        // Registration may have changed between displaying the step and clicking.
        // Return the current step without opening a different product.
        "check" | "xbox" | "install" | "update" => return Ok(state),
        "open-strip" if state.ready && state.strip => format!(
            "ms-gamebar://launch/activate/{}_Widget_Strip",
            if store.is_some() { STORE } else { LOCAL }
        ),
        "open" if state.ready => format!(
            "ms-gamebar://launch/activate/{}_Widget_Batteries",
            if store.is_some() { STORE } else { LOCAL }
        ),
        action if action.starts_with("remove:") && state.removable => {
            let package = store.ok_or("unavailable")?;
            if package.version().as_deref() != action.strip_prefix("remove:") {
                return Err("changed".into());
            }
            remove_widget(&package.full)?;
            return manage("check");
        }
        _ => return Err("unavailable".into()),
    };
    super::super::super::platform::open_page(&uri).map_err(|e| e.to_string())?;
    Ok(state)
}
fn channel(package: &str, suffix: &str) -> Option<Vec<u16>> {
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
    name.extend(suffix.encode_utf16());
    name.push(0);
    Some(name)
}

fn channels() -> &'static [Option<Vec<u16>>; 4] {
    static NAMES: OnceLock<[Option<Vec<u16>>; 4]> = OnceLock::new();
    NAMES.get_or_init(|| {
        [
            channel(STORE, r"\BatteryHub.Hud.v2"),
            channel(LOCAL, r"\BatteryHub.Hud.v2"),
            channel(STORE, r"\BatteryHub.Strip.v1"),
            channel(LOCAL, r"\BatteryHub.Strip.v1"),
        ]
    })
}

fn readers(strip: bool) -> std::ops::Range<usize> {
    if strip { 2..4 } else { 0..2 }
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
fn ticks() -> u32 {
    // SAFETY: both processes use the same wrapping system clock.
    unsafe { GetTickCount() }
}

pub(super) fn preview(
    config: &GameOverlay,
    tiles: &[Badge],
    dpi: u32,
    fallback: Bounds,
    signal: Option<Severity>,
) -> Vec<u8> {
    let (dpi, area) = readers(signal.is_some())
        .filter_map(View::open)
        .find(|v| v.alive(ticks) && matches!(v.get(13), 0 | 2 | 3))
        .map(|v| v.geometry())
        .unwrap_or((
            dpi,
            Bounds {
                w: fallback.w.min(MAX_W),
                h: fallback.h.min(MAX_H),
                ..fallback
            },
        ));
    preview_on(config, tiles, dpi, area, signal)
}

fn preview_on(
    config: &GameOverlay,
    tiles: &[Badge],
    dpi: u32,
    area: Bounds,
    signal: Option<Severity>,
) -> Vec<u8> {
    // The settings card positions the strip itself. For badges, use the
    // widget's fit-to-view layout so the preview never drops wrapped rows.
    let frame = match signal {
        Some(level) => Frame::signal(config, dpi, area, level),
        None => Picture::hud(config, tiles, area, dpi, false).map(|p| p.frame),
    };
    frame.map_or_else(Vec::new, |f| {
        Badge::preview_pixels(f.size.0, f.size.1, &f.draw())
    })
}

impl View {
    fn geometry(&self) -> (u32, Bounds) {
        let area = Bounds {
            x: 0,
            y: 0,
            w: self.get(1).clamp(96, MAX_W as u32) as i32,
            h: self.get(2).clamp(48, MAX_H as u32) as i32,
        };
        let dpi = self.get(3).clamp(96, 768);
        (dpi, area)
    }

    fn alive(&self, clock: impl FnOnce() -> u32) -> bool {
        // Snapshot the reader *before* sampling our clock. A reader heartbeat
        // arriving during OpenFileMapping must not underflow to 49 days old.
        let seen = self.get(10);
        clock().wrapping_sub(seen) <= 1800 && self.get(12) != 0
    }

    fn open(index: usize) -> Option<Self> {
        let name = channels().get(index)?.as_ref()?;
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
    pub visible: bool,
    pub display: Option<usize>,
    pub count: usize,
    pub pending: bool,
    pub connected: bool,
    pub positioning: bool,
    pub click_through: Option<bool>,
}
impl Route {
    fn observed(view: &View, positioning: bool) -> Self {
        Self {
            connected: true,
            click_through: match view.get(15) {
                // Bit 0 signals a drawable image. An idle pinned strip still
                // reports the global input setting before the first warning.
                2 | 3 => Some(true),
                4 | 5 => Some(false),
                _ => None, // Legacy widgets report only image size.
            },
            positioning,
            ..Self::default()
        }
    }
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
    frame: Frame,
    size: (i32, i32),
    bar: Option<Bounds>,
    alpha: u8,
    preview: bool,
}
impl Picture {
    fn strip(
        c: &GameOverlay,
        level: Severity,
        area: Bounds,
        dpi: u32,
        preview: bool,
    ) -> Option<Self> {
        let frame = Frame::signal(c, dpi, area, level)?;
        let bar = Some(layout::place_signal(area, frame.size, c));
        Some(Self {
            frame,
            size: (area.w, area.h),
            bar,
            alpha: 100,
            preview,
        })
    }
    fn hud(
        c: &GameOverlay,
        tiles: &[Badge],
        area: Bounds,
        dpi: u32,
        preview: bool,
    ) -> Option<Self> {
        let mut hud = Frame::build(c, tiles, dpi, area, false);
        let max = Bounds {
            w: MAX_W,
            h: MAX_H,
            ..area
        };
        for density in [dpi, 96, 48] {
            if hud.as_ref().map_or(0, Frame::count) == tiles.len() {
                break;
            }
            let candidate = Frame::build(c, tiles, density, max, false);
            if candidate.as_ref().map(Frame::count) > hud.as_ref().map(Frame::count) {
                hud = candidate;
            }
        }
        let frame = hud?;
        Some(Self {
            size: frame.size,
            frame,
            bar: None,
            alpha: c.opacity,
            preview,
        })
    }
    fn draw(&self) -> Vec<u8> {
        let bytes = self.frame.draw();
        let Some(bar) = self.bar else { return bytes };
        let (w, h) = self.size;
        let mut out = vec![0; (w * h * 4) as usize];
        for (i, row) in bytes
            .chunks_exact(self.frame.size.0 as usize * 4)
            .enumerate()
        {
            let at = ((bar.y as usize + i) * w as usize + bar.x as usize) * 4;
            out[at..at + row.len()].copy_from_slice(row);
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Transfer {
    Inspect,
    Refresh,
    Heartbeat,
}

impl Transfer {
    pub(super) fn for_tick(enabled: bool, refresh: bool) -> Self {
        if !enabled {
            Self::Inspect
        } else if refresh {
            Self::Refresh
        } else {
            Self::Heartbeat
        }
    }
}

#[derive(Default)]
pub(super) struct Publisher {
    last: Option<Picture>,
    viewport: Option<(u32, Bounds, u32)>,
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
    pub strip: bool,
    pub tiles: &'a [Badge],
    pub level: Severity,
    pub screens: &'a [Screen],
}
impl Publisher {
    pub(super) fn clear(&mut self) {
        if let Some(i) = self.owner.take()
            && self.last.is_some()
            && let Some(v) = View::open(i)
            && v.get(4) == self.sequence
        {
            v.clear();
        }
        self.last = None;
        self.viewport = None;
        self.sequence = 0;
    }
    pub(super) fn send(
        &mut self,
        output: Output<'_>,
        transfer: Transfer,
        preview: impl FnOnce() -> Vec<Badge>,
    ) -> Route {
        let backend = if output.strip {
            &output.config.edge_backend
        } else {
            &output.config.backend
        };
        if backend != "gamebar" {
            self.clear();
            return Route::default();
        }
        if transfer == Transfer::Inspect {
            // Revoke the frame we own before inspecting pin state. A
            // disabled widget must not take ownership of a reader.
            self.clear();
        }
        for index in readers(output.strip) {
            let Some(view) = View::open(index) else {
                continue;
            };
            if !view.alive(ticks) {
                continue;
            }
            let flags = view.get(13);
            if !matches!(flags, 0 | 2 | 3) {
                continue;
            }
            if transfer != Transfer::Inspect && self.owner != Some(index) {
                self.clear();
                self.owner = Some(index);
            }
            return self.publish_view(&view, ticks, output, transfer, preview);
        }
        self.clear();
        Route::default()
    }
    fn publish_view(
        &mut self,
        view: &View,
        clock: impl FnOnce() -> u32,
        output: Output<'_>,
        transfer: Transfer,
        preview: impl FnOnce() -> Vec<Badge>,
    ) -> Route {
        let flags = view.get(13);
        if !matches!(flags, 0 | 2 | 3) {
            // This view became hidden after discovery. A refresh may carry
            // new readings, so the previous frame cannot be reused later.
            self.viewport = None;
            return Route::default();
        }
        let positioning = flags & 1 == 0;
        if transfer == Transfer::Inspect {
            return Route::observed(view, positioning);
        }
        // No monitor event, configuration change or new action since the
        // last frame. A reader can still resize, move to another screen,
        // toggle its pin or recreate its section independently.
        if transfer == Transfer::Heartbeat {
            let (dpi, area) = view.geometry();
            if self.viewport == Some((dpi, area, flags))
                && let Some(frame) = &self.last
                && self.owns_frame(view, frame)
            {
                let mut route = Route::observed(view, positioning);
                self.acknowledge(&mut route, view, output.screens, frame);
                view.put(9, clock());
                return route;
            }
        }
        // A resident or already visible HUD has a current snapshot. Do not
        // re-lock the monitor to rebuild it when the editor opens. A strip
        // never uses device badges, even for its placement guide.
        let extra = (positioning && !output.strip && output.tiles.is_empty()).then(preview);
        let editing = positioning.then_some(extra.as_deref().unwrap_or(output.tiles));
        self.update(view, clock, output, editing)
    }
    fn owns_frame(&self, v: &View, frame: &Picture) -> bool {
        self.sequence != 0
            && self.sequence & 1 == 0
            && v.get(4) == self.sequence
            && v.get(7) == if frame.preview { 3 } else { 1 }
    }

    fn acknowledge(&self, route: &mut Route, v: &View, screens: &[Screen], frame: &Picture) {
        if !route.positioning
            && !frame.preview
            && v.get(11) == self.sequence
            && matches!(v.get(15), 1 | 3 | 5)
            && v.get(13) == 3
        {
            // The pin can move without the foreground game moving.
            route.visible = true;
            route.display = locate(screens, v.get(14));
            route.count = frame.frame.count();
        }
    }

    fn update(
        &mut self,
        v: &View,
        clock: impl FnOnce() -> u32,
        out: Output<'_>,
        preview: Option<&[Badge]>,
    ) -> Route {
        let Output {
            config: c,
            strip,
            tiles,
            level,
            screens,
        } = out;
        let positioning = preview.is_some();
        let mut route = Route::observed(v, positioning);
        let (dpi, area) = v.geometry();
        let flags = v.get(13);
        self.viewport = (positioning == (flags & 1 == 0)).then_some((dpi, area, flags));
        // A placement guide only exists while the Game Bar editor is open.
        // A pinned strip with no real warning has no pixels or battery data.
        let frame = if strip {
            let guide = positioning && (level == Severity::Normal || flags != 2);
            Picture::strip(
                c,
                if guide { Severity::Low } else { level },
                area,
                dpi,
                guide,
            )
        } else {
            let resident = flags == 2 && c.enabled && c.mode == "always" && !tiles.is_empty();
            let requested = if resident {
                tiles
            } else {
                preview.unwrap_or(tiles)
            };
            Picture::hud(c, requested, area, dpi, positioning && !resident)
        };
        let Some(frame) = frame else {
            if self.last.take().is_some() || matches!(v.get(7), 1 | 3) {
                v.clear();
            }
            return route;
        };
        if self.last.as_ref() == Some(&frame) && self.owns_frame(v, &frame) {
            self.acknowledge(&mut route, v, screens, &frame);
            v.put(9, clock());
            return route;
        }
        route.pending = !positioning;
        let seq = v.get(4);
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
        v.put(7, if frame.preview { 3 } else { 1 });
        v.put(8, u32::from(frame.alpha));
        v.put(9, clock());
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
            strip: false,
            tiles,
            level: Severity::Normal,
            screens: &[],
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
    fn reuse_a_live_frame_for_placement_without_requesting_monitor_data() {
        let view = view();
        let mut publisher = Publisher::default();
        let c = GameOverlay {
            enabled: true,
            backend: "gamebar".into(),
            ..Default::default()
        };
        let tiles = [sample()];
        view.put(13, 2);
        let no_lock = || panic!("a current frame or strip cannot need another snapshot");
        let r = publisher.publish_view(
            &view,
            || 150,
            inputs(&c, &tiles),
            Transfer::Refresh,
            no_lock,
        );
        assert!(r.positioning);
        assert_eq!(view.get(7), 1);
        let seq = view.get(4);
        view.put(13, 3);
        view.put(11, seq);
        view.put(15, 3);
        let r = publisher.publish_view(
            &view,
            || 200,
            inputs(&c, &tiles),
            Transfer::Heartbeat,
            no_lock,
        );
        assert!(r.visible);
        assert_eq!(view.get(4), seq);
        view.put(13, 2);
        let strip = Output {
            strip: true,
            ..inputs(&c, &[])
        };
        let s = publisher.publish_view(&view, || 250, strip, Transfer::Refresh, no_lock);
        assert!(s.positioning);
        assert_eq!(view.get(7), 3);
        publisher.publish_view(
            &view,
            || 300,
            inputs(&c, &[]),
            Transfer::Refresh,
            || tiles.to_vec(),
        );
        assert_eq!(view.get(7), 3);
        view.put(13, 3);
        publisher.publish_view(&view, || 350, inputs(&c, &[]), Transfer::Heartbeat, no_lock);
        assert_eq!(view.get(7), 2);
    }

    #[test]
    fn idle_heartbeats_recheck_pins_geometry_and_display_without_rebuilding_the_editor() {
        let v = view();
        let mut publisher = Publisher::default();
        let c = GameOverlay {
            enabled: true,
            backend: "gamebar".into(),
            ..Default::default()
        };
        let tiles = [sample()];
        let screens = [screen("first", 0, 96), screen("second", -1920, 144)];
        let empty = || Output {
            screens: &screens,
            ..inputs(&c, &[])
        };
        let live = || Output {
            screens: &screens,
            ..inputs(&c, &tiles)
        };
        let stale = || panic!("no extra preview requested");
        v.put(13, 0);
        let inspected = publisher.publish_view(&v, || panic!(), empty(), Transfer::Inspect, stale);
        assert!(inspected.positioning && !inspected.visible);
        assert_eq!(v.get(4), 0);
        publisher.publish_view(&v, || 150, empty(), Transfer::Refresh, || tiles.to_vec());
        let seq = v.get(4);
        for time in 151..451 {
            let route = publisher.publish_view(&v, || time, empty(), Transfer::Heartbeat, stale);
            assert!(route.positioning && !route.visible);
            assert_eq!((v.get(4), v.get(9)), (seq, time));
        }
        v.put(3, 144);
        let mut fetched = false;
        publisher.publish_view(
            &v,
            || 500,
            empty(),
            Transfer::Heartbeat,
            || {
                fetched = true;
                tiles.to_vec()
            },
        );
        assert!(fetched);
        v.put(13, 3);
        let first = publisher.publish_view(&v, || 600, live(), Transfer::Heartbeat, stale);
        assert!(!first.visible && first.pending);
        let seq = v.get(4);
        v.put(11, seq);
        v.put(15, 3);
        for (i, id) in ["first", "second"].iter().enumerate() {
            v.put(14, display_id(id));
            let moved = publisher.publish_view(&v, || 700, live(), Transfer::Heartbeat, stale);
            assert_eq!(moved.display, Some(i));
            assert_eq!(v.get(4), seq);
        }
        v.put(4, 0);
        v.put(11, 0);
        let reset = publisher.publish_view(&v, || 800, live(), Transfer::Heartbeat, stale);
        assert!(!reset.visible && reset.pending);
        assert_eq!(v.get(4), 2);
        v.put(13, 1);
        assert!(
            !publisher
                .publish_view(&v, || 850, empty(), Transfer::Refresh, stale)
                .connected
        );
        v.put(13, 3);
        publisher.publish_view(&v, || 900, empty(), Transfer::Heartbeat, stale);
        assert_eq!(v.get(7), 2);
    }

    #[test]
    fn no_takeover_before_render_ack_and_foreground_preview_never_survives_pin() {
        let v = view();
        let mut p = Publisher::default();
        let c = GameOverlay::default();
        let tiles = [sample()];
        let visible = || inputs(&c, &tiles);
        let r = p.update(&v, || 100, inputs(&c, &[]), Some(&tiles));
        assert!(r.positioning && !r.visible);
        assert_eq!(v.get(7), 3);
        v.put(11, v.get(4));
        v.put(15, 1);
        assert!(!p.update(&v, || 101, visible(), None).visible);
        assert_eq!(v.get(7), 1);
        assert!(!p.update(&v, || 111, visible(), None).visible);
        v.put(11, v.get(4));
        let seq = v.get(4);
        assert!(p.update(&v, || 112, visible(), None).visible);
        assert_eq!(v.get(4), seq);
        assert_eq!(v.get(9), 112);
        v.put(4, 0);
        v.put(11, 0);
        assert!(!p.update(&v, || 120, visible(), None).visible);
        assert_eq!(v.get(4), 2);
        assert!(!p.update(&v, || 130, inputs(&c, &[]), None).visible);
        assert_eq!((v.get(5), v.get(6), v.get(7)), (0, 0, 2));
        // A pinned, blank widget can re-enter placement without a foreground
        // event. Keep its control channel live until the reader goes away.
        let idle = p.update(&v, || 131, inputs(&c, &[]), None);
        assert!(idle.connected && !idle.positioning && !idle.visible);
        v.put(13, 2);
        let reopened = p.update(&v, || 132, inputs(&c, &[]), Some(&tiles));
        assert!(reopened.positioning && !reopened.visible);
        assert_eq!(v.get(7), 3);
    }
    #[test]
    fn pinned_resident_keeps_pixels_when_game_bar_closes_or_focus_switches_screens() {
        let screens = [screen("first", 0, 144), screen("second", -1920, 96)];
        let v = view();
        v.put(14, display_id("second"));
        let mut publisher = Publisher::default();
        let c = GameOverlay {
            enabled: true,
            backend: "gamebar".into(),
            ..Default::default()
        };
        let tiles = [sample()];
        let output = || Output {
            screens: &screens,
            ..inputs(&c, &tiles)
        };
        v.put(13, 2);
        assert!(
            publisher
                .update(&v, || 100, output(), Some(&tiles))
                .positioning
        );
        assert_eq!(v.get(7), 1);
        let seq = v.get(4);
        v.put(11, seq);
        v.put(15, 1);
        v.put(13, 3);
        assert_eq!(
            publisher.update(&v, || 200, output(), None).display,
            Some(1)
        );
        assert_eq!(v.get(4), seq);
        assert_eq!(v.get(9), 200);
        for (value, expected) in [
            (0, None),
            (2, Some(true)),
            (4, Some(false)),
            (6, None),
            (7, None),
        ] {
            v.put(15, value);
            let route = publisher.update(&v, || 245, output(), None);
            assert_eq!(route.click_through, expected);
            assert!(!route.visible);
            assert_eq!(route.display, None);
        }
        for (value, expected) in [(1, None), (5, Some(false)), (3, Some(true))] {
            v.put(15, value);
            let route = publisher.update(&v, || 250, output(), None);
            assert_eq!(route.display, Some(1));
            assert_eq!(route.click_through, expected);
        }
        publisher.update(&v, || 300, inputs(&c, &[]), None);
        assert_eq!(v.get(7), 2);
    }

    #[test]
    fn pinned_monitor_and_independent_signals() {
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
        c.backend = "gamebar".into();
        c.edge_backend = "gamebar".into();
        let hud = view();
        hud.put(14, display_id("right"));
        let mut hp = Publisher::default();
        let hud_out = || Output {
            screens: &screens,
            ..inputs(&c, &tiles)
        };
        hp.update(&hud, || 100, hud_out(), None);
        let original = hud.get(4);
        hud.put(11, original);
        hud.put(15, 3);
        for targets in [None, Some(vec![]), Some(vec!["right".into()])] {
            let cfg = GameOverlay {
                edge_monitors: targets,
                ..c.clone()
            };
            let send = |level| Output {
                config: &cfg,
                strip: true,
                tiles: &tiles,
                level,
                screens: &screens,
            };
            let first = p.update(&v, || 100, send(Severity::Critical), None);
            assert!(first.pending && !first.visible);
            v.put(11, v.get(4));
            v.put(15, 3);
            let route = p.update(&v, || 150, send(Severity::Critical), None);
            assert_eq!((route.visible, route.display), (true, Some(0)));
            assert_eq!(v.get(8), 100);
            assert_eq!(hp.update(&hud, || 150, hud_out(), None).display, Some(1));
            assert_eq!(original, hud.get(4));
            p.update(&v, || 160, send(Severity::Normal), None);
            assert_eq!(v.get(7), 2);
        }
        v.put(13, 0);
        let guide = || Output {
            strip: true,
            ..inputs(&c, &[])
        };
        p.update(&v, || 170, guide(), Some(&[]));
        assert_eq!(v.get(7), 3);
        v.put(13, 3);
        p.update(&v, || 180, guide(), None);
        assert_eq!(v.get(7), 2);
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
                    let pic = Picture::strip(&c, Severity::Emergency, area, dpi, false).unwrap();
                    let hud = Picture::hud(&c, &tiles, area, dpi, false).unwrap();
                    assert!(hud.bar.is_none() && hud.frame.count() > 0);
                    assert!(hud.size.0 <= MAX_W && hud.size.1 <= MAX_H);
                    assert!(pic.bar.is_some() && pic.frame.count() == 0);
                    assert_eq!(pic.size, (w, h));
                    let bytes = pic.draw();
                    assert_eq!(bytes.len(), (pic.size.0 * pic.size.1 * 4) as usize);
                    assert!(bytes.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
                }
            }
        }
    }
    #[test]
    fn widget_preview_uses_the_same_fit_as_the_pinned_view() {
        let c = GameOverlay::default();
        let tiles = vec![sample(); 5];
        let area = Bounds {
            x: 0,
            y: 0,
            w: 96,
            h: 48,
        };
        let pic = Picture::hud(&c, &tiles, area, 144, false).unwrap();
        assert_eq!(pic.frame.count(), tiles.len());
        assert_eq!(
            preview_on(&c, &tiles, 144, area, None),
            Badge::preview_pixels(pic.size.0, pic.size.1, &pic.draw())
        );
    }
    #[test]
    fn stale_reader_clock_wrap_and_corrupt_bounds() {
        let v = view();
        assert!(v.alive(|| 110));
        assert!(!v.alive(|| 3000));
        v.put(10, 100);
        assert!(v.alive(|| {
            v.put(10, 101);
            100
        }));
        v.put(10, u32::MAX - 4);
        assert!(v.alive(|| 50));
        v.put(12, 0);
        assert!(!v.alive(|| 50));
        v.put(1, u32::MAX);
        v.put(2, 0);
        v.put(3, u32::MAX);
        v.put(4, u32::MAX);
        let mut p = Publisher::default();
        p.update(
            &v,
            || 10,
            inputs(&GameOverlay::default(), &[sample()]),
            None,
        );
        assert_eq!(v.get(4), 2);
        assert!(v.get(5) <= 1536 && v.get(6) <= 768);
    }
    #[test]
    fn profiles_and_widget_commands_are_closed_sets() {
        let legacy: GameOverlay = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.backend, "desktop");
        let old: GameOverlay =
            serde_json::from_str(r#"{"backend":"auto","enabled":true}"#).unwrap();
        assert!(old.enabled);
        assert_eq!(old.backend, "desktop");
        for backend in ["auto", "desktop", "gamebar", "other"] {
            let cfg = GameOverlay {
                backend: backend.into(),
                ..Default::default()
            };
            assert_eq!(cfg.valid(), matches!(backend, "desktop" | "gamebar"));
        }
        assert_eq!(channels().len(), 4);
        assert!(channels().iter().all(Option::is_some));
        assert_ne!(channels()[0], channels()[2]);
        assert_ne!(channels()[0], channels()[1]);
        assert!(standalone(
            "BigTiger.BatteryHubGameBarWidget_1.1.1.0_x64__j8zxvp9c2gpvg"
        ));
        for wrong in [
            "BigTiger.BatteryHubbyBigTiger_1.3.0.0_x64__j8zxvp9c2gpvg",
            "BigTiger.BatteryHub.GameBar_1.1.0.0_x64__n8aefmf1hrkhg",
            "BigTiger.BatteryHubGameBarWidget_1.1.1.0_x64__fake",
        ] {
            assert!(!standalone(wrong));
        }
        assert!(manage("untrusted").is_err());
    }
    #[test]
    fn store_routes_require_the_host_before_the_widget_and_only_open_known_products() {
        for xbox in [false, true] {
            for widget in [false, true] {
                assert_eq!(
                    store_product("xbox", xbox, widget),
                    (!xbox).then_some("9NZKPSTSNW4P")
                );
                assert_eq!(
                    store_product("install", xbox, widget),
                    (xbox && !widget).then_some("9PH2K2WKGSBD")
                );
                assert_eq!(
                    store_product("update", xbox, widget),
                    (xbox && widget).then_some("9PH2K2WKGSBD")
                );
                assert_eq!(store_product("check", xbox, widget), None);
                assert_eq!(store_product("install:other", xbox, widget), None);
            }
        }
        for product in [XBOX_PRODUCT, PRODUCT] {
            for (native, fails) in [(true, false), (false, false), (true, true)] {
                let mut opened = Vec::new();
                open_product(product, native, |url| {
                    opened.push(url.to_string());
                    if fails && url.starts_with("ms-") {
                        return Err(std::io::ErrorKind::NotFound.into());
                    }
                    Ok(())
                })
                .unwrap();
                let mut expected = Vec::new();
                if native {
                    expected.push(format!("ms-windows-store://pdp/?ProductId={product}"));
                }
                if !native || fails {
                    expected.push(format!("https://apps.microsoft.com/detail/{product}"));
                }
                assert_eq!(opened, expected);
            }
        }
    }
    #[test]
    #[ignore = "Reads this user's local Game Bar package registrations"]
    fn installed_widget() {
        let state = manage("check").unwrap();
        println!("Game Bar registration: {state:?}");
        assert_eq!(
            registered(XBOX).unwrap(),
            installed(XBOX).unwrap().is_some()
        );
        assert_eq!(
            registered(STORE_APP).unwrap(),
            installed(STORE_APP).unwrap().is_some()
        );
        assert!(!registered("BigTiger.NoSuchBatteryHubPackage_j8zxvp9c2gpvg").unwrap());
        assert!(state.ready);
    }
}
