//! Windows owns the destination picker. The webview supplies only a profile or record ID.
use serde_json::{Value, json};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

pub(super) fn save(owner: *mut std::ffi::c_void, data: Value) -> Result<Value, String> {
    let input = if data["id"].is_string() {
        json!({"profile":batteryhub::hid::custom::command("export",data)?})
    } else {
        json!({"profile":data["profile"]})
    };
    let file = batteryhub::hid::custom::portable_profile(&input)?;
    let mut buffer = vec![0u16; 32768];
    for (dst, src) in buffer
        .iter_mut()
        .zip(file["filename"].as_str().unwrap().encode_utf16())
    {
        *dst = src;
    }
    let filter: Vec<u16> = "BatteryHub JSON (*.json)\0*.json\0\0"
        .encode_utf16()
        .collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrDefExt: windows_sys::w!("json"),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // All pointed-to storage lives until the blocking dialog returns.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(Value::Null),
            code => Err(format!("Windows 0x{code:X}")),
        };
    }
    let len = buffer
        .iter()
        .position(|c| *c == 0)
        .ok_or("请选择 JSON 文件")?;
    let path = PathBuf::from(OsString::from_wide(&buffer[..len]));
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return Err("请选择 JSON 文件".into());
    }
    std::fs::write(&path, file["json"].as_str().unwrap()).map_err(|e| e.to_string())?;
    Ok(json!(true))
}

// Windows file paste uses a DROPFILES header followed by a double-NUL UTF-16 list.
fn file_drop(path: &std::path::Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::DROPFILES;
    let mut bytes = vec![0u8; size_of::<DROPFILES>()];
    bytes[..4].copy_from_slice(&(size_of::<DROPFILES>() as u32).to_le_bytes());
    let flag = std::mem::offset_of!(DROPFILES, fWide);
    bytes[flag..flag + 4].copy_from_slice(&1i32.to_le_bytes());
    bytes.extend(
        path.as_os_str()
            .encode_wide()
            .chain([0, 0])
            .flat_map(u16::to_le_bytes),
    );
    bytes
}

fn clipboard_file(owner: *mut std::ffi::c_void, path: &std::path::Path) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    let bytes = file_drop(path);
    const CF_HDROP: u32 = 15;
    // SAFETY: the owner is the main window. Windows owns the movable allocation
    // only after a successful SetClipboardData. All other paths release it here.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if handle.is_null() {
            return false;
        }
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            GlobalFree(handle);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
        GlobalUnlock(handle);
        for _ in 0..6 {
            if OpenClipboard(owner) != 0 {
                let ok = EmptyClipboard() != 0 && !SetClipboardData(CF_HDROP, handle).is_null();
                CloseClipboard();
                if ok {
                    return true;
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        GlobalFree(handle);
    }
    false
}

pub(super) fn prepare_attachment(
    owner: *mut std::ffi::c_void,
    file: &Value,
) -> std::io::Result<bool> {
    use std::{fs, io::Write};
    let dir = std::env::temp_dir().join("BatteryHub-Share");
    fs::create_dir_all(&dir)?;
    for entry in fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name
            .strip_prefix("BatteryHub-")
            .and_then(|n| n.split_once('-'))
            .is_some_and(|(nonce, _)| {
                nonce.len() == 16 && nonce.bytes().all(|b| b.is_ascii_hexdigit())
            })
            && name.ends_with(".json")
            && entry.file_type().is_ok_and(|t| t.is_file())
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86400)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
    let nonce = getrandom::u64().map_err(|_| std::io::Error::other("Windows RNG"))?;
    let path = dir.join(format!(
        "BatteryHub-{nonce:016X}-{}",
        file["filename"]
            .as_str()
            .unwrap()
            .trim_start_matches("BatteryHub-")
    ));
    fs::File::create_new(&path)?.write_all(file["json"].as_str().unwrap().as_bytes())?;
    let copied = clipboard_file(owner, &path);
    if !copied {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()?;
    }
    Ok(copied)
}

#[test]
fn clipboard_attachment_uses_a_unicode_file_list() {
    let path = std::path::Path::new(r"C:\自定义设备\BatteryHub-1234-ABCD.json");
    let data = file_drop(path);
    assert_eq!(&data[0..4], &20u32.to_le_bytes());
    assert_eq!(&data[16..20], &1i32.to_le_bytes());
    let wide = data[20..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| u16::from_le_bytes(*s))
        .collect::<Vec<_>>();
    assert_eq!(
        String::from_utf16(&wide).unwrap(),
        format!("{}\0\0", path.display())
    );
}
