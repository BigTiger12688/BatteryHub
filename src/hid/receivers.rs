//! AJAZZ, AULA, MCHOSE and DAREU receivers. A shared USB ID can serve
//! unrelated devices, so verify the expected collection before any request.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, product, query, read_until, vgn,
};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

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

fn sonix(r: &[u8], f99: bool) -> Option<Reading> {
    if !r.starts_with(&[0x55, 0x10]) || r.get(25).copied()? == 0 {
        return None;
    }
    if f99
        && (r.len() != 32 || r[2..4] != [0x18, 0] || r[12..16] != [0x45, 12, 10, 0x80] || r[26] > 1)
    {
        return None;
    }
    Reading::new(r[25], f99 && r[26] == 1)
}

fn f99_query(d: &HidDevice) -> Option<Reading> {
    let reading = query(d, &[0, 0xAA, 0x10, 0x18], 750, |r| sonix(r, true))?;
    // F99 MAX responds to a second page request at offset 0x18.
    query(d, &[0, 0xAA, 0x10, 0x18, 0x18, 0, 0, 1], 750, |r| {
        (r.len() == 32 && r.starts_with(&[0x55, 0x10, 0x18, 0x18, 0, 0, 1])).then_some(reading)
    })
}

fn checksum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0u8, u8::wrapping_add)
}

type HeroFrame = [u8; 20];

// Four 14-byte payloads carry a single 56-byte battery request. The upper
// bits of bytes 2, 3 and 4 encode a counter, starting at one for this read.
fn hero_request() -> [HeroFrame; 5] {
    let mut message = [0; 56];
    message[..5].copy_from_slice(&[9, 0x87, 0, 0, 1]);
    std::array::from_fn(|n| {
        let idx = (n + 1) as u8;
        let mut f = [0; 20];
        f[..5].copy_from_slice(&[
            9,
            0x66,
            5 | ((idx & 4) << 5),
            idx | ((idx & 2) << 6),
            (if n == 4 { 8 } else { 14 }) | ((idx & 1) << 7),
        ]);
        if n < 4 {
            f[5..19].copy_from_slice(&message[n * 14..n * 14 + 14]);
            f[19] = checksum(&f[1..19]);
        } else {
            f[12] = 0xFFu8.wrapping_sub(checksum(&message));
            f[13] = checksum(&f[1..13]);
        }
        f
    })
}
fn hero_ack(frame: &HeroFrame) -> HeroFrame {
    let mut ack = [0; 20];
    ack[..5].copy_from_slice(&frame[..5]);
    ack[4] &= 0x80;
    ack[5] = checksum(&ack[1..5]);
    ack
}
#[derive(Default)]
struct HeroStatus {
    value: Option<Reading>,
    reply: bool,
    done: bool,
}
impl HeroStatus {
    // Reply fragments may interleave with request acknowledgements. A
    // checksum error withholds the ACK so the device can resend the frame.
    fn receive(&mut self, f: &HeroFrame) -> Option<HeroFrame> {
        if f[..2] != [9, 0x66] {
            return None;
        }
        match f[4] & 0x7F {
            14 if f[19] == checksum(&f[1..19]) => {
                if f[3] & 127 == 1 {
                    self.reply = false;
                    if f[5] == 0x87 && (1..=100).contains(&f[11]) {
                        self.value = Reading::new(f[11], f[12] & 16 != 0);
                        self.reply = true;
                    } else if f[5..7] == [0xFE, 5] && f[7] > 0 && self.value.is_none() {
                        self.value = Reading::new(f[7], f[8] & 16 != 0);
                    }
                }
            }
            7 => {
                self.done |= self.reply;
                self.reply = false;
            }
            _ => return None,
        }
        Some(hero_ack(f))
    }
}

fn hero(d: &HidDevice) -> Option<Reading> {
    const RESEND: Duration = Duration::from_millis(150);
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut status = HeroStatus::default();
    let messages = hero_request();
    let mut index = 0;
    let mut next_send = Instant::now();
    let mut buf = [0; 1024];
    while Instant::now() < deadline {
        if let Some(frame) = messages.get(index) {
            if Instant::now() >= next_send {
                d.write(frame).ok()?;
                next_send = Instant::now() + RESEND;
            }
        } else if status.done {
            break;
        } else {
            next_send = deadline;
        }
        let wait = next_send
            .min(deadline)
            .saturating_duration_since(Instant::now());
        let n = d
            .read_timeout(&mut buf, wait.as_millis().max(1) as i32)
            .ok()?;
        if n < 20 || buf[..2] != [9, 0x66] {
            continue;
        }
        let frame: &HeroFrame = buf[..20].try_into().ok()?;
        if let Some(sent) = messages.get(index)
            && frame[..6] == hero_ack(sent)[..6]
        {
            index += 1;
            next_send = Instant::now();
        } else if let Some(ack) = status.receive(frame) {
            d.write(&ack).ok()?;
        }
    }
    if index != messages.len() {
        return None;
    }
    status.value
}

// AULA, Redragon and MCHOSE reuse the BY receiver's product IDs. Identify
// the paired model using the six-byte M HUB code, never the USB ID alone.
const BY_MODELS: &[([u8; 6], &str)] = &[
    ([0x03, 0x00, 0x00, 0x00, 0x02, 0x1C], "MCHOSE G87"),
    ([0x03, 0x00, 0x00, 0x00, 0x00, 0x77], "MCHOSE K99"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0xDF], "MCHOSE K99 V2"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0x32], "MCHOSE G98"),
    ([0x03, 0x00, 0x00, 0x00, 0x00, 0xD6], "MCHOSE X75"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x03], "MCHOSE G98 Pro"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0xC6], "MCHOSE X75 V2"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0x15], "MCHOSE G75 Pro"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x18], "MCHOSE G98 V2"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x2B], "MCHOSE UT98"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x01], "MCHOSE Z75"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x09], "MCHOSE Z75S"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0xC7], "MCHOSE KX75"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0x74], "MCHOSE GX87"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0xED], "MCHOSE GX87 V2"),
    ([0x03, 0x00, 0x00, 0x00, 0x01, 0x35], "MCHOSE K87"),
    ([0x03, 0x00, 0x00, 0x00, 0x03, 0x35], "MCHOSE G75 V2"),
    ([0x0A, 0x00, 0x00, 0x00, 0x00, 0x34], "MCHOSE G87 V2"),
    ([0x03, 0x00, 0x00, 0x00, 0x00, 0x6A], "Redragon Horus Pro"),
    (
        [0x03, 0x00, 0x00, 0x00, 0x03, 0xDA],
        "Redragon Horus Pro V2",
    ),
];

fn by_valid(r: &[u8], cmd: u8) -> bool {
    r.len() >= 20
        && r[0] == 0x13
        && r[1] & 127 == cmd
        && r[4..19].iter().any(|b| *b != 0)
        && (r[19] == checksum(&r[..19]) || (r[19] == 0 && r[2..4] == [1, 0]))
}
fn by_model(r: &[u8]) -> Option<&'static str> {
    if !by_valid(r, 5) {
        return None;
    }
    [5, 4].into_iter().find_map(|offset| {
        BY_MODELS
            .iter()
            .find(|(code, _)| r[offset..offset + 6] == *code)
            .map(|(_, name)| *name)
    })
}
fn by_request(cmd: u8, index: u8) -> [u8; 20] {
    let mut frame = [0; 20];
    frame[..3].copy_from_slice(&[0x13, cmd, index]);
    frame[19] = checksum(&frame[..19]);
    frame
}

fn by_keyboard(r: &[u8]) -> Option<Reading> {
    if !by_valid(r, 0x4A) || r[5] == 0 {
        return None;
    }
    Reading::new(r[5], r[6] >> 4 == 1)
}

#[derive(Default)]
struct ByAttempts {
    answered: bool,
    first: Option<Instant>,
    misses: u8,
    backoffs: u8,
    retry: Option<Instant>,
}
impl ByAttempts {
    fn record(&mut self, ok: bool, now: Instant) {
        self.answered |= ok;
        if self.answered {
            self.retry = None;
            return;
        }
        let first = *self.first.get_or_insert(now);
        self.misses = self.misses.saturating_add(1);
        if self.misses >= 3 && now.duration_since(first) >= Duration::from_secs(300) {
            self.retry =
                Some(now + Duration::from_secs((300u64 << self.backoffs.min(4)).min(3600)));
            self.backoffs = self.backoffs.saturating_add(1);
        }
    }
}

fn by_poll(api: &HidApi, info: &DeviceInfo, key: String) -> Option<Device> {
    static ATTEMPTS: Mutex<BTreeMap<String, ByAttempts>> = Mutex::new(BTreeMap::new());
    let apple = info.vendor_id() == 0x05AC;
    // 05AC:024F is shared with SONiX products. Require both collections on
    // the same interface and reject ambiguous duplicate receivers.
    if apple {
        let feature = super::special::sibling(api, info, 0xFF04, Some(2))?;
        if feature.interface_number() != 1 || !matches!(lengths(feature), Some((0, 0, 1..))) {
            return None;
        }
    }
    let id = super::opaque(info.path().to_bytes());
    if ATTEMPTS
        .lock()
        .ok()?
        .get(&id)
        .and_then(|s| s.retry)
        .is_some_and(|next| Instant::now() < next)
    {
        return None;
    }
    let d = info.open_device(api).ok()?;
    let raw = product(info, "");
    let generic = raw.contains("2.4G Wireless Receiver") || raw.contains("MCHOSE 2.4G Wireless");
    let model = if generic || apple {
        query(&d, &by_request(5, 0), 1300, by_model)
    } else {
        None
    };
    let default = if apple && !generic && !raw.is_empty() {
        raw.as_str()
    } else if apple || info.vendor_id() == 0x41E4 {
        "MCHOSE wireless keyboard"
    } else if !generic && !raw.is_empty() {
        raw.as_str()
    } else {
        "AULA wireless keyboard"
    };
    // Keep a single four-second budget even with unrelated push packets.
    let end = Instant::now() + Duration::from_secs(4);
    let result = (0..4).find_map(|index| {
        let left = end.checked_duration_since(Instant::now())?;
        let wait = left.as_millis().clamp(1, 1300) as u64;
        query(&d, &by_request(0x4A, index & 1), wait, by_keyboard)
    });
    ATTEMPTS
        .lock()
        .ok()?
        .entry(id)
        .or_default()
        .record(result.is_some(), Instant::now());
    let level = result?;
    let mut device = level.device(key, model.unwrap_or(default), "keyboard", false);
    // G98 V2 returns a placeholder while charging.
    if level.charging && level.percent < 100 {
        device.percent = -1;
    }
    Some(device)
}

fn modern_mouse(r: &[u8]) -> Option<Reading> {
    if !r.starts_with(&[0x4D, 1]) || r.get(4..6)? != [0, 9] || r[3] < 14 {
        return None;
    }
    let end = 8 + usize::from(r[3]);
    if *r.get(end)? != r[2..end].iter().fold(0, |a, b| a ^ b)
        || r[8..10] != [0x37, 0x38]
        || !matches!(r[18], 1 | 2)
    {
        return None;
    }
    Reading::new(r[20], r[19] == 1)
}

fn a5_decode(r: &[u8]) -> Option<Reading> {
    match r.strip_prefix(&[0]).unwrap_or(r) {
        [0xA1, _, _, _, 0, 0x83, charge, pct, ..] => Reading::new(*pct, *charge != 0),
        _ => None,
    }
}

fn a5(d: &HidDevice) -> Option<Reading> {
    let mut req = [0u8; 65];
    req[3..7].copy_from_slice(&[2, 2, 0, 0x83]);
    for attempt in 0..8 {
        if matches!(attempt, 0 | 3) {
            d.send_feature_report(&req).ok()?;
        }
        thread::sleep(Duration::from_millis(34));
        let mut reply = [0u8; 65];
        if let Ok(n) = d.get_feature_report(&mut reply)
            && let Some(level) = a5_decode(&reply[..n])
        {
            return Some(level);
        }
    }
    None
}

// The EM901X replies on a different collection from the query. Never mix
// sibling collections when two devices of the same model are attached.
fn em901x(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    let siblings = || {
        api.device_list().filter(|c| {
            c.vendor_id() == 0x260D
                && c.product_id() == info.product_id()
                && c.interface_number() == 1
        })
    };
    if siblings()
        .filter(|c| (c.usage_page(), c.usage()) == (0xFF01, 0))
        .count()
        != 1
    {
        return None;
    }
    let mut features = siblings().filter(|c| {
        (c.usage_page(), c.usage()) == (0xFF02, 2) && lengths(c).is_some_and(|(_, _, f)| f == 17)
    });
    let feature = features.next()?;
    if features.next().is_some() {
        return None;
    }
    let rx = info.open_device(api).ok()?;
    let tx = feature.open_device(api).ok()?;
    tx.send_feature_report(&vgn::da_request(4)).ok()?;
    read_until(&rx, 1000, |r| {
        if r.len() != 17 || !r.starts_with(&[9, 4, 0]) {
            return None;
        }
        Reading::new(r[6], r[7] != 0)
    })
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let (i, o, f) = lengths(info)?;
    let iface = info.interface_number();
    let open = || info.open_device(api).ok();
    let name = |fallback| product(info, fallback);
    let key = format!("hid:{vid:04X}:{pid:04X}");
    match (vid, pid, usage) {
        (0x372E, 0x106C, (0xFF60, 0x61))
            if (20..=1024).contains(&i) && (20..=1024).contains(&o) =>
        {
            Some(hero(&open()?)?.device(key, "AULA HERO 68 Air", "keyboard", false))
        }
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
        (0x0C45, 0xFEFC, (0xFF80, 1)) if (i, o) == (33, 33) => {
            let d = open()?;
            let ask = || query(&d, &[0, 0xAA, 0x10], 750, |r| sonix(r, false));
            Some(
                ask()
                    .or_else(ask)?
                    .device(key, &name("Wireless keyboard"), "keyboard", false),
            )
        }
        (0x05AC, 0x024F, (0xFF60, 0x61))
            if iface == 3
                && (i, o) == (33, 33)
                && name("").eq_ignore_ascii_case("F99 MAX Dongle") =>
        {
            let d = open()?;
            Some(f99_query(&d).or_else(|| f99_query(&d))?.device(
                key,
                "AULA F99 MAX",
                "keyboard",
                false,
            ))
        }
        (0x38A6, 1, (0xFF90, 1))
            if iface == 0 && (i, o, f) == (64, 64, 0) && name("") == "AULA-A7Pro" =>
        {
            let level = query(&open()?, &[0x55, 0x65, 1], 750, |r| match r {
                [0x55, 0x65, pct, state @ (0 | 2), ..] if r.len() == 64 => {
                    Reading::new(*pct, *state == 0 && *pct < 100)
                }
                _ => None,
            })?;
            Some(level.device(key, "AULA A7Pro", "headset", false))
        }
        (0x3554 | 0x41E4, _, (0xFF02 | 0xFF04, 2))
            if (20..=1024).contains(&i) && (20..=1024).contains(&o) =>
        {
            by_poll(api, info, key)
        }
        (0x05AC, 0x024F, (0xFF02, 2)) if iface == 1 && (i, o) == (20, 20) => {
            by_poll(api, info, key)
        }
        (0x3837, 0x1014 | 0x1018 | 0x1016 | 0x102C | 0x102D | 0x4028, (0xFF01 | 0xFF0B, 1))
            if (i, o) == (64, 64) =>
        {
            let d = open()?;
            let ask = || query(&d, &[0x4D, 1, 1, 0, 0, 9, 0, 0, 8], 400, modern_mouse);
            let level = ask().or_else(ask)?;
            let key = if pid == 0x4028 {
                "hid:3837:1014".into()
            } else {
                key
            };
            Some(level.device(key, &name("MCHOSE mouse"), "mouse", pid == 0x4028))
        }
        (0x2023, _, (0xFFFF, _)) if iface == 2 && f == 65 => Some(a5(&open()?)?.device(
            "mchose:a5".into(),
            "MCHOSE A5 Pro / Pro Max",
            "mouse",
            matches!(pid, 0xF017 | 0xF019),
        )),
        (0x260D, 0x1154 | 0x1196, (0xFF02, 2)) if iface == 1 && (i, o) == (17, 17) => {
            let level = query(&open()?, &vgn::da_request(4), 1000, |r| {
                if !vgn::valid_da_reply(r, 4) {
                    return None;
                }
                Some(Reading::new(r[6], r[7] != 0)?.voltage(u16::from_be_bytes([r[8], r[9]])))
            })?;
            Some(level.device(
                "dareu:a950".into(),
                "DAREU A950 Wing",
                "mouse",
                pid == 0x1196,
            ))
        }
        (0x260D, 0x1074 | 0x1090, (0xFF01, 0)) if iface == 1 && i == 17 => {
            Some(em901x(api, info)?.device(
                "dareu:em901x".into(),
                "DAREU EM901X",
                "mouse",
                pid == 0x1090,
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_all_codes_at_either_offset_and_bad_echo() {
        assert_eq!(BY_MODELS.len(), 20);
        for (code, name) in BY_MODELS {
            for offset in [4, 5] {
                let mut r = by_request(0x85, 1);
                r[offset..offset + 6].copy_from_slice(code);
                r[19] = 0;
                assert_eq!(by_model(&r), Some(*name));
                r[2] = 0;
                r[19] = checksum(&r[..19]);
                assert_eq!(by_model(&r), Some(*name));
                r[19] ^= 1;
                assert_eq!(by_model(&r), None);
            }
        }
        assert!(by_model(&by_request(5, 0)).is_none());
        assert!(by_keyboard(&by_request(0x4A, 1)).is_none());
        assert_eq!(by_request(0x4A, 1)[19], 0x5E);
    }

    #[test]
    fn by_unresponsive_receiver_backs_off_until_success() {
        let mut attempts = ByAttempts::default();
        let t = Instant::now();
        attempts.record(false, t);
        attempts.record(false, t + Duration::from_secs(100));
        assert!(attempts.retry.is_none());
        attempts.record(false, t + Duration::from_secs(301));
        assert_eq!(attempts.retry, Some(t + Duration::from_secs(601)));
        attempts.record(true, t + Duration::from_secs(602));
        assert!(attempts.retry.is_none());
    }

    #[test]
    fn hero_battery_request_counter_and_ack() {
        let frames = hero_request();
        assert_eq!(&frames[0][..10], &[9, 0x66, 5, 1, 0x8E, 9, 0x87, 0, 0, 1]);
        assert_eq!(&frames[1][..5], &[9, 0x66, 5, 0x82, 14]);
        assert_eq!(&frames[4][..5], &[9, 0x66, 0x85, 5, 0x88]);
        assert_eq!(frames[4][12], 0x6E);
        assert_eq!(frames[4][13], checksum(&frames[4][1..13]));
        for f in &frames[..4] {
            assert_eq!(f[19], checksum(&f[1..19]));
        }
        assert_eq!(&hero_ack(&frames[0])[..6], &[9, 0x66, 5, 1, 0x80, 0xEC]);
        assert_ne!(hero_ack(&frames[0]), hero_ack(&frames[1]));
    }

    #[test]
    fn hero_acks_good_fragments_and_prefers_reply_to_push() {
        let mut status = HeroStatus::default();
        let mut f = [0; 20];
        f[..9].copy_from_slice(&[9, 0x66, 5, 1, 14, 0xFE, 5, 23, 0]);
        f[19] = checksum(&f[1..19]);
        assert_eq!(status.receive(&f), Some(hero_ack(&f)));
        assert_eq!(status.value, Reading::new(23, false));
        f[5..13].copy_from_slice(&[0x87, 0, 0, 1, 0, 2, 71, 0x10]);
        assert!(status.receive(&f).is_none());
        assert_eq!(status.value, Reading::new(23, false));
        f[19] = checksum(&f[1..19]);
        assert!(status.receive(&f).is_some());
        assert_eq!(status.value, Reading::new(71, true));
        assert!(!status.done);
        f[4] = 7;
        assert!(status.receive(&f).is_some());
        assert!(status.done);
    }

    #[test]
    fn sonix_requires_f99_identity_on_shared_usb_id() {
        let mut r = [0; 32];
        r[..4].copy_from_slice(&[0x55, 0x10, 0x18, 0]);
        r[25..27].copy_from_slice(&[53, 1]);
        assert_eq!(sonix(&r, false), Reading::new(53, false));
        assert!(sonix(&r, true).is_none());
        r[12..16].copy_from_slice(&[0x45, 12, 10, 0x80]);
        assert_eq!(sonix(&r, true), Reading::new(53, true));
        r[25] = 0;
        assert!(sonix(&r, true).is_none());
    }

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

    #[test]
    fn aula_and_mchose_checksum_variants() {
        let mut r = [0; 20];
        r[..7].copy_from_slice(&[0x13, 0xCA, 0, 0, 0, 36, 0x10]);
        assert!(by_keyboard(&r).is_none());
        r[19] = r[..19].iter().copied().fold(0u8, u8::wrapping_add);
        assert_eq!(by_keyboard(&r), Reading::new(36, true));
        r[19] = 0;
        r[2] = 1;
        assert_eq!(by_keyboard(&r), Reading::new(36, true));
        r[5] = 0;
        assert!(by_keyboard(&r).is_none());
    }

    #[test]
    fn modern_mouse_verifies_length_link_and_checksum() {
        let mut r = [0; 64];
        r[..10].copy_from_slice(&[0x4D, 1, 1, 14, 0, 9, 0, 0, 0x37, 0x38]);
        r[18..21].copy_from_slice(&[2, 0, 73]);
        r[22] = r[2..22].iter().fold(0, |a, b| a ^ b);
        assert_eq!(modern_mouse(&r), Reading::new(73, false));
        assert!(modern_mouse(&r[..22]).is_none());
        r[18] = 0;
        r[22] ^= 2;
        assert!(modern_mouse(&r).is_none());
        r[18] = 2;
        assert!(modern_mouse(&r).is_none());
        r[3] = 255;
        assert!(modern_mouse(&r).is_none());
    }

    #[test]
    fn first_gen_a5_ignores_unsupported_or_sentinel_reply() {
        let mut r = [0, 0xA1, 0, 0, 2, 0, 0x83, 1, 32];
        assert_eq!(a5_decode(&r), Reading::new(32, true));
        assert_eq!(a5_decode(&r[1..]), Reading::new(32, true));
        r[1] = 0xA3;
        assert!(a5_decode(&r).is_none());
        r[1] = 0xA1;
        r[8] = 255;
        assert!(a5_decode(&r).is_none());
    }
}
