//! Windows Core Audio and Global System Media Transport Controls.
//! All COM interfaces stay on the thread that obtained them. Only owned Rust
//! data crosses the boundary; an action always re-resolves its target.

use std::{
    collections::BTreeMap,
    path::Path,
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as MediaSession,
        GlobalSystemMediaTransportControlsSessionManager as MediaManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    },
    Win32::{
        Foundation::{CloseHandle, RPC_E_CHANGED_MODE, S_OK},
        Media::Audio::{
            AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow,
            Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2,
            IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eConsole,
            eRender,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
    core::{Interface, PWSTR, RuntimeType},
};
use windows_future::{AsyncStatus, IAsyncOperation};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    /// Opaque, local-only mixer handle. Never include it in device diagnostics.
    pub key: String,
    pub volume: i32,
    pub muted: bool,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: one guard per successful RoInitialize, on the same thread.
        unsafe { RoUninitialize() };
    }
}

fn with_mta<T: Send>(work: impl FnOnce() -> Option<T> + Send) -> Option<T> {
    // The UI may already be an STA. Don't change it or wait on an async
    // operation from it. In that case perform the operation on a fresh MTA.
    match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => {
            let _apartment = Apartment;
            work()
        }
        Err(e) if e.code() == RPC_E_CHANGED_MODE => thread::scope(|scope| {
            thread::Builder::new()
                .spawn_scoped(scope, move || {
                    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
                    let _apartment = Apartment;
                    work()
                })
                .ok()?
                .join()
                .ok()?
        }),
        Err(_) => None,
    }
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    // SAFETY: called from with_mta, no aggregation, typed interface result.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok() }
}

fn endpoint(devices: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<IAudioEndpointVolume> {
    // SAFETY: no custom activation parameters are required for endpoint volume.
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(flow, eConsole).ok()?;
        device.Activate(CLSCTX_INPROC_SERVER, None).ok()
    }
}

pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub selected: bool,
}
fn allocated_text(p: PWSTR) -> Option<String> {
    // MMDevice and PropVariantToStringAlloc return caller-owned COM strings.
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}
pub fn endpoints(capture: bool) -> Vec<Endpoint> {
    use windows::Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        System::Com::{STGM_READ, StructuredStorage::PropVariantToStringAlloc},
    };
    with_mta(|| unsafe {
        let enumerator = enumerator()?;
        let flow = if capture { eCapture } else { eRender };
        let active = enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .and_then(|d| d.GetId())
            .ok()
            .and_then(allocated_text);
        let devices = enumerator
            .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
            .ok()?;
        Some(
            (0..devices.GetCount().ok()?)
                .filter_map(|i| {
                    let d = devices.Item(i).ok()?;
                    let id = allocated_text(d.GetId().ok()?)?;
                    let property = d
                        .OpenPropertyStore(STGM_READ)
                        .ok()?
                        .GetValue(&PKEY_Device_FriendlyName)
                        .ok()?;
                    let name = allocated_text(PropVariantToStringAlloc(&property).ok()?)?;
                    Some(Endpoint {
                        selected: active.as_ref() == Some(&id),
                        id,
                        name,
                    })
                })
                .collect(),
        )
    })
    .unwrap_or_default()
}

// IPolicyConfig is an optional Windows desktop interface. Resolve its IID before
// calling the slot following the ten format, period, mode and property methods.
#[repr(C)]
pub struct PolicyVtbl {
    base: windows::core::IUnknown_Vtbl,
    reserved: [usize; 10],
    set: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        windows::core::PCWSTR,
        windows::Win32::Media::Audio::ERole,
    ) -> windows::core::HRESULT,
}
windows::core::imp::define_interface!(Policy, PolicyVtbl, 0xf8679f50_850a_41cf_9c72_430f290290c8);
pub fn mute_endpoint(id: &str) -> bool {
    with_mta(|| unsafe {
        let device = enumerator()?
            .GetDevice(&windows::core::HSTRING::from(id))
            .ok()?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
        volume
            .SetMute(!volume.GetMute().ok()?.as_bool(), null())
            .ok()
    })
    .is_some()
}
pub fn choose_endpoint(id: &str) -> bool {
    use windows::{
        Win32::Media::Audio::{eCommunications, eMultimedia},
        core::{GUID, HSTRING},
    };
    with_mta(|| unsafe {
        let id = HSTRING::from(id);
        let _device = enumerator()?.GetDevice(&id).ok()?;
        let policy: Policy = CoCreateInstance(
            &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
            None,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        for role in [eConsole, eMultimedia, eCommunications] {
            (policy.vtable().set)(policy.as_raw(), windows::core::PCWSTR(id.as_ptr()), role)
                .ok()
                .ok()?;
        }
        Some(())
    })
    .is_some()
}
fn percent(scalar: f32) -> i32 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as i32
}

fn process_image(pid: u32) -> Option<String> {
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    // SAFETY: buffer capacity is expressed in UTF-16 units. Query-only handle
    // is released even when the process exits during the query.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    String::from_utf16(&buf[..len as usize]).ok()
}

fn display_name(control: &IAudioSessionControl2) -> Option<String> {
    // SAFETY: a successful GetDisplayName allocates a null-terminated name
    // with the COM task allocator. Free it even when UTF-16 conversion fails.
    let value = unsafe {
        let name = control.GetDisplayName().ok()?;
        if name.is_null() {
            return None;
        }
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        text?
    };
    let trimmed = value.trim();
    // An indirect resource string is not a user-facing title.
    (!trimmed.is_empty() && !trimmed.starts_with('@')).then(|| trimmed.to_owned())
}

fn identity(control: &IAudioSessionControl2) -> Option<(String, String)> {
    // S_FALSE also indicates a successful call but means "not system sounds".
    if unsafe { control.IsSystemSoundsSession() } == S_OK {
        return Some(("system".into(), "系统声音".into()));
    }
    let pid = unsafe { control.GetProcessId().ok()? };
    if pid == 0 {
        return None;
    }
    let display = display_name(control);
    if let Some(path) = process_image(pid) {
        let name = display.unwrap_or_else(|| {
            Path::new(&path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        Some((format!("app:{}", path.to_lowercase()), name))
    } else {
        Some((
            format!("pid:{pid}"),
            display.unwrap_or_else(|| format!("PID {pid}")),
        ))
    }
}

struct Group {
    row: Session,
    active: bool,
    controls: Vec<ISimpleAudioVolume>,
}

impl Group {
    fn new(key: String, name: String) -> Self {
        Self {
            row: Session {
                key,
                name,
                volume: 0,
                muted: true,
            },
            active: false,
            controls: Vec::new(),
        }
    }

    fn observe(&mut self, volume: i32, muted: bool, active: bool) {
        // Prefer the loudest active stream, otherwise the loudest idle one.
        if active && !self.active {
            self.row.volume = volume;
        } else if active == self.active {
            self.row.volume = self.row.volume.max(volume);
        }
        self.active |= active;
        self.row.muted &= muted;
    }
}

fn collect_apps(devices: &IMMDeviceEnumerator) -> BTreeMap<String, Group> {
    let mut apps = BTreeMap::new();
    // SAFETY: every collection index comes from a matching GetCount. Endpoints
    // and sessions can disappear mid-enumeration; skip just that item on error.
    unsafe {
        let Ok(outputs) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return apps;
        };
        for i in 0..outputs.GetCount().unwrap_or(0) {
            let Ok(manager) = outputs
                .Item(i)
                .and_then(|dev| dev.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None))
            else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(control) = sessions
                    .GetSession(j)
                    .and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                let Ok(state) = control.GetState() else {
                    continue;
                };
                if state == AudioSessionStateExpired {
                    continue;
                }
                let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                let (Ok(value), Ok(muted)) = (volume.GetMasterVolume(), volume.GetMute()) else {
                    continue;
                };
                let Some((key, name)) = identity(&control) else {
                    continue;
                };
                let group = apps
                    .entry(key.clone())
                    .or_insert_with(|| Group::new(key, name));
                group.observe(
                    percent(value),
                    muted.as_bool(),
                    state == AudioSessionStateActive,
                );
                group.controls.push(volume);
            }
        }
    }
    apps
}

/// Master output, one group per app across all active outputs, then system sounds.
pub fn sessions() -> Vec<Session> {
    with_mta(|| {
        let devices = enumerator()?;
        let mut rows: Vec<_> = collect_apps(&devices)
            .into_values()
            .map(|g| g.row)
            .collect();
        rows.sort_by_cached_key(|row| (row.key == "system", row.name.to_lowercase()));
        if let Some(output) = endpoint(&devices, eRender)
            && let (Ok(value), Ok(muted)) =
                unsafe { (output.GetMasterVolumeLevelScalar(), output.GetMute()) }
        {
            rows.insert(
                0,
                Session {
                    name: "主音量".into(),
                    key: "master".into(),
                    volume: percent(value),
                    muted: muted.as_bool(),
                },
            );
        }
        Some(rows)
    })
    .unwrap_or_default()
}

pub fn mic_muted() -> Option<bool> {
    with_mta(|| {
        let mic = endpoint(&enumerator()?, eCapture)?;
        Some(unsafe { mic.GetMute() }.ok()?.as_bool())
    })
}

enum Action {
    Volume(f32),
    ToggleMute,
}

fn apply(key: &str, action: Action) -> bool {
    with_mta(|| {
        let devices = enumerator()?;
        if matches!(key, "master" | "mic") {
            let target = endpoint(&devices, if key == "mic" { eCapture } else { eRender })?;
            // SAFETY: the event context GUID is optional. The volume is clamped
            // to the normalized range and a failed read never triggers a mute.
            return unsafe {
                match action {
                    Action::Volume(value) => target.SetMasterVolumeLevelScalar(value, null()),
                    Action::ToggleMute => target.SetMute(!target.GetMute().ok()?.as_bool(), null()),
                }
                .ok()
            };
        }
        let group = collect_apps(&devices).remove(key)?;
        let mut success = true;
        for control in group.controls {
            // Apply one target state to all streams, including previously
            // mixed mute states. Never toggle each stream independently.
            success &= unsafe {
                match action {
                    Action::Volume(value) => control.SetMasterVolume(value, null()),
                    Action::ToggleMute => control.SetMute(!group.row.muted, null()),
                }
                .is_ok()
            };
        }
        success.then_some(())
    })
    .is_some()
}

pub fn set_volume(key: &str, percent: i32) -> bool {
    apply(key, Action::Volume(percent.clamp(0, 100) as f32 / 100.0))
}

pub fn toggle_mute(key: &str) -> bool {
    apply(key, Action::ToggleMute)
}

fn wait_for<T: RuntimeType + 'static>(operation: IAsyncOperation<T>) -> Option<T> {
    // A media app can disappear or stop answering while Windows waits for its
    // metadata. Bound the wait, including when there is no media broker.
    let timeout = Instant::now() + Duration::from_millis(900);
    loop {
        match operation.Status().ok()? {
            AsyncStatus::Completed => return operation.GetResults().ok(),
            AsyncStatus::Started if Instant::now() < timeout => {
                thread::sleep(Duration::from_millis(5))
            }
            AsyncStatus::Started => {
                let _ = operation.Cancel();
                return None;
            }
            _ => return None,
        }
    }
}

fn current_media() -> Option<MediaSession> {
    wait_for(MediaManager::RequestAsync().ok()?)?
        .GetCurrentSession()
        .ok()
}

fn media_label(title: &str, artist: &str) -> Option<String> {
    let title = title.trim();
    let artist = artist.trim();
    if title.is_empty() {
        return None;
    }
    let text = if artist.is_empty() || artist == title {
        title.to_owned()
    } else {
        format!("{title} · {artist}")
    };
    Some(text.chars().filter(|c| !c.is_control()).take(512).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub label: String,
    pub source: String,
    pub paused: bool,
    pub art: Option<std::sync::Arc<Vec<u8>>>,
}
fn decode_art(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut image = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    image.limits(limits);
    let mut art = image
        .decode()
        .ok()?
        .resize_to_fill(48, 48, image::imageops::FilterType::Triangle)
        .into_rgba8()
        .into_raw();
    for pixel in art.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2)
    }
    Some(art)
}
fn artwork(thumb: windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = wait_for(thumb.OpenReadAsync().ok()?)?;
    let len = stream.Size().ok()?;
    if !(1..=4 * 1024 * 1024).contains(&len) {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = windows::Storage::Streams::DataReader::CreateDataReader(&input).ok()?;
    let n: u32 = wait_for(reader.LoadAsync(len as u32).ok()?.cast().ok()?)?;
    if n as u64 != len {
        return None;
    }
    let mut bytes = vec![0; len as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    decode_art(&bytes)
}
pub fn playing(previous: Option<&Track>) -> Option<Track> {
    with_mta(|| {
        let session = current_media()?;
        let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
        if matches!(status, PlaybackStatus::Closed | PlaybackStatus::Stopped) {
            return None;
        }
        let media = wait_for(session.TryGetMediaPropertiesAsync().ok()?)?;
        let label = media_label(
            &media.Title().ok()?.to_string(),
            &media.Artist().unwrap_or_default().to_string(),
        )?;
        let source = session
            .SourceAppUserModelId()
            .unwrap_or_default()
            .to_string();
        let art = if let Some(track) = previous.filter(|v| v.label == label && v.source == source) {
            track.art.clone()
        } else {
            media
                .Thumbnail()
                .ok()
                .and_then(artwork)
                .map(std::sync::Arc::new)
        };
        Some(Track {
            label,
            source,
            art,
            paused: status != PlaybackStatus::Playing,
        })
    })
}

pub fn control(command: &str) -> bool {
    if !matches!(command, "previous" | "toggle" | "next") {
        return false;
    }
    with_mta(|| {
        let session = current_media()?;
        let info = session.GetPlaybackInfo().ok()?;
        let controls = info.Controls().ok()?;
        let operation = match command {
            "previous" if controls.IsPreviousEnabled().ok()? => session.TrySkipPreviousAsync(),
            "next" if controls.IsNextEnabled().ok()? => session.TrySkipNextAsync(),
            "toggle" if controls.IsPlayPauseToggleEnabled().ok()? => {
                session.TryTogglePlayPauseAsync()
            }
            "toggle"
                if info.PlaybackStatus().ok()? == PlaybackStatus::Playing
                    && controls.IsPauseEnabled().ok()? =>
            {
                session.TryPauseAsync()
            }
            "toggle" if controls.IsPlayEnabled().ok()? => session.TryPlayAsync(),
            _ => return None,
        };
        wait_for(operation.ok()?)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_prefers_active_streams_and_mutes_as_a_group() {
        let mut group = Group::new("test".into(), "Demo".into());
        group.observe(99, true, false);
        group.observe(55, true, true);
        assert!(group.row.muted);
        group.observe(60, false, true);
        group.observe(80, true, false);
        assert_eq!(group.row.volume, 60);
        assert!(!group.row.muted);
        assert_eq!(percent(0.749), 75);
        assert_eq!(percent(-1.0), 0);
        assert_eq!(percent(2.0), 100);
    }

    #[test]
    fn rejects_invalid_cover() {
        assert!(decode_art(b"invalid").is_none());
    }
    #[test]
    fn media_labels_are_single_line_and_empty_titles_hide_the_strip() {
        assert_eq!(media_label("", "artist"), None);
        assert_eq!(media_label(" Tracks ", "Tracks").as_deref(), Some("Tracks"));
        assert_eq!(media_label("Test", "A\nB").as_deref(), Some("Test · AB"));
        assert!(!control("invalid"));
    }

    #[test]
    #[ignore = "read-only smoke test for a Windows desktop with a default playback endpoint"]
    fn desktop_read_only() {
        let rows = sessions();
        assert!(!endpoints(false).is_empty());
        println!(
            "Mixer rows: {}, microphone visible: {}, media visible: {}",
            rows.len(),
            mic_muted().is_some(),
            playing(None).is_some()
        );
        assert_eq!(rows.first().map(|row| row.key.as_str()), Some("master"));
        assert!(rows.iter().all(|row| (0..=100).contains(&row.volume)));
    }
}
