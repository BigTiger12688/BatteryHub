//! Optional local companion. The AppContainer owns the section. If there is
//! no visible reader we never render, allocate a section or start a timer.
use super::{Badge, Bounds, Frame, GameOverlay};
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
    System::{
        Memory::{FILE_MAP_READ, FILE_MAP_WRITE, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile},
        SystemInformation::GetTickCount,
    },
};

const MAX_W: i32 = 1536;
const MAX_H: i32 = 768;
const HEADER: usize = 64;
const CAPACITY: usize = HEADER + (MAX_W * MAX_H * 4) as usize;
const MAGIC: u32 = 0x42485731;

fn channel() -> Option<Vec<u16>> {
    let family = windows_sys::core::w!("BigTiger.BatteryHub.GameBar_n8aefmf1hrkhg");
    let mut sid = ptr::null_mut();
    let mut path = [0u16; 512];
    let mut used = 0;
    // SAFETY: family is NUL terminated. The SID belongs to this call and is
    // freed after asking Windows for this logon session's container path.
    unsafe {
        if DeriveAppContainerSidFromAppContainerName(family, &mut sid) < 0 {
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
    name.extend("\\BatteryHub.Hud.v1\0".encode_utf16());
    Some(name)
}

#[derive(Default)]
pub(super) struct Publisher {
    previous: Option<(Frame, u8)>,
    sequence: u32,
}

impl Publisher {
    pub(super) fn publish(&mut self, config: &GameOverlay, badges: &[Badge]) {
        if badges.is_empty() && self.previous.is_none() {
            return;
        }
        static NAME: OnceLock<Option<Vec<u16>>> = OnceLock::new();
        let Some(name) = NAME.get_or_init(channel) else {
            return;
        };
        // SAFETY: the name is terminated. Map the entire fixed size or fail.
        // No pointer survives this call, so closing a widget releases its RAM.
        unsafe {
            let access = FILE_MAP_WRITE | FILE_MAP_READ;
            let handle = OpenFileMappingW(access, 0, name.as_ptr());
            if handle.is_null() {
                self.previous = None;
                return;
            }
            let view = MapViewOfFile(handle, access, 0, 0, CAPACITY);
            CloseHandle(handle);
            if view.Value.is_null() {
                self.previous = None;
                return;
            }
            self.update(view.Value.cast(), GetTickCount(), config, badges);
            UnmapViewOfFile(view);
        }
    }

    // SAFETY: base must cover CAPACITY writable bytes aligned for AtomicU32.
    unsafe fn update(&mut self, base: *mut u8, now: u32, c: &GameOverlay, tiles: &[Badge]) {
        // Header offsets are shared with BatteryView.cs. Only the reader's
        // bounds, DPI, liveness and sequence are inputs. Never take a remote
        // length or offset when copying pixels into the section.
        let word = |index: usize| {
            debug_assert!(index < HEADER / 4);
            // SAFETY: header is aligned and all callers use constant indices.
            unsafe { AtomicU32::from_ptr(base.cast::<u32>().add(index)) }
        };
        let get = |i| word(i).load(SeqCst);
        let put = |i, v| word(i).store(v, SeqCst);
        if get(0) != MAGIC || now.wrapping_sub(get(10)) > 2500 {
            self.previous = None;
            return;
        }
        let dpi = get(3).clamp(96, 768);
        let area = Bounds {
            x: 0,
            y: 0,
            w: get(1).clamp(96, MAX_W as u32) as i32,
            h: get(2).clamp(48, MAX_H as u32) as i32,
        };
        let mut frame = Frame::build(c, tiles, dpi, area, false);
        // On a small pinned surface fit the complete set before scaling down.
        if !tiles.is_empty() && frame.as_ref().is_none_or(|f| f.count() < tiles.len()) {
            let full = Bounds {
                w: MAX_W,
                h: MAX_H,
                ..area
            };
            for density in [dpi, 96, 48] {
                let candidate = Frame::build(c, tiles, density, full, false);
                if candidate.as_ref().map(Frame::count) > frame.as_ref().map(Frame::count) {
                    frame = candidate;
                }
                if frame.as_ref().is_some_and(|f| f.count() == tiles.len()) {
                    break;
                }
            }
        }
        let seq = get(4);
        if seq == self.sequence
            && seq != 0
            && let Some(f) = &frame
            && self
                .previous
                .as_ref()
                .is_some_and(|(last, a)| last == f && *a == c.opacity)
        {
            put(9, now);
            return;
        }
        let next = (seq & !1).wrapping_add(2).max(2);
        let pixels = frame.as_ref().map(Frame::draw);
        put(4, next - 1);
        if let (Some(f), Some(bytes)) = (&frame, pixels) {
            let (w, h) = f.size;
            assert!((1..=MAX_W).contains(&w) && (1..=MAX_H).contains(&h));
            assert_eq!(bytes.len(), (w * h * 4) as usize);
            // SAFETY: bytes is an independent buffer, bounded by CAPACITY-HEADER.
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), base.add(HEADER), bytes.len());
            }
            put(5, w as u32);
            put(6, h as u32);
            put(7, 1);
            put(8, u32::from(c.opacity));
        } else {
            put(5, 0);
            put(6, 0);
            put(7, 2);
        }
        put(9, now);
        put(4, next);
        self.sequence = next;
        self.previous = frame.map(|f| (f, c.opacity));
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
    fn update(p: &mut Publisher, section: &mut [u32], time: u32, tiles: &[Badge]) {
        assert_eq!(section.len() * 4, CAPACITY);
        // SAFETY: aligned test allocation with the complete protocol capacity.
        unsafe {
            p.update(
                section.as_mut_ptr().cast(),
                time,
                &GameOverlay::default(),
                tiles,
            );
        }
    }
    #[test]
    fn unchanged_pixels_heartbeat_then_hide_and_reopen() {
        let mut mem = vec![0u32; CAPACITY / 4];
        mem[..4].copy_from_slice(&[MAGIC, 320, 140, 96]);
        mem[10] = 100;
        let mut p = Publisher::default();
        let tiles = [sample()];
        update(&mut p, &mut mem, 200, &tiles);
        assert_eq!((mem[4], mem[7], mem[9]), (2, 1, 200));
        let f = &p.previous.as_ref().unwrap().0;
        assert_eq!(f.size, (mem[5] as i32, mem[6] as i32));
        let expected = f.draw();
        assert!(expected.iter().any(|&b| b != 0));
        assert!(
            expected
                .chunks_exact(4)
                .zip(&mem[16..])
                .all(|(a, b)| a == b.to_le_bytes())
        );
        update(&mut p, &mut mem, 1100, &tiles);
        assert_eq!((mem[4], mem[9]), (2, 1100));
        mem[4] = 0;
        mem[16..].fill(0);
        update(&mut p, &mut mem, 1200, &tiles);
        assert!(mem[16..].iter().any(|&v| v != 0));
        update(&mut p, &mut mem, 1250, &[]);
        assert_eq!(&mem[4..8], &[4, 0, 0, 2]);
        update(&mut p, &mut mem, 1350, &tiles);
        assert_eq!((mem[4], mem[7]), (6, 1));
    }
    #[test]
    fn stale_or_bad_headers_do_not_publish_and_clock_wrap_is_safe() {
        let mut mem = vec![0u32; CAPACITY / 4];
        let mut p = Publisher::default();
        let tiles = vec![sample(); 4];
        update(&mut p, &mut mem, 100, &tiles);
        assert_eq!(mem[4], 0);
        mem[..5].copy_from_slice(&[MAGIC, 0, u32::MAX, 0, u32::MAX]);
        update(&mut p, &mut mem, 3100, &tiles);
        assert_eq!(mem[4], u32::MAX);
        mem[10] = u32::MAX - 50;
        update(&mut p, &mut mem, 70, &tiles);
        assert_eq!(mem[4], 2);
        assert_eq!(p.previous.unwrap().0.count(), tiles.len());
        assert!(mem[5] <= MAX_W as u32 && mem[6] <= MAX_H as u32);
    }
    #[test]
    fn resolves_only_the_companion_container() {
        let path = String::from_utf16(&channel().unwrap()).unwrap();
        assert!(path.starts_with("AppContainerNamedObjects\\S-1-15-2-"));
        assert!(path.ends_with("\\BatteryHub.Hud.v1\0"));
    }
}
