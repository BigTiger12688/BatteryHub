//! HID control endpoint transport.
use hidapi::{DeviceInfo, HidApi};
mod input;
pub(super) use input::Control;
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::flow::adapter(vid, pid, "SoundPad")
        || super::flow::adapter(vid, pid, "SoundPad+Receiver")
}
