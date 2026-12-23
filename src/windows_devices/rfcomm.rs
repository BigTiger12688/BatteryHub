//! RFCOMM clients. Service UUIDs only, no hard-coded channels or pairing.
//! Socket I/O is non-blocking with one absolute deadline for all fallbacks.
use super::{bluetooth::Group, earbuds::Parts, protocols as codec};
use std::{
    ptr::{from_ref, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{Devices::Bluetooth::*, Networking::WinSock::*},
    core::GUID,
};

const SPP: u128 = 0x00001101_0000_1000_8000_00805f9b34fb;
const FAST_PAIR: u128 = 0xdf21fe2c_2515_4fdb_8886_f12c4d67927c;
const MOTO: [u128; 2] = [
    0xfc9d9fe0_4899_11ee_be56_0242ac120002,
    0x00009fe0_4899_11ee_be56_0242ac120002,
];
const GALAXY: u128 = 0x2e73a4ad_332d_41fc_90e2_16bef06523f2;
const LEGACY: u128 = 0x00001102_0000_1000_8000_00805f9b34fd;
const NT_LINK: u128 = 0xaeac4a03_dff5_498f_843a_34487cf133eb;
const MDR: [u128; 2] = [
    0x96cc203e_5068_46ad_b32d_e316f5e069ba,
    0x956c7b26_d49a_4ba8_b03f_b17d393cb6e2,
];

#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    Sony(bool),
    Galaxy,
    Huawei,
    Nothing,
    Moto,
    Soundcore(String, Vec<u128>),
    Marshall,
    Jbl,
    Apple(u16),
}

impl Model {
    pub(super) fn rule(&self) -> &'static str {
        match self {
            Self::Sony(_) => "sony",
            Self::Galaxy => "galaxy",
            Self::Huawei => "huawei",
            Self::Nothing => "nothing",
            Self::Moto => "moto",
            Self::Soundcore(..) => "soundcore",
            Self::Marshall => "marshall",
            Self::Jbl => "jbl",
            Self::Apple(_) => "apple",
        }
    }
}
pub fn identify(group: &Group) -> Option<Model> {
    let n = group.name.to_ascii_lowercase();
    let s = &group.services;
    if let Some(model) = group.apple_model {
        return Some(Model::Apple(model));
    }
    if group.sony
        && (group.audio_target()
            || MDR.iter().any(|id| s.contains(id))
            || ["wh-", "wf-", "wi-", "linkbuds", "ult wear"]
                .iter()
                .any(|p| n.contains(p)))
    {
        return Some(Model::Sony(n.contains("wh-") || n.contains("ult")));
    }
    if matches!(n.as_str(), "freebuds 6" | "huawei freebuds 6") {
        return Some(Model::Huawei);
    }
    if (n.contains("nothing") && (n.contains("ear") || n.contains("buds")))
        || ["ear (", "ear 3a", "cmf buds"]
            .iter()
            .any(|p| n.contains(p))
    {
        return Some(Model::Nothing);
    }
    if (n.contains("moto buds") && !n.contains("bose")) || MOTO.iter().any(|id| s.contains(id)) {
        return Some(Model::Moto);
    }
    if n.contains("jbl flip 7") {
        return Some(Model::Jbl);
    }
    if n.starts_with("emberton") && s.contains(&FAST_PAIR) {
        return Some(Model::Marshall);
    }
    let vendor: Vec<u128> = s
        .iter()
        .copied()
        .filter(|v| *v >> 20 == 0x0cf12d31_fac3_4553_bd80_d6832e700000_u128 >> 20)
        .take(4)
        .collect();
    if !vendor.is_empty()
        || [
            "soundcore",
            "anker",
            "life q20",
            "life q30",
            "life q35",
            "life tune",
            "life p3",
            "life a3",
            "life dot",
            "life note",
            "space q45",
            "space one",
            "space a40",
            "liberty ",
            "sport x10",
            "sport x20",
            "aerofit",
            "aeroclip",
            "vr p10",
            "sleep a10",
            "sleep a20",
        ]
        .iter()
        .any(|p| n.contains(p))
    {
        return Some(Model::Soundcore(n, vendor));
    }
    if n.contains("buds")
        && (n.contains("galaxy")
            || n.contains("samsung")
            || s.contains(&GALAXY)
            || s.contains(&LEGACY))
    {
        return Some(Model::Galaxy);
    }
    None
}
/// Enumerate the local cache only. Never start a radio inquiry, pair, or page
/// a headset that was disconnected between PnP enumeration and this request.
pub fn paired(address: u64) -> bool {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnConnected: 1,
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the iterator owns the search handle; no pointer escapes this block.
    unsafe {
        let search = BluetoothFindFirstDevice(&params, &mut info);
        if search.is_null() {
            return false;
        }
        let found = loop {
            if info.Address.Anonymous.ullLong == address
                && info.fConnected != 0
                && info.fAuthenticated != 0
            {
                break true;
            }
            if BluetoothFindNextDevice(search, &mut info) == 0 {
                break false;
            }
        };
        BluetoothFindDeviceClose(search);
        found
    }
}

struct Socket {
    fd: SOCKET,
    deadline: Instant,
    data: Vec<u8>,
    seq: u8,
}
impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: each successful WSAStartup and socket have one owner.
        unsafe {
            closesocket(self.fd);
            WSACleanup();
        }
    }
}
impl Socket {
    fn open(address: u64, id: u128, deadline: Instant) -> Option<Self> {
        if Instant::now() >= deadline || !paired(address) {
            return None;
        }
        // SAFETY: all OS structs are initialized as required by Winsock and
        // borrowed for synchronous calls only. Socket also owns cleanup on failure.
        unsafe {
            if WSAStartup(0x0202, &mut WSADATA::default()) != 0 {
                return None;
            }
            let fd = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32);
            if fd == INVALID_SOCKET {
                WSACleanup();
                return None;
            }
            let sock = Self {
                fd,
                deadline,
                data: Vec::new(),
                seq: 0,
            };
            if ioctlsocket(fd, FIONBIO, &mut 1) != 0 {
                return None;
            }
            let addr = SOCKADDR_BTH {
                addressFamily: AF_BTH,
                btAddr: address,
                serviceClassId: GUID::from_u128(id),
                port: 0,
            };
            if connect(fd, from_ref(&addr).cast(), size_of_val(&addr) as i32) != 0 {
                if WSAGetLastError() != WSAEWOULDBLOCK {
                    return None;
                }
                sock.wait(true, sock.until(3000))?;
                let mut error = 0i32;
                let mut n = size_of_val(&error) as i32;
                if getsockopt(
                    fd,
                    SOL_SOCKET,
                    SO_ERROR,
                    std::ptr::from_mut(&mut error).cast(),
                    &mut n,
                ) != 0
                    || error != 0
                {
                    return None;
                }
            }
            Some(sock)
        }
    }
    fn until(&self, ms: u64) -> Instant {
        self.deadline
            .min(Instant::now() + Duration::from_millis(ms))
    }
    fn wait(&self, write: bool, until: Instant) -> Option<()> {
        let left = until
            .min(self.deadline)
            .checked_duration_since(Instant::now())?;
        let timeout = TIMEVAL {
            tv_sec: left.as_secs() as i32,
            tv_usec: left.subsec_micros() as i32,
        };
        let mut set = FD_SET {
            fd_count: 1,
            ..Default::default()
        };
        set.fd_array[0] = self.fd;
        let mut err = set;
        let (r, w) = if write {
            (null_mut(), &mut set as *mut _)
        } else {
            (&mut set as *mut _, null_mut())
        };
        let result = unsafe { select(0, r, w, &mut err, &timeout) };
        (result > 0 && err.fd_count == 0 && set.fd_count != 0).then_some(())
    }
    fn send(&self, mut data: &[u8]) -> Option<()> {
        let until = self.until(1000);
        while !data.is_empty() {
            self.wait(true, until)?;
            let n = unsafe { send(self.fd, data.as_ptr(), data.len() as i32, 0) };
            if n <= 0 {
                return None;
            }
            data = &data[n as usize..];
        }
        Some(())
    }
    fn receive(&mut self, end: Instant) -> Option<()> {
        self.wait(false, end)?;
        let mut bytes = [0; 512];
        let n = unsafe { recv(self.fd, bytes.as_mut_ptr(), bytes.len() as i32, 0) };
        if n <= 0 || self.data.len() + n as usize > 8192 {
            return None;
        }
        self.data.extend(&bytes[..n as usize]);
        Some(())
    }
    fn query<T>(
        &mut self,
        request: &[u8],
        timeout: u64,
        decode: impl Fn(&[u8]) -> Option<T>,
    ) -> Option<T> {
        self.data.clear();
        self.send(request)?;
        let until = self.until(timeout);
        loop {
            self.receive(until)?;
            if let Some(decoded) = decode(&self.data) {
                return Some(decoded);
            }
        }
    }
    fn sony_ask(&mut self, cmd: u8, sub: u8) -> Option<Vec<u8>> {
        self.send(&codec::sony_frame(12, self.seq, &[cmd, sub]))?;
        let end = self.until(1200);
        loop {
            while let Some((kind, seq, body)) = codec::sony_next(&mut self.data) {
                match kind {
                    1 => self.seq = seq,
                    12 => {
                        self.send(&codec::sony_frame(1, 1 - seq, &[]))?;
                        if body.first() == Some(&(cmd + 1))
                            && (cmd == 0 || body.get(1) == Some(&sub))
                        {
                            return Some(body);
                        }
                    }
                    _ => {}
                }
            }
            self.receive(end)?;
        }
    }
    fn sony(&mut self, single: bool) -> Option<Parts> {
        self.deadline = self.until(4000);
        let v2 = self.sony_ask(0, 0).is_some_and(|p| p.len() >= 8);
        let cmd = if v2 { 0x22 } else { 0x10 };
        let types = if v2 {
            self.sony_ask(6, 0)
                .and_then(|v| codec::sony_caps(&v))
                .unwrap_or_else(|| {
                    let mut types = vec![(0, None), (8, None), (1, Some(10)), (9, Some(10))];
                    if !single {
                        types.rotate_left(2)
                    }
                    types
                })
        } else {
            vec![(0, None), (1, Some(10))]
        };
        for (ty, case) in types {
            if let Some(mut result) = self.sony_ask(cmd, ty).and_then(|p| codec::sony_battery(&p)) {
                if let Some(level) = case
                    .and_then(|c| self.sony_ask(cmd, c))
                    .and_then(|p| codec::sony_battery(&p))
                {
                    result.levels[2] = level.levels[2];
                }
                return Some(result);
            }
        }
        None
    }
    fn soundcore(&mut self, name: &str) -> Option<Parts> {
        let mut ask = |id, ms| {
            self.query(&codec::soundcore_request(id), ms, |d| {
                codec::soundcore_body(d, id)
            })
        };
        let mut scale = codec::Scale::by_name(name);
        // Only the four digit model prefix is interpreted. Never log or store serials.
        if let Some(id) = ask(5, 600) {
            scale.identify(&id)
        }
        if let Some(levels) = ask(3, 1000)
            && let Some(result) = scale.decode(&levels, &ask(4, 800).unwrap_or_default())
        {
            return Some(result);
        }
        scale.state(&ask(1, 1200)?)
    }
}
pub fn read(address: u64, model: Model) -> Option<Parts> {
    let end = Instant::now() + Duration::from_secs(11);
    let open = |id| Socket::open(address, id, end);
    match model {
        Model::Galaxy => [GALAXY, SPP, LEGACY]
            .into_iter()
            .find_map(|id| open(id)?.query(&[], 2400, |d| codec::galaxy(d, id == LEGACY))),
        Model::Moto => MOTO
            .into_iter()
            .find_map(|id| open(id)?.query(&codec::moto_query(), 2300, codec::moto)),
        Model::Huawei => open(SPP)?.query(&codec::huawei_query(), 2400, codec::huawei),
        Model::Nothing => open(NT_LINK)?.query(&codec::nothing_query(), 2200, codec::nothing),
        Model::Sony(single) => MDR.into_iter().find_map(|id| open(id)?.sony(single)),
        Model::Soundcore(name, services) => {
            services.into_iter().chain([FAST_PAIR, SPP]).find_map(|id| {
                let mut socket = open(id)?;
                if id == FAST_PAIR {
                    socket.query(&[], 1800, |p| codec::stream(p).battery)
                } else {
                    socket.soundcore(&name)
                }
            })
        }
        Model::Marshall => {
            let le = open(FAST_PAIR)?.query(&[], 2500, |bytes| {
                let info = codec::stream(bytes);
                (info.model == Some(0x15ae46)).then_some(info.address?)
            })?;
            super::gatt::marshall(le, end)
        }
        Model::Jbl => super::gatt::jbl(address, end),
        Model::Apple(pid) => super::aap::read(address, pid),
    }
}
