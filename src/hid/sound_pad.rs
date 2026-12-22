//! USB gamepads and headset receivers. Dispatch only after product and
//! collection checks. Transport code is shared with optional family readers.
use super::{CABLE, Reading, WIRELESS, lengths, opaque, product, query, read_until};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};

mod astro;
mod audio;
mod blk;
mod g435;
mod input;
mod pads;
mod race;
mod sony;
pub(super) use input::Control;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

fn wait(ms: u64) {
    sleep(Duration::from_millis(ms));
}

fn headset(key: &str, name: &str, grace_sec: u32) -> Device {
    Device {
        key: key.into(),
        name: name.into(),
        kind: "headset".into(),
        via: WIRELESS.into(),
        grace_sec,
        ..Device::default()
    }
}

pub(super) fn requires_product_name(vid: u16, pid: u16) -> bool {
    matches!(
        blk::model(vid, pid),
        Some((blk::Layout::Aula | blk::Layout::K03, _, _) | (_, "havit:h2039bg", _))
    )
}

pub(super) fn probe_blk(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    blk::probe(api, info)
}
pub(super) fn probe_xiberia(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    blk::xiberia(api, info)
}
pub(super) fn probe_race(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    race::probe(api, info)
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    pads::model(vid, pid).is_some()
        || g435::matched(vid, pid)
        || sony::model(vid, pid).is_some()
        || astro::model(vid, pid).is_some()
        || blk::model(vid, pid).is_some()
        || race::matched(vid, pid)
        || audio::matched(vid, pid)
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let caps = lengths(info)?;
    if g435::matched(vid, pid) {
        return g435::poll(api, info, usage, caps);
    }
    if let Some(model) = sony::model(vid, pid) {
        return sony::poll(api, info, model, usage, caps);
    }
    if let Some(name) = astro::model(vid, pid) {
        return astro::poll(api, info, name, usage, caps);
    }
    if let Some(model) = pads::model(vid, pid) {
        return pads::poll(api, info, model, usage, caps);
    }
    if let Some(model) = blk::model(vid, pid) {
        return blk::poll(api, info, model, usage, caps);
    }
    if race::matched(vid, pid) {
        return race::poll(api, info, usage, caps);
    }
    if audio::matched(vid, pid) {
        return audio::poll(api, info, usage, caps);
    }
    None
}
