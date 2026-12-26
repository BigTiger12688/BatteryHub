//! Drive the real Windows Open dialog on a non-interactive desktop. Never use
//! the clipboard, synthetic system input, or a user's files or sound device.
use super::pick_audio;
use std::{
    cell::{Cell, RefCell},
    fs,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW,
        DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, SetThreadDesktop,
    },
    UI::{
        Controls::{cmb13, edt1},
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, FindWindowExW, GW_OWNER, GetDlgItem,
            GetLastActivePopup, GetWindow, IDCANCEL, IDOK, IsWindowVisible, KillTimer,
            PostMessageW, SetTimer, SetWindowTextW, WM_COMMAND, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

thread_local! {
    static FILE: RefCell<Option<Vec<u16>>> = const { RefCell::new(None) };
    static CLICKED: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn choose(owner: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: only act on the visible popup owned by this thread's private
    // test window. The filename stays alive until SetWindowTextW returns.
    unsafe {
        let dialog = GetLastActivePopup(owner);
        if dialog.is_null() || GetWindow(dialog, GW_OWNER) != owner || IsWindowVisible(dialog) == 0
        {
            return;
        }
        let id = FILE.with_borrow(|file| {
            let Some(file) = file else { return IDCANCEL };
            let combo = GetDlgItem(dialog, cmb13 as i32);
            let mut edit = GetDlgItem(dialog, edt1 as i32);
            if !combo.is_null() {
                let child =
                    FindWindowExW(combo, null_mut(), windows_sys::core::w!("ComboBox"), null());
                if !child.is_null() {
                    edit = FindWindowExW(child, null_mut(), windows_sys::core::w!("Edit"), null());
                }
            }
            if edit.is_null() {
                // The modern Save dialog nests its filename Edit inside DirectUI.
                // Look only among descendants of our isolated, owned dialog.
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    EnumChildWindows, GetClassNameW, GetDlgCtrlID,
                };
                unsafe extern "system" fn filename(child: HWND, state: isize) -> i32 {
                    // SAFETY: the enumeration is synchronous; state points to
                    // this caller's live HWND variable for its entire duration.
                    unsafe {
                        let mut class = [0u16; 16];
                        if GetDlgCtrlID(child) == 1001
                            && IsWindowVisible(child) != 0
                            && GetClassNameW(child, class.as_mut_ptr(), 16) == 4
                            && class[..4].iter().copied().eq("Edit".encode_utf16())
                        {
                            *(state as *mut HWND) = child;
                            return 0;
                        }
                        1
                    }
                }
                EnumChildWindows(dialog, Some(filename), (&mut edit as *mut HWND) as isize);
            }
            if edit.is_null() || SetWindowTextW(edit, file.as_ptr()) == 0 {
                return 0;
            }
            IDOK
        });
        let button = GetDlgItem(dialog, id);
        if id != 0
            && !button.is_null()
            && PostMessageW(dialog, WM_COMMAND, id as usize, button as isize) != 0
        {
            KillTimer(owner, timer);
            CLICKED.set(true);
        }
    }
}

fn drive<T: std::fmt::Debug>(
    owner: HWND,
    path: Option<&Path>,
    show: impl FnOnce(HWND) -> Result<T, String>,
) -> T {
    FILE.replace(path.map(|path| path.as_os_str().encode_wide().chain([0]).collect()));
    CLICKED.set(false);
    // SAFETY: this test owns the window and runs its modal loop on this same thread.
    assert_ne!(unsafe { SetTimer(owner, 7, 200, Some(choose)) }, 0);
    let result = show(owner);
    unsafe {
        KillTimer(owner, 7);
    }
    assert!(
        CLICKED.get(),
        "picker returned without a button press: {result:?}"
    );
    result.unwrap()
}

fn isolated(test: impl FnOnce(HWND, &Path) + Send + 'static) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let id = format!("BatteryHubSoundTest-{}-{stamp}", std::process::id());
    let name: Vec<_> = id.encode_utf16().chain([0]).collect();
    let access =
        DESKTOP_CREATEMENU | DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
    // SAFETY: name is NUL terminated and no switch permission is requested.
    let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null()) };
    assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
    let handle = desktop as usize;
    let folder = std::env::temp_dir().join(id);
    fs::create_dir(&folder).unwrap();
    let (tx, rx) = mpsc::channel();
    let dir = folder.clone();
    let worker = thread::spawn(move || {
        // SAFETY: no window is created before switching this worker to the
        // isolated desktop. The desktop handle remains open until it exits.
        unsafe {
            assert_ne!(SetThreadDesktop(handle as _), 0);
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows_sys::core::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                100,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!owner.is_null());
            test(owner, &dir);
            DestroyWindow(owner);
            let _ = tx.send(());
        }
    });
    let result = rx.recv_timeout(Duration::from_secs(25));
    fs::remove_dir(folder).unwrap();
    assert!(
        !matches!(result, Err(mpsc::RecvTimeoutError::Timeout)),
        "isolated file picker timed out"
    );
    let done = worker.join();
    // SAFETY: the thread using the desktop has finished.
    unsafe {
        CloseDesktop(desktop);
    }
    done.unwrap();
    result.unwrap();
}

#[test]
#[ignore = "requires a Windows session that can create an isolated desktop"]
fn native_audio_picker_returns_utf8_basename_bytes_and_empty_on_cancel() {
    isolated(|owner, folder| {
        let filename = "低电量 提醒.wav";
        let path = folder.join(filename);
        let bytes = b"RIFF\0\0\0\0WAVE\xff\0";
        fs::write(&path, bytes).unwrap();
        let selected = drive(owner, Some(&path), pick_audio);
        let cancelled = drive(owner, None, pick_audio);
        fs::remove_file(path).unwrap();
        let len = u16::from_le_bytes(selected[..2].try_into().unwrap()) as usize;
        assert_eq!(&selected[2..2 + len], filename.as_bytes());
        assert_eq!(&selected[2 + len..], bytes);
        assert!(cancelled.is_empty());
    })
}

#[test]
#[ignore = "requires a Windows session that can create an isolated desktop"]
fn native_mask_picker_retains_original_transparency_and_handles_cancel() {
    use crate::desktop::card_media::{Store, pick};
    isolated(|owner, folder| {
        let path = folder.join("轮廓 图形.SVG");
        let bytes=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 10"><circle cx="6" cy="5" r="4" fill-opacity=".5"/></svg>"#;
        fs::write(&path, bytes).unwrap();
        let store = Store::new(true);
        let choose = |hwnd| pick(hwnd, "mask", &store).map_err(str::to_owned);
        let asset = drive(owner, Some(&path), choose).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(asset.mime, "image/svg+xml");
        assert_eq!(store.load(&asset.id).unwrap(), bytes);
        assert!(drive(owner, None, choose).is_none());
    })
}

#[test]
#[ignore = "requires a Windows session that can create an isolated desktop"]
fn native_design_picker_saves_and_opens_with_owner_and_cancels_both_dialogs() {
    use crate::desktop::design_files::{open_dialog, save_dialog};
    isolated(|owner, folder| {
        let path = folder.join("主题 设计.json");
        let text = r#"{"format":"BatteryHub.Design","version":1,"kind":"card-overview","data":{},"assets":[]}"#;
        let save = |hwnd| save_dialog(hwnd, "card-overview", text);
        assert!(drive(owner, Some(&path), save));
        assert_eq!(
            drive(owner, Some(&path), open_dialog).as_deref(),
            Some(text)
        );
        assert!(!drive(owner, None, save));
        assert_eq!(drive(owner, None, open_dialog), None);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::remove_file(path).unwrap();
    })
}
