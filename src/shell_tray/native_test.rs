//! Exercise the actual Windows menu's nested message loop, without switching
//! desktops, moving the pointer or sending input to any other application.
use super::*;
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
};
use windows_sys::Win32::{
    System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW,
        DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, SetThreadDesktop,
    },
    UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, EndMenu,
        MF_STRING, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN, TrackPopupMenu, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

thread_local! {
    static PREVIEW: Cell<HWND> = const { Cell::new(null_mut()) };
    static SUPPRESSED: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn dismiss(owner: HWND, _: u32, id: usize, _: u32) {
    // No assertions or unwinding through the Windows callback.
    unsafe {
        KillTimer(owner, id);
        // Simulate a queued preview request that reaches the window directly
        // while Windows is still running the native popup's message pump.
        present(PREVIEW.get(), PANEL.get(), false);
        let blocked = PANEL.get().popup == Popup::Menu
            && IsWindowVisible(PREVIEW.get()) == 0
            && ACTIVE_TIMER.get() == 0;
        let dismissed = EndMenu() != 0;
        SUPPRESSED.set(blocked && dismissed);
    }
}

fn exercise_menu() {
    // SAFETY: all windows, menu handles and timers belong to this private
    // desktop thread, and are destroyed before it exits.
    unsafe {
        let window = || {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::core::w!("STATIC"),
                null(),
                WS_POPUP,
                30,
                40,
                96,
                48,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            hwnd
        };
        let owner = window();
        let preview = window();
        PREVIEW.set(preview);
        let menu = CreatePopupMenu();
        assert!(!menu.is_null());
        assert_ne!(
            AppendMenuW(menu, MF_STRING, 1, windows_sys::core::w!("Cancel")),
            0
        );
        let icon = Bounds {
            left: 130,
            top: 130,
            right: 154,
            bottom: 154,
        };
        // Dismiss, keep pinned, pin, unpin and exit from a pinned list.
        for (pinned, selection) in [
            (false, Some(false)),
            (true, Some(true)),
            (false, Some(true)),
            (true, Some(false)),
            (true, None),
        ] {
            PANEL.set(Panel {
                popup: Popup::Ready,
                pinned,
                ..PANEL.get()
            });
            ShowWindow(preview, SW_SHOWNOACTIVATE);
            assert_ne!(IsWindowVisible(preview), 0);
            assert!(start_timer(preview));
            let old = ACTIVE_TIMER.get();
            SUPPRESSED.set(false);
            assert_ne!(SetTimer(owner, 420, 40, Some(dismiss)), 0);
            track_menu(
                || Some(preview),
                icon,
                || {
                    TrackPopupMenu(menu, TPM_BOTTOMALIGN, 130, 130, 0, owner, null());
                    if selection.is_none() {
                        PANEL.set(Panel {
                            popup: Popup::Exiting,
                            ..PANEL.get()
                        });
                    }
                },
            );
            assert!(
                SUPPRESSED.get(),
                "preview not suppressed within native menu"
            );
            let Some(pinned_after) = selection else {
                assert_eq!(PANEL.get().popup, Popup::Exiting);
                assert_eq!(ACTIVE_TIMER.get(), 0);
                assert_eq!(IsWindowVisible(preview), 0);
                continue;
            };
            let closing = Popup::Closing {
                preserve_pin: pinned,
            };
            assert_eq!(PANEL.get().popup, closing);
            PANEL.set(Panel {
                pinned: pinned_after,
                ..PANEL.get()
            });
            let current = ACTIVE_TIMER.get();
            assert_ne!(current, 0);
            assert_ne!(old, current);
            check_pointer(preview, 0, old, 0);
            assert_eq!(PANEL.get().popup, closing);
            assert_eq!(IsWindowVisible(preview), 0);
            check_pointer(preview, 0, current, 0);
            assert_eq!(IsWindowVisible(preview) != 0, pinned_after);
            stop_timer(preview);
        }
        DestroyMenu(menu);
        DestroyWindow(preview);
        DestroyWindow(owner);
    }
}

#[test]
#[ignore = "requires a Windows session that can create an isolated desktop"]
fn track_popup_menu_blocks_preview_until_dismissal() {
    let name: Vec<_> = format!("BatteryHubTrayTest-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    let access =
        DESKTOP_CREATEMENU | DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
    // SAFETY: name is NUL terminated. No switch permission is requested.
    let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null()) };
    assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
    let handle = desktop as usize;
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        // SAFETY: the test keeps the desktop open until this thread exits.
        assert_ne!(unsafe { SetThreadDesktop(handle as _) }, 0);
        exercise_menu();
        let _ = tx.send(());
    });
    assert_ne!(
        rx.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    let result = worker.join();
    // SAFETY: the thread using the desktop has now finished.
    unsafe {
        CloseDesktop(desktop);
    }
    result.unwrap();
}
