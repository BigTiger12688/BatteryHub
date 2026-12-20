//! Receiver-specific battery requests derived from the upstream SteelSeries and
//! Razer drivers. Validating the HID interface is as important as the product ID.
mod corsair;
mod hyperx;
mod jabra_jbl;
mod peripherals;
mod razer;
mod rog;
use super::{Reading, lengths, query};
use crate::Device;
pub(super) use corsair::poll_receivers;
use hidapi::{DeviceInfo, HidApi, HidDevice};

fn aerox(pid: u16) -> Option<(u16, &'static str)> {
    Some(match pid {
        0x1838 | 0x183a => (0x1838, "SteelSeries Aerox 3 Wireless"),
        0x1878 | 0x187a => (0x1878, "SteelSeries Aerox 3 Wireless CS2 Dragon Lore"),
        0x1890 | 0x1892 => (0x1890, "SteelSeries Aerox 3 Wireless Gen 2"),
        0x1852 | 0x1854 => (0x1852, "SteelSeries Aerox 5 Wireless"),
        0x185c | 0x185e => (0x185c, "SteelSeries Aerox 5 Wireless Destiny 2"),
        0x1860 => (0x1860, "SteelSeries Aerox 5 Wireless Diablo IV"),
        0x1858 | 0x185a => (0x1858, "SteelSeries Aerox 9 Wireless"),
        0x1840 | 0x1842 => (0x1840, "SteelSeries Prime Wireless"),
        0x1848 | 0x184a => (0x1848, "SteelSeries Prime Mini Wireless"),
        _ => return None,
    })
}

fn aerox_reading(command: u8, gen2: bool, r: &[u8]) -> Option<Reading> {
    let [echo, status, rest @ ..] = r else {
        return None;
    };
    if command != *echo {
        return None;
    }
    if gen2 {
        let pct = *rest.first()?;
        if *status > 2 || (command == 0xd2 && *status == 0 && pct == 0) {
            return None;
        }
        Reading::new(pct, *status != 0)
    } else {
        let steps = status & 0x7f;
        if !(1..=21).contains(&steps) {
            return None;
        }
        Reading::new((steps - 1) * 5, status & 0x80 != 0)
    }
}

fn poll_aerox(d: &HidDevice, pid: u16) -> Option<Device> {
    let (receiver, name) = aerox(pid)?;
    let wired = pid != receiver;
    let command = if wired { 0x92 } else { 0xd2 };
    // SteelSeries GG can consume a reply. Retry briefly, but stop immediately
    // when the receiver tells us the mouse is asleep.
    for _ in 0..5 {
        let response = query(d, &[0, command], 100, |r| {
            if r.starts_with(&[0x40, 0xff]) {
                return Some(None);
            }
            (r.first() == Some(&command)).then(|| aerox_reading(command, receiver == 0x1890, r))
        });
        if let Some(reading) = response {
            return Some(reading?.device(
                format!("steelseries:{receiver:04x}"),
                name,
                "mouse",
                wired,
            ));
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Steel {
    Aerox,
    Rival,
    RivalPro,
    Arctis1,
    Arctis7,
    Arctis9,
    ArctisPro,
    NovaPro,
    Plus,
    Nova3,
    Nova5,
    Nova7,
    Nova7Steps,
    Buds,
    Elite,
    Omni,
}

impl Steel {
    fn model(pid: u16) -> Option<Self> {
        Some(match pid {
            0x1830 | 0x1872 | 0x172b | 0x1726 => Self::Rival,
            0x1880 => Self::RivalPro,
            0x12b3 | 0x12b6 | 0x12d7 => Self::Arctis1,
            0x1260 | 0x12ad | 0x1252 => Self::Arctis7,
            0x12c2 => Self::Arctis9,
            0x1290 => Self::ArctisPro,
            0x12e0 | 0x12e5 | 0x225d => Self::NovaPro,
            0x220e | 0x2212 | 0x2216 | 0x2236 => Self::Plus,
            0x2269 | 0x226d => Self::Nova3,
            0x2232 | 0x2253 => Self::Nova5,
            0x230a | 0x2317 => Self::Buds,
            0x2202 | 0x2206 | 0x220a | 0x223a | 0x227a | 0x22a4 => Self::Nova7Steps,
            0x22a1 | 0x227e | 0x2258 | 0x229e | 0x22ad | 0x22a9 | 0x22a5 | 0x22a7 => Self::Nova7,
            0x2244 => Self::Elite,
            0x2290 | 0x2270 => Self::Omni,
            _ if aerox(pid).is_some() => Self::Aerox,
            _ => return None,
        })
    }

    fn accepts(self, pid: u16, iface: i32, usage: (u16, u16)) -> bool {
        match self {
            Self::Arctis1 | Self::Arctis7 => usage == (0xff43, 0x0202),
            Self::Arctis9 | Self::ArctisPro => iface == 0,
            Self::NovaPro => iface == 4,
            Self::Aerox => iface == 3,
            Self::Rival if matches!(pid, 0x172b | 0x1726) => iface == 0,
            Self::Rival => iface == 3,
            Self::RivalPro => iface == 2,
            Self::Elite => iface == 3 && usage.0 == 0xffc0,
            _ => usage == (0xffc0, 1),
        }
    }

    fn name(self, pid: u16) -> &'static str {
        match self {
            Self::Aerox => "Aerox",
            Self::Rival if matches!(pid, 0x172b | 0x1726) => "Rival 650 Wireless",
            Self::Rival if pid == 0x1872 => "Rival 3 Wireless Gen 2",
            Self::Rival => "Rival 3 Wireless",
            Self::RivalPro => "Rival Pro",
            Self::Arctis1 => "Arctis 1 Wireless",
            Self::Arctis7 if pid == 0x1252 => "Arctis Pro",
            Self::Arctis7 => "Arctis 7",
            Self::Arctis9 => "Arctis 9",
            Self::ArctisPro => "Arctis Pro Wireless",
            Self::NovaPro => "Arctis Nova Pro Wireless",
            Self::Plus => "Arctis 7+",
            Self::Nova3 => "Arctis Nova 3P Wireless",
            Self::Nova5 => "Arctis Nova 5",
            Self::Nova7 | Self::Nova7Steps => "Arctis Nova 7",
            Self::Buds if pid == 0x2317 => "Arctis GameBuds X",
            Self::Buds => "Arctis GameBuds",
            Self::Elite => "Arctis Nova Elite",
            Self::Omni => "Arctis Nova Pro Omni",
        }
    }

    fn request(self) -> &'static [u8] {
        match self {
            Self::Rival => &[0, 0xaa, 1],
            Self::RivalPro => &[0, 0x92],
            Self::Arctis1 => &[6, 0x12],
            Self::Arctis7 => &[6, 0x18],
            Self::Arctis9 => &[0, 0x20],
            Self::ArctisPro => &[0, 0x41, 0xaa],
            Self::NovaPro => &[6, 0xb0],
            Self::Elite | Self::Omni => &[1, 0xb0],
            _ => &[0, 0xb0],
        }
    }

    fn decode(self, pid: u16, r: &[u8]) -> Option<Device> {
        let mouse = matches!(self, Self::Rival | Self::RivalPro);
        let key = if pid == 0x1726 { 0x172b } else { pid };
        let mut device = Device {
            key: format!("steelseries:{key:04x}"),
            name: format!("SteelSeries {}", self.name(pid)),
            kind: if mouse { "mouse" } else { "headset" }.into(),
            via: if pid == 0x172b {
                super::CABLE
            } else if matches!(
                self,
                Self::Elite | Self::Omni | Self::RivalPro | Self::ArctisPro
            ) {
                "Base station"
            } else {
                super::WIRELESS
            }
            .into(),
            grace_sec: if mouse { 1800 } else { 0 },
            ..Device::default()
        };
        let steps = |x: u8| (x <= 4).then(|| x * 25);
        let (connected, percent, charging) = match self {
            Self::Rival if r.len() >= 3 => (true, r[0], r[2] != 0),
            Self::RivalPro if r.starts_with(&[0x92, 0]) => (true, *r.get(2)?, false),
            Self::Arctis1 if r.len() >= 4 => (r[2] != 1, r[3], false),
            Self::Arctis7 if r.len() >= 3 => (r[2] != 0, r[2], false),
            Self::Arctis9 if r.len() >= 5 => {
                let raw = u16::from(r[3]).clamp(0x64, 0x9a);
                (true, ((raw - 0x64) * 100 / 0x36) as u8, r[4] == 1)
            }
            Self::ArctisPro => match *r.first()? {
                2 => (false, 0, false),
                4 => (true, steps(*r.get(1)?)?, false),
                _ => return None,
            },
            Self::NovaPro if r.len() >= 16 => {
                if r[6] > 8 && r[15] != 1 {
                    return None;
                }
                (r[15] != 1, (u16::from(r[6]) * 100 / 8) as u8, r[15] == 2)
            }
            Self::Plus if r.len() >= 7 => (
                r[1] != 1,
                if r[1] == 1 { 0 } else { steps(r[2])? },
                r[3] == 1,
            ),
            Self::Nova3 | Self::Nova5 if r.len() >= 7 => (r[1] != 2, r[3], r[4] == 1),
            Self::Nova7 | Self::Nova7Steps if r.len() >= 7 => {
                let level = if self == Self::Nova7Steps && r[3] != 0 {
                    steps(r[2])?
                } else {
                    r[2]
                };
                (r[3] != 0, level, matches!(r[3], 1 | 2))
            }
            Self::Buds if r.len() >= 7 => {
                let active = [(r[3], r[5]), (r[4], r[6])]
                    .into_iter()
                    .filter_map(|(state, level)| (state == 3 && level <= 100).then_some(level))
                    .min();
                (active.is_some(), active.unwrap_or(0), false)
            }
            Self::Elite if r.len() >= 16 && r.starts_with(&[1, 0xb0]) => {
                (r[14] != 1, r[6], r[14] == 2 || r[15] == 2)
            }
            Self::Omni if r.len() >= 17 && r.starts_with(&[1, 0xb0]) => (
                r[14] == 8 && r[15] != 1,
                if r[6] == 99 { 100 } else { r[6] },
                r[15] == 2,
            ),
            _ => return None,
        };
        if connected && percent > 100 {
            return None;
        }
        device.connected = connected;
        if connected {
            device.percent = i32::from(percent);
            device.charging = charging;
        }
        Some(device)
    }

    fn poll(self, d: &HidDevice, pid: u16) -> Option<Device> {
        if self == Self::Aerox {
            return poll_aerox(d, pid);
        }
        if self == Self::ArctisPro {
            // The wireless base station has separate link-state and level reads.
            let state = query(d, self.request(), 500, |r| {
                r.first().copied().filter(|s| matches!(s, 2 | 4))
            })?;
            let level = if state == 4 {
                query(d, &[0, 0x40, 0xaa], 500, |r| {
                    r.first().copied().filter(|x| *x <= 4)
                })?
            } else {
                0
            };
            return self.decode(pid, &[state, level]);
        }
        query(d, self.request(), 800, |r| self.decode(pid, r))
    }
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    match vid {
        0x1b1c => corsair::matched(pid),
        0x03f0 | 0x0951 => hyperx::model(vid, pid).is_some(),
        0x1038 => Steel::model(pid).is_some(),
        0x1532 => razer::matched(pid),
        0x0b05 => rog::matched(pid),
        0x0b0e | 0x0ecb => jabra_jbl::matched(vid, pid),
        _ => peripherals::matched(vid, pid),
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    if peripherals::matched(vid, pid) {
        return peripherals::poll(api, info, usage);
    }
    if vid == 0x0b05 {
        return rog::poll(api, info, usage);
    }
    if matches!(vid, 0x0b0e | 0x0ecb) {
        return jabra_jbl::poll(api, info, usage);
    }
    if matches!(vid, 0x03f0 | 0x0951) {
        return hyperx::poll(api, info, usage);
    }
    if vid == 0x1532 {
        return razer::poll(api, info, usage);
    }
    if vid != 0x1038 {
        return None;
    }
    let model = Steel::model(pid)?;
    if !model.accepts(pid, info.interface_number(), usage) {
        return None;
    }
    let (input, output, _) = lengths(info)?;
    if input == 0 || usize::from(output) < model.request().len() {
        return None;
    }
    model.poll(&info.open_device(api).ok()?, pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steelseries_receivers_require_the_correct_collection() {
        assert!(!matched(0x1038, 0xabcd));
        assert!(!matched(0x1000, 0x1838));
        assert!(!Steel::Aerox.accepts(0x1838, 0, (1, 2)));
        assert!(!Steel::Nova7.accepts(0x22a1, 3, (0xff43, 2)));
        assert!(Steel::Nova7.accepts(0x22a1, 3, (0xffc0, 1)));
    }

    #[test]
    fn nova_states_and_gamebuds() {
        let offline = Steel::Nova5
            .decode(0x2232, &[0xb0, 2, 0, 255, 1, 0, 0])
            .unwrap();
        assert!(!offline.connected);
        assert!(!offline.charging);
        assert_eq!(offline.percent, -1);
        let discrete = Steel::Nova7Steps
            .decode(0x2202, &[0xb0, 0, 3, 2, 0, 0, 0])
            .unwrap();
        assert_eq!(discrete.percent, 75);
        assert!(discrete.charging);
        let buds = Steel::Buds
            .decode(0x230a, &[0xb0, 0, 0, 3, 3, 84, 30])
            .unwrap();
        assert_eq!(buds.percent, 30);
        let single = Steel::Buds
            .decode(0x2317, &[0xb0, 0, 0, 3, 0, 84, 30])
            .unwrap();
        assert_eq!(single.percent, 84);
        assert!(Steel::Buds.decode(0x2317, &[0xb0, 0]).is_none());
    }
    #[test]
    fn aerox_steps_echo_and_sleep() {
        assert_eq!(
            aerox_reading(0xd2, false, &[0xd2, 0x0a]),
            Reading::new(45, false)
        );
        assert_eq!(
            aerox_reading(0x92, false, &[0x92, 0x8b]),
            Reading::new(50, true)
        );
        assert_eq!(
            aerox_reading(0xd2, true, &[0xd2, 2, 100]),
            Reading::new(100, true)
        );
        assert!(aerox_reading(0xd2, false, &[0x92, 0x8b]).is_none());
        assert!(aerox_reading(0xd2, true, &[0xd2, 0, 0]).is_none());
        assert!(aerox_reading(0xd2, true, &[0xd2, 0, 255]).is_none());
    }
}
