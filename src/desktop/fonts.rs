//! Local typeface names for the card, tray and taskbar text editors.
//! Only names and style attributes cross IPC. No paths or font files.

use std::collections::BTreeSet;
use windows::{
    Win32::{
        Foundation::LPARAM,
        Graphics::{
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory, IDWriteGdiInterop,
            },
            Gdi::{
                CreateCompatibleDC, DEFAULT_CHARSET, DeleteDC, EnumFontFamiliesExW, LOGFONTW,
                TEXTMETRICW,
            },
        },
    },
    core::{BOOL, w},
};

unsafe extern "system" fn collect_family(
    face: *const LOGFONTW,
    _: *const TEXTMETRICW,
    _: u32,
    context: LPARAM,
) -> i32 {
    // SAFETY: EnumFontFamiliesExW passes the font for the lifetime of this
    // callback. The context is our live, exclusively borrowed set below.
    let (Some(font), Some(names)) = (unsafe { face.as_ref() }, unsafe {
        (context.0 as *mut BTreeSet<String>).as_mut()
    }) else {
        return 0;
    };
    if let Some(end) = font.lfFaceName.iter().position(|&c| c == 0)
        && let Ok(name) = String::from_utf16(&font.lfFaceName[..end])
    {
        // '@' variants are vertical aliases, not usable by horizontal labels.
        let name = name.trim();
        if !name.is_empty() && !name.starts_with('@') && !name.chars().any(char::is_control) {
            names.insert(name.to_owned());
        }
    }
    1
}

fn families() -> Vec<String> {
    let mut names = BTreeSet::<String>::new();
    let request = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    // SAFETY: The display-compatible DC belongs to this thread and is
    // released here. GDI calls collect_family synchronously and does not
    // retain the request or the context after enumeration returns.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if !dc.is_invalid() {
            EnumFontFamiliesExW(
                dc,
                &request,
                Some(collect_family),
                LPARAM(std::ptr::addr_of_mut!(names) as isize),
                0,
            );
            let _ = DeleteDC(dc);
        }
    }
    names.into_iter().collect()
}

#[derive(Debug, serde::Serialize)]
pub(super) struct Typeface {
    name: String,
    family: String,
    weight: i32,
    stretch: i32,
    italic: bool,
}

// GDI may expose a separate logical face per weight (e.g. "Segoe UI Light").
// WebView2 expects the DirectWrite family plus style attributes instead.
fn web_face(interop: &IDWriteGdiInterop, name: &str) -> Option<Typeface> {
    let mut request = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        lfWeight: 400,
        ..Default::default()
    };
    for (unit, c) in request.lfFaceName.iter_mut().zip(name.encode_utf16()) {
        *unit = c;
    }
    // SAFETY: the zero-terminated request and output buffers outlive each
    // synchronous call. The factory and its interfaces stay on this thread.
    unsafe {
        let font = interop.CreateFontFromLOGFONT(&request).ok()?;
        let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
        let (mut index, mut exists) = (0, BOOL::default());
        names
            .FindLocaleName(w!("en-us"), &mut index, &mut exists)
            .ok()?;
        if !exists.as_bool() {
            index = 0;
        }
        let len = names.GetStringLength(index).ok()? as usize;
        if !(1..=128).contains(&len) {
            return None;
        }
        let mut buf = [0; 129];
        names.GetString(index, &mut buf).ok()?;
        Some(Typeface {
            name: name.to_owned(),
            family: String::from_utf16(&buf[..len]).ok()?,
            weight: font.GetWeight().0,
            stretch: font.GetStretch().0,
            italic: font.GetStyle().0 != 0,
        })
    }
}

fn catalog() -> Vec<Typeface> {
    // SAFETY: the wrappers request the specified COM interface and manage
    // reference counts. Do not send DirectWrite objects to the UI thread.
    let interop = unsafe {
        DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)
            .and_then(|factory| factory.GetGdiInterop())
            .ok()
    };
    families()
        .into_iter()
        .map(|name| {
            interop
                .as_ref()
                .and_then(|api| web_face(api, &name))
                .unwrap_or_else(|| Typeface {
                    family: name.clone(),
                    name,
                    weight: 400,
                    stretch: 5,
                    italic: false,
                })
        })
        .collect()
}

#[tauri::command]
pub(super) async fn installed_fonts() -> Result<Vec<Typeface>, String> {
    tauri::async_runtime::spawn_blocking(catalog)
        .await
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_font_families_are_unique_and_fit_native_labels() {
        let faces = super::catalog();
        for face in &faces {
            assert!(!face.family.is_empty());
            assert!((1..=1000).contains(&face.weight));
            assert!((1..=9).contains(&face.stretch));
            if face.name == "Segoe UI Light" {
                assert_eq!(face.family, "Segoe UI");
                assert_eq!(face.weight, 300);
            }
        }
        let names: Vec<_> = faces.iter().map(|face| face.name.as_str()).collect();
        assert!(!names.is_empty());
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(names.iter().all(|name| {
            !name.is_empty()
                && !name.starts_with('@')
                && name.encode_utf16().count() < 32
                && !name.chars().any(char::is_control)
        }));
    }
}
