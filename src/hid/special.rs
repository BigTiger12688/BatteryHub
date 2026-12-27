//! HID collection selection, calibration and checksums used by rule transactions.
use super::{DeviceInfo, HidApi, HidDevice};
use crate::hid::traffic::MonitorIo as _;
use std::{thread, time::Duration};
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::flow::adapter(vid, pid, "Special")
        || ((1..=65534).contains(&pid)
            && super::engine::snapshot()
                .adapters
                .get(&format!("{vid:04X}:*"))
                .is_some_and(|v| v.adapter == "Special"))
}

pub(super) fn feature(d: &HidDevice, len: usize, req: &[u8], wait: u64) -> Option<Vec<u8>> {
    feature_exchange(d, len, req, wait).ok()?
}

// Some devices answer a successful SET with an input event even if the
// matching GET returned nothing. Keep a failed submission distinct.
pub(super) fn feature_exchange(
    d: &HidDevice,
    len: usize,
    req: &[u8],
    wait: u64,
) -> hidapi::HidResult<Option<Vec<u8>>> {
    if len < req.len() || len > 1024 || req.is_empty() {
        return Err(hidapi::HidError::HidApiErrorEmpty);
    }
    let mut buf = vec![0; len];
    buf[..req.len()].copy_from_slice(req);
    d.monitor_set(&buf)?;
    thread::sleep(Duration::from_millis(wait));
    buf[1..].fill(0);
    let n = d.monitor_get(&mut buf).unwrap_or(0);
    if n == 0 || n > buf.len() || buf[0] != req[0] {
        return Ok(None);
    }
    buf.truncate(n);
    Ok(Some(buf))
}

pub(super) fn sibling<'a>(
    api: &'a HidApi,
    c: &DeviceInfo,
    page: u16,
    usage: Option<u16>,
) -> Option<&'a DeviceInfo> {
    let receiver = super::discovery::Receiver::new(api, c);
    let mut set = api.device_list().filter(|i| {
        i.usage_page() == page
            && usage.is_none_or(|u| u == i.usage())
            && receiver.contains(i)
            && !super::blocked(i)
    });
    let s = set.next()?;
    set.next().is_none().then_some(s)
}

pub(super) fn crc16(buf: &[u8], init: u16) -> u16 {
    super::flow::packets::crc(buf, init)
}
pub(super) fn interpolate(mv: u16, table: &[(u16, u8)]) -> u8 {
    for pair in table.windows(2) {
        let [(lo, a), (hi, b)] = [pair[0], pair[1]];
        if mv <= lo {
            return a;
        }
        if mv <= hi {
            let delta = f32::from(mv - lo) / f32::from(hi - lo);
            return (f32::from(a) + delta * (f32::from(b) - f32::from(a))).round() as u8;
        }
    }
    table.last().map_or(0, |x| x.1)
}

#[derive(Default)]
pub(super) struct Trend {
    point: Option<u16>,
    charging: bool,
}
impl Trend {
    pub(super) fn update(&mut self, mv: u16, [start, rise, fall]: [u16; 3]) -> bool {
        let Some(last) = self.point else {
            self.charging = mv >= start;
            self.point = Some(mv);
            return self.charging;
        };
        if self.charging {
            self.charging = mv.saturating_add(fall) > last;
            self.point = Some(if self.charging { last.max(mv) } else { mv });
        } else {
            self.charging = mv >= last.saturating_add(rise);
            self.point = Some(if self.charging { mv } else { last.min(mv) });
        }
        self.charging
    }
}

pub(super) fn receiver_key(path: &str) -> Option<String> {
    let path = path.to_ascii_lowercase();
    let mut fields = path.split('#');
    let hw = fields.nth(1)?;
    let hw = hw.split_once("&col").map_or(hw, |p| p.0);
    let instance = fields.next()?.rsplit_once('&')?.0;
    Some(format!("{hw}#{instance}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trend_tracks_both_dock_thresholds() {
        let mut state = Trend::default();
        assert_eq!(
            [3800, 3790, 3839, 3840, 3900, 3881, 3880].map(|v| state.update(v, [4250, 50, 20])),
            [false, false, false, true, true, true, false]
        );
        assert!(Trend::default().update(4250, [4250, 50, 20]));
    }
    #[test]
    fn receiver_and_status_checks() {
        assert_eq!(
            receiver_key("hid#vid_3367&pid_1961&col01#8&999&0&0001#x"),
            receiver_key("hid#vid_3367&pid_1961&col02#8&999&0&0002#x")
        );
        let cfg = super::super::engine::config("361D:0100");
        let flow = &cfg.flows[0];
        assert_eq!(
            [3000u16, 3620, 3740, 3880, 4380].map(|mv| {
                let [lo, hi] = mv.to_le_bytes();
                flow.decode_samples(&[vec![], vec![lo, hi, 255, 0, 1]])
                    .unwrap()
                    .percent
            }),
            [0, 5, 25, 50, 100]
        );
    }
    #[test]
    fn tagged_frames_reject_corruption() {
        let cfg = super::super::engine::config("3654:6901");
        let f = &cfg.flows[0];
        let d = f
            .decode_echo(|q| {
                assert_eq!(crc16(&q[1..12], 65535).to_be_bytes(), q[12..]);
                let mut r = vec![254, q[2], 16, 0, 2, 0, 1, 3, 0, 1, 1, 151];
                r.extend(crc16(&r, 65535).to_be_bytes());
                r
            })
            .unwrap();
        assert_eq!((d.percent, d.charging), (23, true));
        assert!(
            f.decode_echo(|q| vec![254, q[2], 16, 0, 2, 0, 1, 3, 0, 1, 1, 151, 0, 0])
                .is_none()
        );
        assert!(!matched(0x1915, 0xAC0B));
    }
    #[test]
    fn reject_bad_voltage() {
        let cfg = super::super::engine::config("04A5:8006");
        for (mv, p) in [(3890u16, 50), (4100, 88)] {
            let [lo, hi] = mv.to_le_bytes();
            assert_eq!(cfg.flows[0].simulate(&[lo, hi, 0]).unwrap().1.percent, p)
        }
        assert!(cfg.flows[0].simulate(&[1, 0, 50]).is_none());
    }
}
