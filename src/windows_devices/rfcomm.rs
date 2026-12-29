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

use crate::hid::system::{self, Source};
mod bhp;
mod gaia;
mod miy;
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    id: String,
    pub transport: String,
    scale: (u8, u8),
    product: Option<u16>,
    services: Vec<u128>,
    single: bool,
}
impl Model {
    pub(super) fn rule(&self) -> &str {
        &self.id
    }
}
fn uuid(id: &str) -> Option<u128> {
    u128::from_str_radix(id, 16).ok()
}
pub fn identify(group: &Group) -> Option<Model> {
    let name = group.name.to_ascii_lowercase();
    system::find_audio(|id, src| {
        let a = src.audio.as_ref()?;
        if a.needs_product && group.broadcast_model.is_none()
            || !a.vendor_tags.is_empty() && !group.vendor_rules.contains(id)
            || !name.contains(&a.must_contain)
            || a.exclude_names.iter().any(|p| name.contains(p))
        {
            return None;
        }
        let advertised = |i: usize| {
            src.services
                .get(i)
                .and_then(|s| uuid(s))
                .is_some_and(|v| group.services.contains(&v))
        };
        if a.requires_service && !advertised(0) {
            return None;
        }
        let services: Vec<u128> = if let Some((prefix, bits)) = &a.service_mask {
            let target = uuid(prefix)?.checked_shr(*bits)?;
            let mut matches: Vec<_> = group
                .services
                .iter()
                .copied()
                .filter(|v| v.checked_shr(*bits) == Some(target))
                .collect();
            // PnP enumeration order is unstable. Limit the same set of
            // service UUIDs on every poll, including when more than four match.
            matches.sort_unstable();
            matches.dedup();
            matches.truncate(4);
            matches
        } else {
            vec![]
        };
        let named = src.names.iter().any(|p| {
            if a.exact {
                name == *p
            } else if a.prefix_match {
                name.starts_with(p)
            } else {
                name.contains(p)
            }
        }) || a
            .all_names
            .iter()
            .any(|parts| parts.iter().all(|n| name.contains(n)));
        let product = if matches!(a.codec.as_str(), "gaiaBattery" | "bhpBattery") {
            Some(u16::from(*a.model_ids.get(&name)?))
        } else if a.needs_product
            || a.allow_audio && group.audio_target()
            || !services.is_empty()
            || a.match_services.iter().copied().any(advertised)
            || named
        {
            group.broadcast_model
        } else {
            return None;
        };
        Some(Model {
            id: id.clone(),
            transport: src.transport.clone(),
            // Keep only the conversion selected by the name. A rename can
            // leave the decoder entirely unchanged.
            scale: if a.codec == "scaled" {
                codec::Scale::parameters(&name, a)
            } else {
                (0, 0)
            },
            services,
            product,
            single: a.single.iter().any(|v| name.contains(v)),
        })
    })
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
        self.ready(write, until)?.then_some(())
    }
    // A quiet select slice keeps a subscription open. A socket error or
    // remote close ends it immediately, regardless of clock granularity.
    fn ready(&self, write: bool, until: Instant) -> Option<bool> {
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
        if result == 0 {
            return Some(false);
        }
        (result > 0 && err.fd_count == 0 && set.fd_count != 0).then_some(true)
    }
    fn send(&self, mut data: &[u8]) -> Option<()> {
        let until = self.until(1000);
        while !data.is_empty() {
            self.wait(true, until)?;
            crate::hid::traffic::io(true).then_some(())?;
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
        self.read_ready()
    }
    fn read_ready(&mut self) -> Option<()> {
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
    fn subscribe(
        &mut self,
        request: &[u8],
        timeout: u64,
        feed: &super::sessions::Feed,
        decode: impl Fn(&[u8]) -> Option<Parts>,
    ) -> Option<Parts> {
        let first = self.query(request, timeout, &decode)?;
        if !feed.listen {
            return Some(first);
        }
        feed.split(first);
        self.data.clear();
        self.deadline = Instant::now() + feed.idle;
        while !feed.stopped() && Instant::now() < self.deadline {
            let slice = self.until(250);
            match self.ready(false, slice) {
                Some(false) => continue,
                Some(true) if self.read_ready().is_some() => {}
                _ => break,
            }
            if let Some(value) = decode(&self.data) {
                feed.split(value);
                self.data.clear();
                self.deadline = Instant::now() + feed.idle;
            }
        }
        Some(first)
    }
    fn ask(
        &mut self,
        wire: &super::spec::Escaped,
        step: &(Vec<u8>, u64, u64),
        variant: Option<u8>,
    ) -> Option<Vec<u8>> {
        let &[cmd, default] = step.0.as_slice() else {
            return None;
        };
        let sub = variant.unwrap_or(default);
        let response = cmd.checked_add(wire.response_add)?;
        self.send(&wire.frame(wire.data, self.seq, &[cmd, sub]))?;
        let end = self.until(step.1);
        loop {
            while let Some((kind, seq, body)) = wire.next(&mut self.data) {
                match kind {
                    k if k == wire.ack => self.seq = seq,
                    k if k == wire.data => {
                        self.send(&wire.frame(wire.ack, wire.sequence_mask ^ seq, &[]))?;
                        if body.first() == Some(&response)
                            && (wire.ignore_variant.contains(&cmd) || body.get(1) == Some(&sub))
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
    fn scaled(&mut self, parameters: (u8, u8), src: &Source, steps: &[Command]) -> Option<Parts> {
        let plan = src.audio.as_ref()?.reading.as_ref()?;
        let packet = src.audio.as_ref()?.packets.first()?;
        let mut ask = |i: usize| {
            let (q, ms, _) = steps.get(i)?;
            let id = *q.get(plan.command_at)?;
            self.query(q, *ms, |d| packet.body(d, id))
        };
        let mut scale = codec::Scale::configured(parameters, src.audio.as_ref()?);
        if let Some(id) = ask(plan.identity) {
            scale.identify(&id)
        }
        if let Some(levels) = ask(plan.levels)
            && let Some(result) = scale.decode(&levels, &ask(plan.charging).unwrap_or_default())
        {
            return Some(result);
        }
        scale.state(&ask(plan.fallback)?)
    }
}
type Command = (Vec<u8>, u64, u64);
fn negotiated(
    single: bool,
    plan: &system::Negotiation,
    mut ask: impl FnMut(usize, Option<u8>) -> Option<Vec<u8>>,
) -> Option<Parts> {
    let size = ask(plan.probe, None).map_or(0, |p| p.len());
    let branch = plan.branches.iter().find(|b| size >= b.min_bytes)?;
    let types = branch
        .capabilities
        .and_then(|i| ask(i, None))
        .and_then(|v| plan.capabilities.variants(&v))
        .unwrap_or_else(|| {
            let mut variants = branch.variants.clone();
            if branch.prefer_pair && !single {
                variants.sort_by_key(|v| v.1.is_none());
            }
            variants
        });
    for (ty, case) in types {
        if let Some(mut result) =
            ask(branch.query, Some(ty)).and_then(|p| codec::fixed(&plan.responses, &p))
        {
            if let Some(level) = case
                .and_then(|c| ask(branch.query, Some(c)))
                .and_then(|p| codec::fixed(&plan.responses, &p))
            {
                result.levels[2] = level.levels[2];
            }
            return Some(result);
        }
    }
    None
}
pub fn read(address: u64, model: Model, feed: &super::sessions::Feed) -> Option<Parts> {
    let end = Instant::now() + Duration::from_secs(11);
    let flow = system::routes(&model.id).into_iter().next()?;
    let src = flow.source()?;
    let a = src.audio.as_ref()?;
    let steps = flow.commands()?;
    let (q, ms, _) = steps.first()?;
    match model.transport.as_str() {
        "accessory" => return super::aap::read(address, model.product?, feed, &steps, src),
        "gatt" => return super::gatt::addressed(&model.id, src, address, end, feed),
        "rfcomm" => {}
        _ => return None,
    }
    let service = src
        .services
        .iter()
        .map(|s| uuid(s))
        .collect::<Option<Vec<_>>>()?;
    let mut services = model.services.into_iter().chain(service.iter().copied());
    let result = services.find_map(|id| {
        if !feed.can_attempt() {
            return None;
        }
        let mut socket = Socket::open(address, id, end)?;
        feed.query(false)?;
        match a.codec.as_str() {
            "framed" => {
                let service_index = service.iter().position(|s| *s == id);
                let packets = a
                    .packets
                    .iter()
                    .filter(|p| p.service.is_none_or(|index| Some(index) == service_index));
                socket.subscribe(q, *ms, feed, |data| {
                    packets.clone().find_map(|p| p.decode(data))
                })
            }
            "negotiated" => {
                let plan = a.negotiation.as_ref()?;
                socket.deadline = socket.until(plan.budget_ms.into());
                negotiated(model.single, plan, |i, v| {
                    socket.ask(&plan.framing, steps.get(i)?, v)
                })
            }
            "gaiaBattery" => gaia::read(
                model.product?,
                model.single,
                &steps,
                |init, request, timeout| {
                    if feed.stopped() {
                        return None;
                    }
                    if let Some(init) = init {
                        socket.send(init)?;
                    }
                    socket.query(request, timeout, |data| gaia::reply(data, request))
                },
            ),
            "bhpBattery" => bhp::read(model.product?, model.single, q, |init, request, side| {
                if feed.stopped() {
                    return None;
                }
                if let Some(init) = init {
                    socket.send(init)?;
                }
                socket.query(request, *ms, |data| bhp::response(data, request, side))
            }),
            "miyProperty" => {
                let service_id = socket.query(q, *ms, miy::battery_service)?;
                if feed.stopped() {
                    return None;
                }
                let mut request = q.clone();
                *request.get_mut(3)? = service_id;
                socket.query(&request, *ms, |data| miy::level(data, service_id))
            }
            "scaled" if service.get(a.reading.as_ref()?.passive_service) == Some(&id) => {
                let (req, timeout, _) = steps.get(a.reading.as_ref()?.passive)?;
                socket.subscribe(req, *timeout, feed, |p| {
                    a.stream.as_ref()?.decode(p).battery
                })
            }
            "scaled" => socket.scaled(model.scale, src, &steps),
            "streamGatt" => {
                let le = socket.query(q, *ms, |bytes| {
                    let info = a.stream.as_ref()?.decode(bytes);
                    (info.model == Some(u64::from(*src.values.first()?))).then_some(info.address?)
                })?;
                super::gatt::read_remote(le, end, &src.values, feed)
            }
            _ => None,
        }
    });
    if feed.published() { None } else { result }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negotiation_follows_profile_branch_and_capabilities() {
        let mut plan = system::source("sony")
            .unwrap()
            .audio
            .unwrap()
            .negotiation
            .unwrap();
        let run = |plan: &system::Negotiation, size: usize| {
            let mut calls = Vec::new();
            let parts = negotiated(false, plan, |i, v| {
                calls.push((i, v));
                match (i, v) {
                    (0, _) => Some(vec![0; size]),
                    (1, _) => Some(vec![7, 0, 2, 0x29, 0, 0x2a, 0]),
                    (_, Some(0)) => Some(vec![0x11, 0, 67, 0]),
                    (_, Some(9)) => Some(vec![0x23, 9, 44, 1, 81, 0]),
                    (_, Some(10)) => Some(vec![0x23, 10, 90, 0]),
                    _ => None,
                }
            })
            .unwrap();
            (calls, parts)
        };
        let (calls, p) = run(&plan, 8);
        assert_eq!(calls, [(0, None), (1, None), (2, Some(9)), (2, Some(10))]);
        assert_eq!(p.levels.map(|v| v.unwrap().percent), [44, 81, 90]);
        assert_eq!(run(&plan, 7).0, [(0, None), (3, Some(0))]);
        plan.branches[0].min_bytes = 10;
        plan.branches[1].query = 2;
        assert_eq!(run(&plan, 8).0, [(0, None), (2, Some(0))]);
    }
    #[test]
    fn bundled_headsets_select_their_own_reader_across_generations() {
        let mut g = Group::default();
        for (rule, names) in [
            (
                "beyerdynamic",
                &[
                    "AMIRON 100",
                    "AMIRON 200",
                    "AMIRON 300",
                    "AMIRON ZERO",
                    "AVENTHO Y",
                    "MMX 100 wireless",
                    "MMX 130 wireless",
                    "MMX 150 wireless",
                ][..],
            ),
            (
                "beyerdynamic-gaia",
                &[
                    "AVENTHO 100",
                    "AVENTHO 200",
                    "AVENTHO 300",
                    "MMX 230 wireless",
                ][..],
            ),
            ("beyerdynamic-verio", &["VERIO 200"][..]),
            (
                "beyerdynamic-bhp",
                &[
                    "Blue BYRD (2nd gen.)",
                    "Blue BYRD ANC (2nd gen.)",
                    "Xelento wireless (2nd gen.)",
                    "Free BYRD",
                ][..],
            ),
            (
                "beyerdynamic-miy",
                &[
                    "Amiron wireless",
                    "Aventho wireless",
                    "Blue BYRD",
                    "Lagoon ANC",
                    "Xelento wireless",
                ][..],
            ),
        ] {
            for name in names {
                for brand in ["", "beyerdynamic "] {
                    g.name = format!("{brand}{name}");
                    let model = identify(&g).unwrap_or_else(|| panic!("missing {}", g.name));
                    assert_eq!(model.rule(), rule, "{}", g.name);
                    assert_eq!(model.transport, "rfcomm");
                }
            }
        }
        for name in [
            "MMX 150 USB",
            "MMX 1500",
            "beyerdynamic",
            "My Blue BYRD",
            "VERIO 200 case",
        ] {
            g.name = name.into();
            assert!(identify(&g).is_none(), "{name}");
        }
    }

    #[test]
    fn configured_selection_and_channels() {
        let mut g = Group::default();
        for (name, rule) in [
            ("moto buds", "moto"),
            ("moto buds Bose", ""),
            ("freebuds 6", "huawei"),
            ("JBL Flip 7", "jbl"),
            ("JBL Charge 6", "jbl-charge6"),
            ("CMF Neckband Pro", "nothing"),
            ("Nothing Headphone (1)", "nothing"),
            ("Neckband Pro", ""),
            ("Nothing Ear", "nothing"),
            ("Life Q35", "soundcore"),
            ("Galaxy Buds", "galaxy"),
            ("other device", ""),
        ] {
            g.name = name.into();
            assert_eq!(identify(&g).map_or(String::new(), |v| v.id), rule);
        }
        g.vendor_rules.push("sony".into());
        g.services.push(0x956c7b26_d49a_4ba8_b03f_b17d393cb6e2);
        assert_eq!(identify(&g).unwrap().rule(), "sony");
        g.name = "WH-1000XM6".into();
        assert!(identify(&g).is_none(), "also exclude service matches");
        g.name = "WH-1000XM5".into();
        assert_eq!(identify(&g).unwrap().rule(), "sony");
        g.broadcast_model = Some(1);
        assert_eq!(identify(&g).unwrap().rule(), "apple");
        let parts = Parts::buds([
            Some(super::super::parts::Level::new(91, true).unwrap()),
            Some(super::super::parts::Level::new(64, false).unwrap()),
            None,
        ])
        .unwrap();
        for k in [
            "sony",
            "apple",
            "nothing",
            "galaxy",
            "huawei",
            "moto",
            "soundcore",
        ] {
            let mut d = crate::Device::default();
            parts.configure(k, &mut d).unwrap();
            assert_eq!(
                (d.percent, d.batteries.len(), d.batteries[0].charging),
                (64, 2, true)
            );
        }
    }
}
