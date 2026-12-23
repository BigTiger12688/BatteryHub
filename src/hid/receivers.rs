//! AJAZZ, AULA, MCHOSE and DAREU receivers. A shared USB ID can serve
//! unrelated devices, so verify the expected collection before any request.
#[cfg(test)]
use super::Reading;
use super::{Device, DeviceInfo, HidApi, lengths, product, query};
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (
            0x363C,
            0xED00
                | 0xED05
                | 0xED08
                | 0xED0A
                | 0xED0C
                | 0xED1C
                | 0xED1E
                | 0xED26
                | 0xFC08
                | 0xFC0A
                | 0xFC0C
                | 0xFC1C
                | 0xFC1E
                | 0xFC26
        ) | (0x0C45, 0xFEFC)
            | (0x38A6, 1)
            | (0x05AC, 0x024F)
            | (0x3554, 0xFA09 | 0xFB40 | 0xFA08)
            | (0x41E4, 0x2001 | 0x2004)
            | (0x372E, 0x106C)
            | (0x3837, 0x1014 | 0x1018 | 0x1016 | 0x102C | 0x102D | 0x4028)
            | (0x2023, 0xF013 | 0xF015 | 0xF017 | 0xF018 | 0xF019)
            | (0x260D, 0x1154 | 0x1196 | 0x1090 | 0x1074)
    )
}

#[cfg(test)]
fn ajazz_mouse(r: &[u8]) -> Option<Reading> {
    super::engine::report((0, 0), "AJ").decode(r)
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let (i, o, _) = lengths(info)?;

    let open = || info.open_device(api).ok();
    let name = |fallback| product(info, fallback);
    let key = format!("hid:{vid:04X}:{pid:04X}");
    match (vid, pid, usage) {
        (0x363C, _, (0xFFA0, 2)) if (i, o) == (128, 128) => {
            let w = super::engine::report((vid, pid), "AJ");
            let level = query(
                &open()?,
                &w.request,
                super::engine::timeout((vid, pid), 500),
                |r| w.decode(r),
            )?;
            Some(level.device(key, &name("AJAZZ AJ200 / AJ200P"), "mouse", false))
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aj200_rejects_negative_status_and_suppresses_rf_charge_bit() {
        let mut r = [0; 128];
        r[..3].copy_from_slice(&[10, 0x13, 18]);
        r[17..21].copy_from_slice(&[1, 27, 0, 1]);
        assert_eq!(ajazz_mouse(&r), Reading::new(27, false));
        r[20] = 0;
        assert_eq!(ajazz_mouse(&r), Reading::new(27, true));
        r[3] = 1;
        assert!(ajazz_mouse(&r).is_none());
    }
}
