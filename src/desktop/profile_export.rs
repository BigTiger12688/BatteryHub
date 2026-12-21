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
