use super::{DeviceInfo, HidApi, HidDevice};
use std::{collections::BTreeMap, sync::Mutex};
// B4 and Rainy75 may miss immediate replies if the interrupt handle is
// recreated on every read. Drop it on a failed transaction or unplug.
static HANDLES: Mutex<BTreeMap<String, HidDevice>> = Mutex::new(BTreeMap::new());

pub(super) fn sync_handles(api: &HidApi) {
    super::boards::sync(api);
    if let Ok(mut handles) = HANDLES.lock() {
        handles.retain(|key, _| {
            api.device_list()
                .any(|i| !super::blocked(i) && super::opaque(i.path().to_bytes()) == *key)
        });
    }
}

pub(super) fn pooled<T>(
    api: &HidApi,
    info: &DeviceInfo,
    drain: Option<[u16; 2]>,
    call: impl FnOnce(&HidDevice, bool) -> Option<T>,
) -> Option<T> {
    let key = super::opaque(info.path().to_bytes());
    let mut handles = HANDLES.lock().ok()?;
    let fresh = !handles.contains_key(&key);
    if fresh {
        handles.insert(key.clone(), crate::hid::access::open(info, api).ok()?);
    }
    let d = handles.get(&key)?;
    // Discard any stale responses queued before this transaction.
    if let Some([count, wait]) = drain {
        let mut buf = [0; 1024];
        for _ in 0..count {
            if !matches!(d.read_timeout(&mut buf,wait.into()),Ok(n) if n>0) {
                break;
            }
        }
    }
    let result = call(d, fresh);
    if result.is_none() {
        handles.remove(&key);
    }
    result
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::flow::adapter(vid, pid, "Gaming")
}
