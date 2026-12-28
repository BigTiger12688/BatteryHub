//! Local-only, content-addressed artwork. Layouts and snapshots refer to the
//! digest, never the path or a base64 copy of the source.
use quick_xml::{Reader, XmlVersion, events::Event};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::{Emitter, Manager, WebviewWindow};
use windows_sys::Win32::{
    Foundation::HWND,
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT},
    UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_EXPLORER,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
};

pub(super) const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_SVG: usize = 1024 * 1024;
const INVALID: &str = "media_invalid";
const SIZE: &str = "media_size";
const MISSING: &str = "media_missing";
const WRITE: &str = "media_write";
const PICKER: &str = "media_picker";

#[derive(serde::Deserialize, serde::Serialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Asset {
    pub(super) id: String,
    pub(super) mime: String,
}

// Each popup has its own object-URL cache. Only notify existing windows,
// without sending file paths or image bytes through events.
pub(super) fn notify_popups(window: &WebviewWindow, assets: &[Asset]) {
    if assets.is_empty() {
        return;
    }
    for label in ["hover", "quick"] {
        if let Some(popup) = window.get_webview_window(label) {
            let _ = popup.emit_to(label, "studio-media-restored", assets);
        }
    }
}

pub(super) enum Store {
    Local(PathBuf),
    Demo(Mutex<HashMap<String, Vec<u8>>>),
}

pub(super) fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| MISSING)?;
    let meta = file.metadata().map_err(|_| MISSING)?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(INVALID);
    }
    if meta.len() == 0 || meta.len() > limit as u64 {
        return Err(SIZE);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| MISSING)?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(SIZE);
    }
    Ok(bytes)
}

fn directory(root: &Path) -> bool {
    fs::symlink_metadata(root)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

impl Store {
    pub(super) fn new(demo: bool) -> Self {
        if demo {
            Self::Demo(Mutex::default())
        } else {
            Self::Local(batteryhub::monitor::data_dir().join("card-media"))
        }
    }

    fn save(&self, kind: &str, path: &Path) -> Result<Asset, &'static str> {
        let bytes = read(path, file_limit(kind, path))?;
        let mime = validate(kind, path, &bytes)?;
        let id = digest(&bytes);
        self.store(&id, bytes, true)?;
        Ok(Asset {
            id,
            mime: mime.to_owned(),
        })
    }

    fn store(&self, id: &str, bytes: Vec<u8>, repair: bool) -> Result<(), &'static str> {
        match self {
            Self::Demo(memory) => {
                let mut files = memory.lock().unwrap_or_else(|e| e.into_inner());
                if !files.contains_key(id) {
                    if files.values().map(Vec::len).sum::<usize>() + bytes.len() > 64 * 1024 * 1024
                    {
                        return Err(SIZE);
                    }
                    files.insert(id.to_owned(), bytes);
                }
            }
            Self::Local(root) => {
                fs::create_dir_all(root).map_err(|_| WRITE)?;
                if !directory(root) {
                    return Err(WRITE);
                }
                let dest = root.join(id);
                if !read(&dest, MAX_IMAGE).is_ok_and(|old| old == bytes) {
                    // A crash must not leave a partial file under a valid ID.
                    static NEXT: AtomicU64 = AtomicU64::new(0);
                    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
                    let tmp = root.join(format!("{id}.{}.{seq}.tmp", std::process::id()));
                    let mut file = File::create_new(&tmp).map_err(|_| WRITE)?;
                    let saved = file.write_all(&bytes).and_then(|_| file.sync_all());
                    drop(file);
                    let publish = || {
                        if repair {
                            return fs::rename(&tmp, &dest);
                        }
                        // A design file must never replace existing local artwork,
                        // including a damaged file or a racing concurrent import.
                        use std::os::windows::ffi::OsStrExt;
                        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
                        let wide =
                            |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
                        // SAFETY: both paths are NUL-terminated and live through the call.
                        if unsafe { MoveFileW(wide(&tmp).as_ptr(), wide(&dest).as_ptr()) } == 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        Ok(())
                    };
                    if saved.and_then(|_| publish()).is_err() {
                        let _ = fs::remove_file(tmp);
                        return Err(WRITE);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn restore(&self, bytes: Vec<u8>) -> Result<(), &'static str> {
        self.store(&digest(&bytes), bytes, false)
    }

    pub(super) fn load(&self, id: &str) -> Result<Vec<u8>, &'static str> {
        if id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(INVALID);
        }
        match self {
            Self::Demo(memory) => memory
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(id)
                .cloned()
                .ok_or(MISSING),
            Self::Local(root) if directory(root) => {
                let data = read(&root.join(id), MAX_IMAGE)?;
                if digest(&data) != id {
                    return Err(INVALID);
                }
                Ok(data)
            }
            _ => Err(MISSING),
        }
    }
}

// Validate content with the same type-specific rules as the manual picker.
// Names are fixed locally; a design file can never supply a path.
pub(super) fn validate_design(
    mime: &str,
    bytes: &[u8],
    static_only: bool,
) -> Result<(), &'static str> {
    let (kind, name) = match mime {
        "image/png" => ("image", "media.png"),
        "image/jpeg" => ("image", "media.jpg"),
        "image/webp" => ("image", "media.webp"),
        "image/gif" => ("gif", "media.gif"),
        "image/svg+xml" => ("svg", "media.svg"),
        _ => return Err(INVALID),
    };
    validate(
        if static_only { "mask" } else { kind },
        Path::new(name),
        bytes,
    )
    .map(|_| ())
}

fn file_limit(kind: &str, path: &Path) -> usize {
    if kind == "svg"
        || (kind == "mask"
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("svg")))
    {
        MAX_SVG
    } else {
        MAX_IMAGE
    }
}

// Reject outsize image canvases before asking WebView2 to decode a frame.
// The UI checks full codec support with img.decode() before adding the layer.
fn validate(kind: &str, path: &Path, data: &[u8]) -> Result<&'static str, &'static str> {
    if data.len() > file_limit(kind, path) {
        return Err(SIZE);
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(INVALID)?
        .to_ascii_lowercase();
    let (mime, w, h) = match (kind, ext.as_str()) {
        ("svg" | "mask", "svg") if svg(data) => return Ok("image/svg+xml"),
        ("image" | "mask", "png")
            if data.len() >= 45
                && data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && data.ends_with(b"IEND\xaeB\x60\x82")
                && (kind != "mask" || static_png(data)) =>
        {
            (
                "image/png",
                u32::from_be_bytes(data[16..20].try_into().unwrap()),
                u32::from_be_bytes(data[20..24].try_into().unwrap()),
            )
        }
        ("image" | "mask", "jpeg" | "jpg") => {
            let (w, h) = jpeg(data).ok_or(INVALID)?;
            ("image/jpeg", w, h)
        }
        ("image" | "mask", "webp") => {
            let (w, h) = webp(data).ok_or(INVALID)?;
            // WebP extended header bit 1 marks an animated canvas.
            if kind == "mask" && &data[12..16] == b"VP8X" && data[20] & 0x02 != 0 {
                return Err(INVALID);
            }
            ("image/webp", w, h)
        }
        ("gif", "gif")
            if data.len() >= 26
                && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"))
                && data[13..].contains(&0x2c)
                && data.last() == Some(&0x3b) =>
        {
            ("image/gif", le16(&data[6..]), le16(&data[8..]))
        }
        _ => return Err(INVALID),
    };
    if w == 0 || h == 0 {
        return Err(INVALID);
    }
    if w > 16384 || h > 16384 || w * h > 32 * 1024 * 1024 {
        return Err(SIZE);
    }
    Ok(mime)
}

// An outline must not depend on which frame happens to be decoded.
// Inspect chunk names only: compressed pixel data may contain "acTL".
fn static_png(data: &[u8]) -> bool {
    let mut rest = &data[8..];
    while rest.len() >= 12 {
        let size = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        match &rest[4..8] {
            b"acTL" | b"fcTL" | b"fdAT" => return false,
            b"IEND" => return size == 0 && rest.len() == 12,
            _ => {}
        }
        if size > rest.len() - 12 {
            return false;
        }
        rest = &rest[12 + size..];
    }
    false
}

fn le16(s: &[u8]) -> u32 {
    u32::from(u16::from_le_bytes([s[0], s[1]]))
}
fn webp(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 25
        || !data.starts_with(b"RIFF")
        || &data[8..12] != b"WEBP"
        || u32::from_le_bytes(data[4..8].try_into().ok()?) as usize != data.len() - 8
    {
        return None;
    }
    let size = u32::from_le_bytes(data[16..20].try_into().ok()?) as usize;
    let p = data.get(20..)?.get(..size)?;
    match &data[12..16] {
        b"VP8X" if p.len() == 10 => {
            let le24 = |s: &[u8]| le16(s) | (u32::from(s[2]) << 16);
            Some((le24(&p[4..]) + 1, le24(&p[7..]) + 1))
        }
        b"VP8L" if p.len() >= 5 && p[0] == 0x2f => {
            let size = u32::from_le_bytes(p[1..5].try_into().ok()?);
            Some(((size & 0x3fff) + 1, ((size >> 14) & 0x3fff) + 1))
        }
        b"VP8 " if p.len() >= 10 && p[3..6] == [0x9d, 1, 0x2a] => {
            Some((le16(&p[6..]) & 0x3fff, le16(&p[8..]) & 0x3fff))
        }
        _ => None,
    }
}

fn jpeg(data: &[u8]) -> Option<(u32, u32)> {
    let mut rest = data
        .strip_prefix(&[0xff, 0xd8])?
        .strip_suffix(&[0xff, 0xd9])?;
    while let Some((&0xff, _)) = rest.split_first() {
        while rest.first() == Some(&0xff) {
            rest = &rest[1..];
        }
        let (&marker, body) = rest.split_first()?;
        let len = u16::from_be_bytes(body.get(..2)?.try_into().ok()?) as usize;
        if len < 2 {
            return None;
        }
        let chunk = body.get(..len)?;
        if matches!(marker,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
            let be = |s: &[u8]| u32::from(u16::from_be_bytes([s[0], s[1]]));
            return (len >= 8).then(|| (be(&chunk[5..]), be(&chunk[3..])));
        }
        if marker == 0xda {
            return None;
        }
        rest = body.get(len..)?;
    }
    None
}

// The renderer uses these only as <img> sources. Independently restrict SVG
// to static local artwork, allowing fragment references for masks/gradients.
fn local_css(value: &str) -> bool {
    let text = value.to_ascii_lowercase();
    if text.contains(['\\', '@', '\0']) || text.contains("/*") || text.contains("image-set(") {
        return false;
    }
    let mut rest = text.as_str();
    while let Some((_, tail)) = rest.split_once("url") {
        rest = tail.trim_start();
        if let Some(call) = rest.strip_prefix('(') {
            let Some((target, tail)) = call.split_once(')') else {
                return false;
            };
            if !target.trim().trim_matches(['\'', '"']).starts_with('#') {
                return false;
            }
            rest = tail;
        }
    }
    true
}

fn svg(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    if text.contains('\0') {
        return false;
    }
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().check_comments = true;
    let mut root = false;
    let mut decl = false;
    let mut depth = 0;
    let mut css = None::<String>;
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                if css.is_some() || depth >= 128 {
                    return false;
                }
                let name = tag.local_name().as_ref().to_ascii_lowercase();
                if depth == 0 {
                    if root || tag.local_name().as_ref() != "svg" {
                        return false;
                    }
                    root = true;
                }
                if matches!(
                    name.as_str(),
                    "script"
                        | "foreignobject"
                        | "iframe"
                        | "object"
                        | "embed"
                        | "animate"
                        | "animatecolor"
                        | "animatemotion"
                        | "animatetransform"
                        | "set"
                        | "discard"
                        | "audio"
                        | "video"
                        | "link"
                        | "handler"
                ) {
                    return false;
                }
                if name == "style" {
                    css = Some(String::new());
                }
                for attr in tag.attributes() {
                    let Ok(attr) = attr else { return false };
                    let key = attr.key.local_name().as_ref().to_ascii_lowercase();
                    let Ok(value) = attr.normalized_value(XmlVersion::Implicit1_0) else {
                        return false;
                    };
                    if key.starts_with("on")
                        || matches!(key.as_str(), "base" | "src")
                        || (key == "href" && !value.trim().starts_with('#'))
                    {
                        return false;
                    }
                    if matches!(
                        key.as_str(),
                        "style"
                            | "fill"
                            | "stroke"
                            | "mask"
                            | "clip-path"
                            | "filter"
                            | "cursor"
                            | "marker"
                            | "marker-start"
                            | "marker-mid"
                            | "marker-end"
                    ) && !local_css(&value)
                    {
                        return false;
                    }
                    if depth == 0
                        && attr.key.as_ref() == "xmlns"
                        && value != "http://www.w3.org/2000/svg"
                    {
                        return false;
                    }
                }
                depth += 1;
            }
            Ok(Event::End(_)) if depth > 0 => {
                if css.take().is_some_and(|s| !local_css(&s)) {
                    return false;
                }
                depth -= 1;
            }
            Ok(Event::Text(text)) => {
                if depth == 0 && !text.trim().is_empty() {
                    return false;
                }
                if let Some(css) = &mut css {
                    css.push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Ok(Event::CData(text)) if depth > 0 => {
                if let Some(css) = &mut css {
                    css.push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Ok(Event::GeneralRef(r))
                if depth > 0
                    && css.is_none()
                    && (matches!(r.as_ref(), "lt" | "gt" | "amp" | "quot" | "apos")
                        || matches!(r.resolve_char_ref(), Ok(Some(_)))) => {}
            Ok(Event::Decl(d)) if !decl && !root => {
                if d.version().is_err()
                    || d.encoding()
                        .is_some_and(|enc| !enc.is_ok_and(|s| s.eq_ignore_ascii_case("utf-8")))
                {
                    return false;
                }
                decl = true;
            }
            Ok(Event::Comment(_)) => {}
            Ok(Event::Eof) => return root && depth == 0,
            _ => return false,
        }
    }
}

pub(super) fn pick(owner: HWND, kind: &str, store: &Store) -> Result<Option<Asset>, &'static str> {
    let filter = match kind {
        "image" => "PNG, JPEG, WebP\0*.png;*.jpg;*.jpeg;*.webp\0\0",
        "mask" => "PNG, JPEG, WebP, SVG\0*.png;*.jpg;*.jpeg;*.webp;*.svg\0\0",
        "gif" => "GIF\0*.gif\0\0",
        "svg" => "SVG\0*.svg\0\0",
        _ => return Err(INVALID),
    };
    pick_file(owner, filter)?
        .map(|path| store.save(kind, &path))
        .transpose()
}

pub(super) fn pick_file(owner: HWND, filter: &str) -> Result<Option<PathBuf>, &'static str> {
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut file = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // SAFETY: both UTF-16 buffers and the owner outlive the modal dialog.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            _ => Err(PICKER),
        };
    }
    let end = file.iter().position(|c| *c == 0).ok_or(PICKER)?;
    Ok(Some(std::ffi::OsString::from_wide(&file[..end]).into()))
}

#[tauri::command]
pub(super) async fn pick_card_media(
    window: WebviewWindow,
    kind: String,
) -> Result<Option<Asset>, String> {
    if window.label() != "main" {
        return Err(INVALID.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let owner = window.hwnd().map_err(|_| PICKER)?;
        let asset = pick(owner.0, &kind, &window.state::<Store>())?;
        notify_popups(&window, asset.as_slice());
        Ok::<_, String>(asset)
    })
    .await
    .map_err(|_| PICKER)?
}

#[tauri::command]
pub(super) async fn card_media_bytes(
    window: WebviewWindow,
    id: String,
) -> Result<tauri::ipc::Response, String> {
    if !matches!(window.label(), "main" | "hover" | "quick") {
        return Err(INVALID.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<Store>()
            .load(&id)
            .map(tauri::ipc::Response::new)
            .map_err(str::to_owned)
    })
    .await
    .map_err(|_| MISSING)?
}

#[cfg(test)]
mod tests {
    use super::*;
    const SVG: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
        <svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
          <defs><linearGradient id="g"><stop stop-color="blue"/></linearGradient></defs>
          <style><![CDATA[rect {fill: url('#g')}]]></style>
          <rect id="box" width="8" height="8" mask="url(#m)"/><use href="#box"/>
          <title>电池 &amp; 设备</title></svg>"##;
    const GIF: &[u8] =
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

    #[test]
    fn assets_are_deduplicated_persisted_and_verified_without_exporting_paths() {
        let root = std::env::temp_dir().join(format!(
            "batteryhub-media-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let dir = root.join("card-media");
        let source = root.join("电池 图案.SVG");
        fs::write(&source, SVG).unwrap();
        let demo = Store::new(true);
        let asset = demo.save("mask", &source).unwrap();
        assert_eq!(demo.save("svg", &source).unwrap().id, asset.id);
        assert_eq!(asset.id, digest(SVG.as_bytes()));
        assert_eq!(asset.mime, "image/svg+xml");
        assert_eq!(demo.load(&asset.id).unwrap(), SVG.as_bytes());
        assert_eq!(Store::new(true).load(&asset.id), Err(MISSING));
        assert!(!dir.exists());
        let local = Store::Local(dir.clone());
        for _ in 0..2 {
            assert_eq!(local.save("svg", &source).unwrap().id, asset.id);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let file = dir.join(&asset.id);
        fs::write(&file, b"modified").unwrap();
        assert_eq!(local.load(&asset.id), Err(INVALID));
        local.save("svg", &source).unwrap();
        fs::remove_file(&source).unwrap();
        drop(local);
        let restarted = Store::Local(dir.clone());
        assert_eq!(restarted.load(&asset.id).unwrap(), SVG.as_bytes());
        for key in [
            "..\\settings.json",
            &"a".repeat(63),
            &"0".repeat(65),
            &asset.id.to_uppercase(),
            &"z".repeat(64),
        ] {
            assert_eq!(restarted.load(key), Err(INVALID));
        }
        fs::remove_file(file).unwrap();
        assert_eq!(restarted.load(&asset.id), Err(MISSING));
        fs::remove_dir(dir).unwrap();
        let oversized = File::create(&source).unwrap();
        oversized.set_len((MAX_SVG + 1) as u64).unwrap();
        assert_eq!(restarted.save("svg", &source).unwrap_err(), SIZE);
        assert_eq!(restarted.save("mask", &source).unwrap_err(), SIZE);
        assert_eq!(file_limit("mask", Path::new("example.webp")), MAX_IMAGE);
        assert_eq!(file_limit("mask", Path::new("example.PnG")), MAX_IMAGE);
        assert_eq!(file_limit("mask", Path::new("example.jpeg")), MAX_IMAGE);
        oversized.set_len((MAX_IMAGE + 1) as u64).unwrap();
        assert_eq!(restarted.save("image", &source).unwrap_err(), SIZE);
        drop(oversized);
        assert!(!root.join("card-media").exists());
        fs::remove_file(source).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn svg_is_static_with_local_paint_servers_only() {
        assert!(svg(SVG.as_bytes()));
        for attack in [
            r#"<html/>"#,
            r#"<svg>"#,
            r#"<svg/><svg/>"#,
            r#"<!DOCTYPE svg><svg/>"#,
            r#"<svg><script/></svg>"#,
            r#"<svg><animateColor attributeName="fill" dur="1s"/></svg>"#,
            r#"<svg><image href="https://example.org/"/></svg>"#,
            r#"<svg><use xlink:href="&#x68;ttps://example.org/a"/></svg>"#,
            r#"<svg><foreignObject/></svg>"#,
            r#"<svg OnLoad="anything"/>"#,
            r#"<svg><style>@import 'https://example.org'</style></svg>"#,
            r#"<svg><style>rect{fill:u<!-- -->rl(http://example.org)}</style></svg>"#,
            r#"<svg><path fill="URL(https://example.org)"/></svg>"#,
            r#"<svg><set attributeName="href" to="file:///test"/></svg>"#,
            r#"<svg><path style="fill:u\72l(file:///test)"/></svg>"#,
        ] {
            assert!(!svg(attack.as_bytes()), "{attack}");
            assert_eq!(
                validate("mask", Path::new("a.svg"), attack.as_bytes()),
                Err(INVALID)
            );
        }
    }

    #[test]
    fn raster_signatures_are_bound_to_the_requested_layer_and_dimensions() {
        let png=b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\x0bIDATx\x9cc\x60\0\x02\0\0\x05\0\x01\x7a\x5e\xab\x3f\0\0\0\0IEND\xaeB\x60\x82";
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc2\0\x0b\x08\0\x01\0\x01\x01\x01\x11\0\xff\xd9";
        let webp = b"RIFF\x12\0\0\0WEBPVP8L\x05\0\0\0\x2f\0\0\0\0\0";
        for (kind, file, data, mime) in [
            ("image", "a.png", &png[..], "image/png"),
            ("image", "a.JpEg", jpeg, "image/jpeg"),
            ("image", "a.webp", webp, "image/webp"),
            ("gif", "a.gif", GIF, "image/gif"),
        ] {
            assert_eq!(validate(kind, Path::new(file), data), Ok(mime));
            assert_eq!(
                validate("mask", Path::new(file), data),
                if kind == "gif" {
                    Err(INVALID)
                } else {
                    Ok(mime)
                }
            );
            assert_eq!(validate_design(mime, data, false), Ok(()));
            assert_eq!(validate("svg", Path::new(file), data), Err(INVALID));
            for end in 0..data.len() {
                assert_eq!(validate(kind, Path::new(file), &data[..end]), Err(INVALID));
            }
        }
        assert_eq!(validate("image", Path::new("a.gif"), GIF), Err(INVALID));
        assert_eq!(
            validate("mask", Path::new("renamed.png"), GIF),
            Err(INVALID)
        );
        let mut animated = png.to_vec();
        animated.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
        assert_eq!(
            validate("mask", Path::new("a.png"), &animated),
            Err(INVALID)
        );
        assert_eq!(
            validate("image", Path::new("a.png"), &animated),
            Ok("image/png")
        );
        let mut extended = *b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0\x12\0\0\0\0\0\0\0\0\0";
        assert_eq!(
            validate("mask", Path::new("a.webp"), &extended),
            Err(INVALID)
        );
        extended[20] = 0x10;
        assert_eq!(
            validate("mask", Path::new("a.webp"), &extended),
            Ok("image/webp")
        );
        assert_eq!(validate("gif", Path::new("a.gif"), png), Err(INVALID));
        let mut huge = GIF.to_vec();
        huge[6..10].fill(255);
        assert_eq!(validate("gif", Path::new("a.gif"), &huge), Err(SIZE));
    }
}
