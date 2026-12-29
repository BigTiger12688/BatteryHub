//! Read only *declared* standard battery usages. USB vendor protocols have
//! their own allowlist in crate::hid. Never probe power supplies or digitizers.
use super::{
    bluetooth::{Group, guess_kind},
    pnp::{Devices, open, wide_str},
};
use crate::Device;
use crate::energy::{Event, observe};
use crate::hid::discovery::Descriptor;
use crate::hid::system::{Provider, Source, provider};
use crate::hid::traffic;
use std::{
    collections::{BTreeMap, BTreeSet},
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::{from_ref, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::GENERIC_READ,
    System::{IO::DeviceIoControl, Power::*},
};

struct Collection {
    handle: OwnedHandle,
    data: PHIDP_PREPARSED_DATA,
    caps: HIDP_CAPS,
    descriptor: Option<Arc<Descriptor>>,
}

impl Drop for Collection {
    fn drop(&mut self) {
        // SAFETY: new() obtains a unique HidD allocation for every collection.
        unsafe { HidD_FreePreparsedData(self.data) };
    }
}

impl Collection {
    fn new(path: &str) -> Option<Self> {
        let handle = open(path, 0)?;
        let mut data = 0;
        if !unsafe { HidD_GetPreparsedData(handle.as_raw_handle(), &mut data) } {
            return None;
        }
        let mut collection = Self {
            handle,
            data,
            caps: HIDP_CAPS::default(),
            descriptor: None,
        };
        let ok = unsafe { HidP_GetCaps(data, &mut collection.caps) };
        (ok == HIDP_STATUS_SUCCESS).then_some(collection)
    }

    fn ids(&self) -> Option<(u16, u16)> {
        let mut ids = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let ok = unsafe { HidD_GetAttributes(self.handle.as_raw_handle(), &mut ids) };
        ok.then_some((ids.VendorID, ids.ProductID))
    }

    fn name(&self) -> String {
        let mut buf = [0_u16; 128];
        let ok = unsafe {
            HidD_GetProductString(
                self.handle.as_raw_handle(),
                buf.as_mut_ptr().cast(),
                size_of_val(&buf) as u32,
            )
        };
        let name = wide_str(&buf);
        if ok && !name.trim().is_empty() && !name.chars().any(char::is_control) {
            name
        } else {
            "Wireless device".into()
        }
    }

    fn battery(
        &self,
        cfg: &Source,
        vid: u16,
        bluetooth: bool,
        kind: Option<&str>,
        mut before_read: impl FnMut() -> bool,
    ) -> Option<(i32, bool)> {
        let caps = &self.caps;
        let usages = &cfg.usages;
        let mut absent = true;
        for (ty, mut count, len) in [
            (
                HidP_Feature,
                caps.NumberFeatureValueCaps,
                caps.FeatureReportByteLength,
            ),
            (
                HidP_Input,
                caps.NumberInputValueCaps,
                caps.InputReportByteLength,
            ),
        ] {
            if count == 0 {
                continue;
            }
            if len == 0 {
                absent = false;
                continue;
            }
            let mut values = vec![HIDP_VALUE_CAPS::default(); count as usize];
            let result =
                unsafe { HidP_GetValueCaps(ty, values.as_mut_ptr(), &mut count, self.data) };
            if result != HIDP_STATUS_SUCCESS {
                absent = false;
                continue;
            }
            absent &= count as usize == values.len();
            values.truncate(count as usize);
            for cap in &values {
                let Some(usage) = battery_usage(cap, usages) else {
                    continue;
                };
                // Access failures, empty levels and charging transitions
                // still prove that the battery field exists.
                absent = false;
                let mut bytes = vec![0_u8; len as usize];
                bytes[0] = cap.ReportID;
                let read = if ty == HidP_Feature {
                    HidD_GetFeature
                } else {
                    HidD_GetInputReport
                };
                if !before_read() {
                    return None;
                }
                // SAFETY: report ID and buffer length are taken from the same
                // descriptor as the handle. Both calls read, never write.
                if !unsafe {
                    read(
                        self.handle.as_raw_handle(),
                        bytes.as_mut_ptr().cast(),
                        len.into(),
                    )
                } {
                    continue;
                }
                let mut report = Report {
                    data: self.data,
                    ty,
                    bytes,
                };
                let Some(raw) = report.value(cap, usage) else {
                    continue;
                };
                let apple = apple_bt_input(
                    vid,
                    bluetooth,
                    kind,
                    (caps.UsagePage, caps.Usage),
                    ty,
                    cap,
                    usage,
                );
                // The 0x90 report can keep Fully Charged set after unplugging.
                let charging = !apple && report.charging(&values);
                if let Some(percent) = scale(
                    cfg,
                    vid,
                    raw,
                    cap.LogicalMin,
                    if apple { 100 } else { cap.LogicalMax },
                ) && (percent > 0 || charging)
                {
                    return Some((percent, charging));
                }
            }
        }
        if absent && let Some(d) = &self.descriptor {
            d.remember_absent(usages);
        }
        None
    }
}

pub(crate) fn hid_lengths(path: &str) -> Option<(u16, u16, u16)> {
    let caps = Collection::new(path)?.caps;
    Some((
        caps.InputReportByteLength,
        caps.OutputReportByteLength,
        caps.FeatureReportByteLength,
    ))
}

/// Support requests only. These are standard HID descriptor declarations, not
/// measured values. Do not call Collection::battery or issue a GET_REPORT here.
#[derive(Default)]
pub(crate) struct HidRequestCaps {
    pub sizes: (u16, u16, u16),
    pub fields: BTreeSet<String>,
    pub incomplete: bool,
}

impl HidRequestCaps {
    fn record(&mut self, kind: &str, cap: &HIDP_VALUE_CAPS) {
        // Battery Strength and relative/absolute State of Charge. A field
        // declared in the descriptor does not imply a supported live reading.
        for (page, usage) in [(0x06, 0x20), (0x85, 0x64), (0x85, 0x65)] {
            if cap.UsagePage == page && contains_usage(cap, usage) {
                self.fields.insert(format!(
                    "{kind} {:02X} {page:04X}:{usage:04X} {}..{}",
                    cap.ReportID, cap.LogicalMin, cap.LogicalMax
                ));
            }
        }
    }
}

pub(crate) fn hid_request_caps(path: &str, usage: (u16, u16)) -> Option<HidRequestCaps> {
    let item = Collection::new(path)?;
    let caps = &item.caps;
    if (caps.UsagePage, caps.Usage) != usage {
        return None;
    }
    let mut metadata = HidRequestCaps {
        sizes: (
            caps.InputReportByteLength,
            caps.OutputReportByteLength,
            caps.FeatureReportByteLength,
        ),
        ..Default::default()
    };
    for (kind, ty, length, mut count) in [
        (
            "input",
            HidP_Input,
            caps.InputReportByteLength,
            caps.NumberInputValueCaps,
        ),
        (
            "feature",
            HidP_Feature,
            caps.FeatureReportByteLength,
            caps.NumberFeatureValueCaps,
        ),
    ] {
        if count == 0 {
            continue;
        }
        if length == 0 || count > 1024 {
            metadata.incomplete = true;
            continue;
        }
        let mut values = vec![HIDP_VALUE_CAPS::default(); usize::from(count)];
        // SAFETY: the preparsed data remains owned by item. HidP parses this
        // in-memory descriptor, with room for exactly the advertised count.
        let result = unsafe { HidP_GetValueCaps(ty, values.as_mut_ptr(), &mut count, item.data) };
        if result != HIDP_STATUS_SUCCESS || usize::from(count) != values.len() {
            metadata.incomplete = true;
            continue;
        }
        for cap in &values {
            metadata.record(kind, cap);
        }
    }
    Some(metadata)
}

fn contains_usage(cap: &HIDP_VALUE_CAPS, usage: u16) -> bool {
    // SAFETY: IsRange selects the active union field in HIDP_VALUE_CAPS.
    unsafe {
        if cap.IsRange {
            let range = cap.Anonymous.Range;
            (range.UsageMin..=range.UsageMax).contains(&usage)
        } else {
            cap.Anonymous.NotRange.Usage == usage
        }
    }
}

fn battery_usage(cap: &HIDP_VALUE_CAPS, usages: &[[u16; 2]]) -> Option<u16> {
    usages.iter().find_map(|&[page, usage]| {
        (page == cap.UsagePage && contains_usage(cap, usage)).then_some(usage)
    })
}

// Windows can expose the battery collection separately from the mouse or
// keyboard. Do not scale an already encoded percentage as a 0..255 counter.
// This only affects decoding a declared reading, never which reports we ask for.
fn apple_bt_input(
    vid: u16,
    bluetooth: bool,
    kind: Option<&str>,
    collection: (u16, u16),
    ty: HIDP_REPORT_TYPE,
    cap: &HIDP_VALUE_CAPS,
    usage: u16,
) -> bool {
    if !bluetooth || vid != 0x004c || cap.ReportID != 0x90 {
        return false;
    }
    if let Some(kind) = kind {
        return matches!(kind, "keyboard" | "mouse");
    }
    collection == (0xff00, 0x0014)
        && ty == HidP_Input
        && (cap.UsagePage, usage) == (0x85, 0x65)
        && (cap.BitSize, cap.LogicalMin, cap.LogicalMax) == (8, 0, 255)
}
fn scale(cfg: &Source, vid: u16, raw: u32, min: i32, max: i32) -> Option<i32> {
    // Some devices declare a byte but already report percentages.
    if cfg.values.contains(&u32::from(vid)) || min >= max {
        return (raw <= 100).then_some(raw as i32);
    }
    let (raw, min, max) = (i64::from(raw), i64::from(min), i64::from(max));
    (min..=max)
        .contains(&raw)
        .then(|| ((raw - min) * 100 / (max - min)) as i32)
}

struct Report {
    data: PHIDP_PREPARSED_DATA,
    ty: HIDP_REPORT_TYPE,
    bytes: Vec<u8>,
}

impl Report {
    fn value(&self, cap: &HIDP_VALUE_CAPS, usage: u16) -> Option<u32> {
        let mut raw = 0;
        let result = unsafe {
            HidP_GetUsageValue(
                self.ty,
                cap.UsagePage,
                cap.LinkCollection,
                usage,
                &mut raw,
                self.data,
                self.bytes.as_ptr(),
                self.bytes.len() as u32,
            )
        };
        (result == HIDP_STATUS_SUCCESS).then_some(raw)
    }

    fn charging(&mut self, caps: &[HIDP_VALUE_CAPS]) -> bool {
        // The battery status flags can be declared as buttons or values.
        let mut count = unsafe { HidP_MaxUsageListLength(self.ty, 0x85, self.data) }.min(4096);
        let mut usages = vec![0_u16; count as usize];
        if count > 0 {
            let result = unsafe {
                HidP_GetUsages(
                    self.ty,
                    0x85,
                    0,
                    usages.as_mut_ptr(),
                    &mut count,
                    self.data,
                    self.bytes.as_mut_ptr(),
                    self.bytes.len() as u32,
                )
            };
            usages.truncate(if result == HIDP_STATUS_SUCCESS {
                count as usize
            } else {
                0
            });
        }
        let active = |usage| {
            usages.contains(&usage)
                || caps.iter().any(|cap| {
                    cap.UsagePage == 0x85
                        && cap.ReportID == self.bytes[0]
                        && contains_usage(cap, usage)
                        && self.value(cap, usage).is_some_and(|x| x != 0)
                })
        };
        active(0x44) || active(0x46) || (active(0xd0) && !active(0x45))
    }
}

#[derive(Default)]
struct Collections {
    keyboards: usize,
    mouse: bool,
    gamepad: bool,
    headset: bool,
    blocked: bool,
    candidates: Vec<(Collection, u16, u16)>,
}

impl Collections {
    fn classify(&mut self, usage: (u16, u16)) {
        match usage {
            (0x0d | 0x84 | 0x85, _) => self.blocked = true,
            (1, 2) => self.mouse = true,
            (1, 4 | 5) => self.gamepad = true,
            (1, 6) => self.keyboards += 1,
            (0x0b, _) => self.headset = true,
            _ => {}
        }
    }

    fn add(&mut self, item: Collection, vid: u16, pid: u16) {
        let caps = &item.caps;
        self.classify((caps.UsagePage, caps.Usage));
        if caps.NumberFeatureValueCaps != 0 || caps.NumberInputValueCaps != 0 {
            self.candidates.push((item, vid, pid));
        }
    }

    fn kind(&self) -> Option<&'static str> {
        if self.gamepad {
            Some("gamepad")
        } else if self.keyboards >= 2 || (self.keyboards == 1 && !self.mouse) {
            Some("keyboard")
        } else if self.mouse {
            Some("mouse")
        } else if self.headset {
            Some("headset")
        } else {
            None
        }
    }
}

fn battery_key(rule: &str, bluetooth: bool, id: &str, vid: u16, pid: u16) -> String {
    if bluetooth {
        format!("bt:{id}")
    } else {
        format!("{rule}:{vid:04x}:{pid:04x}:{id}")
    }
}

pub(super) fn scan(
    bluetooth: &mut BTreeMap<String, Group>,
    monitor: bool,
    targets: Option<&super::Targets>,
) -> Vec<Device> {
    let mut found = BTreeMap::<String, Device>::new();
    if let Some(rule) = provider("batteryClass").filter(Provider::enabled)
        && let Some(list) = Devices::present(Some(&GUID_DEVICE_BATTERY))
    {
        for (path, node) in list.interfaces(GUID_DEVICE_BATTERY) {
            let id = node.container(&path);
            if let Some(keys) = targets
                && let Some([vid, pid]) = rule.src.product
                && !keys.contains_key(&format!("{}:{vid:04x}:{pid:04x}:{id}", rule.id))
            {
                continue;
            }
            if let Some(device) = battery_class(&rule, &path, &id) {
                found.insert(id, device);
            }
        }
    }
    let hid = provider("hidUsage").filter(Provider::enabled);
    let mut groups = BTreeMap::<String, Collections>::new();
    let mut digitizers = BTreeSet::new();
    if let Some(list) = Devices::present(Some(&GUID_DEVINTERFACE_HID)) {
        for (path, node) in list.interfaces(GUID_DEVINTERFACE_HID) {
            if ignored_path(&path) {
                continue;
            }
            // Preserve group classification and digitizer exclusions even when
            // the vendor reader owns the device. No generic GET is allowed for
            // these collections, so avoid reopening them just to read the caps.
            let descriptor = monitor
                .then(|| crate::hid::discovery::descriptor(&path))
                .flatten();
            let id = node.container(&path);
            if let Some(d) = &descriptor {
                let (vid, pid) = d.product;
                if crate::hid::ignored(vid, pid) {
                    continue;
                }
                if crate::hid::matched(vid, pid)
                    || hid.as_ref().is_none_or(|rule| {
                        d.excludes(&rule.src.usages)
                            || targets.is_some_and(|keys| {
                                !keys.contains_key(&battery_key(
                                    rule.id,
                                    bluetooth.contains_key(&id),
                                    &id,
                                    vid,
                                    pid,
                                ))
                            })
                    })
                {
                    if d.usage.0 == 0x0d {
                        digitizers.insert((vid, pid));
                    }
                    groups.entry(id).or_default().classify(d.usage);
                    continue;
                }
            }
            let Some(mut item) = Collection::new(&path) else {
                continue;
            };
            let Some((vid, pid)) = item.ids() else {
                continue;
            };
            if crate::hid::ignored(vid, pid) {
                continue;
            }
            if item.caps.UsagePage == 0x0d {
                digitizers.insert((vid, pid));
            }
            item.descriptor = descriptor.filter(|d| {
                d.product == (vid, pid) && d.usage == (item.caps.UsagePage, item.caps.Usage)
            });
            if item.caps.NumberFeatureValueCaps == 0
                && item.caps.NumberInputValueCaps == 0
                && let Some(d) = &item.descriptor
                && let Some(rule) = &hid
            {
                d.remember_absent(&rule.src.usages);
            }
            groups.entry(id).or_default().add(item, vid, pid);
        }
    }
    for (id, group) in groups {
        let kind = group.kind();
        if let Some(bt) = bluetooth.get_mut(&id) {
            bt.infer_kind(kind);
            // An ambiguous Windows property must not add a background GET.
            // Explicit refresh may use the normal, traffic-gated fallback.
            if !bt.allow_hid(monitor && traffic::manual_pending(std::time::Instant::now())) {
                continue;
            }
        }
        let Some(rule) = hid.as_ref() else {
            continue;
        };
        if group.blocked || found.contains_key(&id) {
            continue;
        }
        for (item, vid, pid) in group.candidates {
            if digitizers.contains(&(vid, pid)) || crate::hid::matched(vid, pid) {
                continue;
            }
            let bt = bluetooth.contains_key(&id);
            let key = battery_key(rule.id, bt, &id, vid, pid);
            if targets.is_some_and(|keys| !keys.contains_key(&key)) {
                continue;
            }
            // Enumerating a descriptor with no battery usage is not a query.
            // Only enter the accounting scope at a real feature/input GET.
            let mut scope = None;
            let value = item
                .battery(&rule.src, vid, bt, kind, || {
                    if !monitor {
                        return true;
                    }
                    scope.get_or_insert_with(|| {
                        let policy = crate::hid::custom::policy_for_id(rule.id).unwrap_or_default();
                        traffic::known((vid, pid), &key, policy)
                    });
                    traffic::io(false)
                })
                .and_then(|(percent, charging)| rule.decode(&[percent as u8, u8::from(charging)]));
            if scope.is_some() && !traffic::denied() {
                traffic::finish_device(Some(&key), value.as_ref());
                observe(&key, Event::Query);
                if value.is_none() {
                    observe(&key, Event::Failed);
                }
            }
            drop(scope);
            if let Some(value) = value {
                let name = item.name();
                let bluetooth_sources = bluetooth.remove(&id).and_then(|g| g.sources(true));
                let device = Device {
                    key,
                    kind: kind.unwrap_or_else(|| guess_kind(&name)).into(),
                    name,
                    via: if bt { "Bluetooth" } else { "HID" }.into(),
                    bluetooth_sources,
                    percent: value.percent,
                    charging: value.charging,
                    batteries: value.batteries,
                    library_id: value.library_id,
                    ..Device::default()
                };
                found.insert(id, device);
                break;
            }
        }
    }
    found.into_values().collect()
}

fn ignored_path(path: &str) -> bool {
    let id = path.to_ascii_lowercase();
    let field = |prefix: &str| u16::from_str_radix(id.split_once(prefix)?.1.get(..4)?, 16).ok();
    field("vid_")
        .zip(field("pid_"))
        .is_some_and(|(vid, pid)| crate::hid::ignored(vid, pid))
}

fn battery_class(rule: &Provider, path: &str, id: &str) -> Option<Device> {
    // Restrict the battery class to known USB peripherals, excluding PCs and UPSes.
    let source = &rule.src;
    let [vid, pid] = source.product?;
    if !path.to_ascii_uppercase().contains(&source.hardware()?) || crate::hid::ignored(vid, pid) {
        return None;
    }
    let handle = open(path, GENERIC_READ)?;
    let tag: u32 = unsafe { ioctl(&handle, IOCTL_BATTERY_QUERY_TAG, &0_u32)? };
    if tag == BATTERY_TAG_INVALID {
        return None;
    }
    let query = BATTERY_QUERY_INFORMATION {
        BatteryTag: tag,
        InformationLevel: BatteryInformation,
        ..Default::default()
    };
    let wait = BATTERY_WAIT_STATUS {
        BatteryTag: tag,
        ..Default::default()
    };
    // SAFETY: these battery IOCTLs accept and return the indicated C structs.
    let info: BATTERY_INFORMATION =
        unsafe { ioctl(&handle, IOCTL_BATTERY_QUERY_INFORMATION, &query)? };
    let status: BATTERY_STATUS = unsafe { ioctl(&handle, IOCTL_BATTERY_QUERY_STATUS, &wait)? };
    let full = info.FullChargedCapacity;
    if full == 0 || full == BATTERY_UNKNOWN_CAPACITY || status.Capacity == BATTERY_UNKNOWN_CAPACITY
    {
        return None;
    }
    let full = u64::from(full);
    let percent = (u64::from(status.Capacity) * 100 + full / 2) / full;
    let mwh = |value| {
        if info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0 || value == BATTERY_UNKNOWN_CAPACITY {
            0
        } else {
            value
        }
    };
    Some(Device {
        design_mwh: mwh(info.DesignedCapacity),
        full_mwh: mwh(info.FullChargedCapacity),
        key: format!("{}:{vid:04x}:{pid:04x}:{id}", rule.id),
        millivolts: i32::try_from(status.Voltage).unwrap_or(0),
        ..rule.decode(&[
            percent.min(100) as u8,
            u8::from(status.PowerState & BATTERY_CHARGING != 0),
        ])?
    })
}

/// Caller must use the correct input and output POD structures for the IOCTL.
unsafe fn ioctl<I, O: Default>(handle: &OwnedHandle, code: u32, input: &I) -> Option<O> {
    let mut out = O::default();
    let mut bytes = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            code,
            from_ref(input).cast(),
            size_of::<I>() as u32,
            std::ptr::from_mut(&mut out).cast(),
            size_of::<O>() as u32,
            &mut bytes,
            null_mut(),
        )
    };
    (ok != 0 && bytes as usize == size_of::<O>()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_caps_only_include_declared_battery_values() {
        let mut caps = HidRequestCaps::default();
        let mut value = HIDP_VALUE_CAPS {
            ReportID: 0x91,
            UsagePage: 1,
            LogicalMax: 255,
            ..Default::default()
        };
        value.Anonymous.NotRange.Usage = 0x30;
        caps.record("input", &value);
        value.UsagePage = 0xff00;
        value.Anonymous.NotRange.Usage = 0x65;
        caps.record("input", &value);
        assert!(caps.fields.is_empty());
        value.UsagePage = 0x85;
        value.IsRange = true;
        value.Anonymous.Range.UsageMin = 0x64;
        value.Anonymous.Range.UsageMax = 0x65;
        caps.record("input", &value);
        value.IsRange = false;
        value.UsagePage = 6;
        value.Anonymous.NotRange.Usage = 0x20;
        value.LogicalMax = 100;
        value.ReportID = 0;
        caps.record("feature", &value);
        caps.record("feature", &value);
        assert_eq!(
            caps.fields,
            BTreeSet::from([
                "input 91 0085:0064 0..255".into(),
                "input 91 0085:0065 0..255".into(),
                "feature 00 0006:0020 0..100".into()
            ])
        );
    }

    #[test]
    fn a_second_battery_usage_on_the_same_page_is_not_negative_evidence() {
        let usages = [[6, 32], [133, 100], [133, 101]];
        let mut cap = HIDP_VALUE_CAPS {
            UsagePage: 133,
            ..Default::default()
        };
        cap.Anonymous.NotRange.Usage = 101;
        assert_eq!(battery_usage(&cap, &usages), Some(101));
        cap.Anonymous.NotRange.Usage = 32;
        assert_eq!(battery_usage(&cap, &usages), None);
        cap.IsRange = true;
        cap.Anonymous.Range.UsageMin = 101;
        cap.Anonymous.Range.UsageMax = 109;
        assert_eq!(battery_usage(&cap, &usages), Some(101));
        cap.UsagePage = 1;
        assert_eq!(battery_usage(&cap, &usages), None);
    }

    #[test]
    fn targeted_open_filter_and_reading_use_the_same_device_key() {
        assert_eq!(battery_key("hid", true, "A", 1, 2), "bt:A");
        assert_eq!(battery_key("hid", false, "A", 0x1a, 2), "hid:001a:0002:A");
    }

    #[test]
    fn separate_charge_collection_requires_the_declared_input_field() {
        let cap = HIDP_VALUE_CAPS {
            ReportID: 0x90,
            UsagePage: 0x85,
            BitSize: 8,
            LogicalMax: 255,
            ..Default::default()
        };
        let cfg = provider("hidUsage").unwrap().src;
        let read = |vid, bt, kind, collection, ty, usage, cap: &HIDP_VALUE_CAPS| {
            let direct = apple_bt_input(vid, bt, kind, collection, ty, cap, usage);
            scale(
                &cfg,
                vid,
                73,
                cap.LogicalMin,
                if direct { 100 } else { cap.LogicalMax },
            )
        };
        let battery = (0xff00, 0x14);
        assert_eq!(
            read(0x4c, true, None, battery, HidP_Input, 0x65, &cap),
            Some(73)
        );
        assert_eq!(
            read(0x4c, true, Some("mouse"), (1, 2), HidP_Input, 0x65, &cap),
            Some(73)
        );
        assert_eq!(
            read(0x4c, true, None, (1, 2), HidP_Input, 0x65, &cap),
            Some(28)
        );
        assert_eq!(
            read(0x4c, true, None, battery, HidP_Feature, 0x65, &cap),
            Some(28)
        );
        assert_eq!(
            read(0x4c, true, None, battery, HidP_Input, 0x64, &cap),
            Some(28)
        );
        assert_eq!(
            read(0x4c, false, None, battery, HidP_Input, 0x65, &cap),
            Some(28)
        );
        assert_eq!(
            read(0x1234, true, None, battery, HidP_Input, 0x65, &cap),
            Some(28)
        );
        let cap = HIDP_VALUE_CAPS {
            ReportID: 0x91,
            ..cap
        };
        assert_eq!(
            read(0x4c, true, None, battery, HidP_Input, 0x65, &cap),
            Some(28)
        );
    }

    #[test]
    fn hid_levels_respect_declared_ranges_and_apple_quirk() {
        let cfg = provider("hidUsage").unwrap().src;
        assert_eq!(scale(&cfg, 0x004c, 73, 0, 100), Some(73));
        assert_eq!(scale(&cfg, 0x004c, 73, 0, 255), Some(28));
        assert_eq!(scale(&cfg, 0x05ac, 85, 0, 255), Some(85));
        assert_eq!(scale(&cfg, 0x1234, 128, 0, 255), Some(50));
        assert_eq!(scale(&cfg, 0x1234, 50, 20, 80), Some(50));
        assert_eq!(scale(&cfg, 0x1234, 255, 0, 100), None);
        assert_eq!(scale(&cfg, 0x1234, 1, 0, 0), Some(1));
    }

    #[test]
    fn keyboard_with_extra_mouse_collection() {
        let group = Collections {
            keyboards: 2,
            mouse: true,
            ..Default::default()
        };
        assert_eq!(group.kind(), Some("keyboard"));
    }
}
