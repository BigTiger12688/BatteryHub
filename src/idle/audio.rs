//! Read-only check for a Bluetooth container already verified by the caller.
//! A quiet level alone never suffices: a muted stream is still an active session.
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_ContainerId,
        Media::Audio::{
            AudioSessionState, AudioSessionStateExpired, AudioSessionStateInactive,
            DEVICE_STATE_ACTIVE, Endpoints::IAudioMeterInformation, IAudioSessionManager2,
            IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eAll,
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToGUID},
            },
            Variant::VT_EMPTY,
        },
    },
    core::GUID,
};
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
    },
    Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID},
};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

fn target_id(container: &str) -> Option<GUID> {
    let id = GUID::try_from(container.strip_prefix('{')?.strip_suffix('}')?).ok()?;
    // Built-in endpoints can share the computer's system container.
    (!matches!(
        id.to_u128(),
        0 | 0x00000000_0000_0000_ffff_ffffffffffff | u128::MAX
    ))
    .then_some(id)
}

// Some endpoint property stores omit the container. Resolve the corresponding
// AudioEndpoint PnP node by its complete MMDevice ID, never a friendly name.
fn pnp_id(device: &IMMDevice) -> Option<GUID> {
    // SAFETY: GetId allocates a NUL-terminated string with the COM allocator.
    // Copy the complete identifier before releasing it, including on errors.
    let id = unsafe {
        let ptr = device.GetId().ok()?;
        if ptr.is_null() {
            return None;
        }
        let id = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        id.ok()?
    };
    if id.is_empty() || id.contains('\\') {
        return None;
    }
    let path: Vec<_> = format!("SWD\\MMDEVAPI\\{id}\0").encode_utf16().collect();
    let (mut node, mut ty) = (0, 0);
    let mut guid = GUID::zeroed();
    let mut size = size_of::<GUID>() as u32;
    // SAFETY: path is NUL terminated. CM receives a writable GUID-sized buffer.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, path.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_DevNode_PropertyW(
                node,
                &DEVPKEY_Device_ContainerId,
                &mut ty,
                std::ptr::from_mut(&mut guid).cast(),
                &mut size,
                0,
            ) != CR_SUCCESS
            || ty != DEVPROP_TYPE_GUID
            || size != size_of::<GUID>() as u32
        {
            return None;
        }
    }
    Some(guid)
}

fn endpoint_id(device: &IMMDevice) -> Option<GUID> {
    // SAFETY: the COM property store is opened read-only, and its owned
    // PROPVARIANT is cleared even if conversion fails. Only a missing property
    // permits the PnP fallback. Access denied or a malformed ID vetoes idle.
    unsafe {
        let props = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = props.GetValue(&PKEY_Device_ContainerId).ok()?;
        let missing = value.Anonymous.Anonymous.vt == VT_EMPTY;
        let id = if missing {
            None
        } else {
            PropVariantToGUID(&value).ok()
        };
        PropVariantClear(&mut value).ok()?;
        if missing { pnp_id(device) } else { id }
    }
}

fn sessions_inactive(mut states: impl Iterator<Item = Option<AudioSessionState>>) -> bool {
    states.all(|state| {
        state.is_some_and(|s| s == AudioSessionStateInactive || s == AudioSessionStateExpired)
    })
}

fn silent(device: &IMMDevice) -> Option<bool> {
    // SAFETY: use only the endpoint's existing session information and peak
    // meter. No audio client, playback/recording stream or volume change.
    unsafe {
        let manager = device
            .Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None)
            .ok()?;
        let sessions = manager.GetSessionEnumerator().ok()?;
        let count = sessions.GetCount().ok()?;
        if count < 0
            || !sessions_inactive(
                (0..count).map(|i| sessions.GetSession(i).and_then(|s| s.GetState()).ok()),
            )
        {
            return Some(false);
        }
        let meter = device
            .Activate::<IAudioMeterInformation>(CLSCTX_INPROC_SERVER, None)
            .ok()?;
        // Only a zero reading is safe. Reject out-of-range values and NaN.
        Some(meter.GetPeakValue().ok()? == 0.0 && device.GetState().ok()? == DEVICE_STATE_ACTIVE)
    }
}

fn all_inactive<T>(
    target: GUID,
    endpoints: impl Iterator<Item = Option<T>>,
    identify: impl Fn(&T) -> Option<GUID>,
    quiet: impl Fn(&T) -> Option<bool>,
) -> bool {
    let mut matched = false;
    for endpoint in endpoints {
        let Some(device) = endpoint else { return false };
        let Some(id) = identify(&device).filter(|id| *id != GUID::zeroed()) else {
            // A missing identity could hide another output or the same headset's microphone.
            return false;
        };
        if id == target {
            matched = true;
            if quiet(&device) != Some(true) {
                return false;
            }
        }
    }
    matched
}

fn snapshot(target: GUID) -> Option<bool> {
    // SAFETY: owned Core Audio interfaces remain on the worker and drop
    // before the COM apartment. eAll includes capture as well as render.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let list = devices.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE).ok()?;
        let count = list.GetCount().ok()?;
        Some(all_inactive(
            target,
            (0..count).map(|i| list.Item(i).ok()),
            endpoint_id,
            silent,
        ))
    }
}

pub(super) fn inactive(container: &str) -> bool {
    target_id(container).and_then(snapshot) == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::AudioSessionStateActive;

    const TARGET: GUID = GUID::from_u128(0x12345678_1234_5678_90ab_123456789abc);
    const OTHER: GUID = GUID::from_u128(0x12345678_1234_5678_90ab_123456789abd);

    #[test]
    fn only_a_specific_container_can_be_checked() {
        assert_eq!(
            target_id("{12345678-1234-5678-90AB-123456789abc}"),
            Some(TARGET)
        );
        for invalid in [
            "Headphones",
            "{00000000-0000-0000-0000-000000000000}",
            "{00000000-0000-0000-FFFF-FFFFFFFFFFFF}",
            "{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}",
            "{12345678-1234-5678-90AB-123456789abX}",
        ] {
            assert_eq!(target_id(invalid), None);
        }
    }

    #[test]
    fn muted_streams_unknown_states_and_query_failures_block_idle() {
        let idle = Some(AudioSessionStateInactive);
        assert!(sessions_inactive(std::iter::empty()));
        assert!(sessions_inactive(
            [idle, Some(AudioSessionStateExpired)].into_iter()
        ));
        for state in [
            Some(AudioSessionStateActive),
            Some(AudioSessionState(3)),
            None,
        ] {
            assert!(!sessions_inactive([idle, state].into_iter()));
        }
    }

    type Endpoint = Option<(Option<GUID>, Option<bool>)>;

    fn check(endpoints: &[Endpoint]) -> bool {
        all_inactive(TARGET, endpoints.iter().copied(), |e| e.0, |e| e.1)
    }

    #[test]
    fn output_and_input_must_both_be_quiet() {
        let idle = Some((Some(TARGET), Some(true)));
        let active = Some((Some(TARGET), Some(false)));
        let unrelated = Some((Some(OTHER), Some(false)));
        assert!(!check(&[]));
        assert!(!check(&[unrelated]));
        assert!(check(&[idle, unrelated]));
        assert!(check(&[idle, idle]));
        assert!(!check(&[idle, active]));
        assert!(!check(&[active, idle]));
    }

    #[test]
    fn a_partial_snapshot_cannot_authorize_disconnect() {
        let idle = Some((Some(TARGET), Some(true)));
        for unknown in [
            None,
            Some((None, Some(true))),
            Some((Some(GUID::zeroed()), Some(true))),
            Some((Some(TARGET), None)),
        ] {
            assert!(!check(&[idle, unknown]));
            assert!(!check(&[unknown, idle]));
        }
    }
}
