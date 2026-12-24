//! Decode a single, address-filtered USBPcap stream in memory.
//! https://desowin.org/usbpcap/captureformat.html
//! HID 1.11 sections 7.2.1 and 7.2.2 define the control setup fields.
//! Only validated HID setup fields and report data are exposed to the trace.
//! Never expose PCAP headers, IRP pointers or absolute times.
use std::collections::HashMap;

const INVALID: &str = "USBPcap 数据格式无效，请重新抓取。";
const INTERFACE: &str = "无法唯一确认所选 USB HID 接口。";
const BOUNDS: &str = "USB 抓取范围无效，请重新选择报告。";
const MAX_PACKETS: usize = 128;
// HIDP_CAPS lengths are USHORT. Include USBPcap control and SETUP headers.
pub(super) const TRACE_SNAPLEN: u32 = u16::MAX as u32 + 28 + 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Permit {
    pub(super) kind: &'static str,
    pub(super) id: u8,
    pub(super) length: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Packet {
    pub(super) ms: u32,
    pub(super) kind: &'static str,
    pub(super) incoming: bool,
    pub(super) bytes: Vec<u8>,
    pub(super) id: u8,
    pub(super) setup: Option<[u8; 8]>,
}

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn dword(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

struct Interface {
    number: u8,
    interrupt: Vec<u8>,
}

// The endpoint address by itself does not identify a HID collection.
// Reject boot interfaces and ambiguous alternate settings. Endpoints belonging
// to another function must never alias those used for the selected HID.
fn interface_for(config: &[u8], requested: u8) -> Option<Interface> {
    if config.len() < 9
        || config[..2] != [9, 2]
        || usize::from(word(config, 2)) != config.len()
        || (requested == u8::MAX && config[4] != 1)
    {
        return None;
    }
    let mut rest = &config[9..];
    let mut interfaces = [false; 256];
    let mut used = [false; 256];
    let mut selected = None;
    let mut target = false;
    let mut remaining = 0u8;
    let mut interrupt = Vec::new();
    while !rest.is_empty() {
        let len = usize::from(rest[0]);
        if len < 2 {
            return None;
        }
        let d = rest.get(..len)?;
        rest = &rest[len..];
        match d[1] {
            2 => return None,
            4 => {
                if len < 9 || remaining != 0 {
                    return None;
                }
                let number = d[2];
                interfaces[usize::from(number)] = true;
                remaining = d[4];
                target = requested == u8::MAX || requested == number;
                if target
                    && (selected.replace(number).is_some() || d[3] != 0 || d[5..8] != [3, 0, 0])
                {
                    return None;
                }
            }
            5 => {
                remaining = remaining.checked_sub(1)?;
                if len < 7 {
                    return None;
                }
                let ep = d[2];
                if ep & 0x70 != 0 || ep & 0xf == 0 {
                    return None;
                }
                if target {
                    if used[usize::from(ep)] || d[3] & 3 != 3 {
                        return None;
                    }
                    interrupt.push(ep);
                } else if interrupt.contains(&ep) {
                    return None;
                }
                used[usize::from(ep)] = true;
            }
            _ => (),
        }
    }
    if remaining != 0 || interfaces.iter().filter(|&&seen| seen).count() != usize::from(config[4]) {
        return None;
    }
    Some(Interface {
        number: selected?,
        interrupt,
    })
}

// Windows reserves a leading zero even on interfaces without report IDs.
// Reinsert exactly that byte only when the descriptor calls for it.
impl Permit {
    fn wire_length(self) -> usize {
        usize::from(self.length) - usize::from(self.id == 0)
    }

    fn accepts_length(self, len: usize, live: bool) -> bool {
        len == self.wire_length() || (live && len > 0 && len < self.wire_length())
    }

    fn matches(self, data: &[u8], live: bool) -> bool {
        self.accepts_length(data.len(), live) && (self.id == 0 || data.first() == Some(&self.id))
    }
}

struct Data {
    time: u64,
    // The byte position preserves ordering when timestamps are identical.
    order: usize,
    bytes: zeroize::Zeroizing<Vec<u8>>,
}

struct Pending {
    endpoint: u8,
    setup: Option<[u8; 8]>,
    // Modern reads and both kinds of legacy requests have no data at setup.
    report: Permit,
    data: Option<Data>,
    legacy: bool,
}

impl Pending {
    fn matches(&self, bytes: &[u8], live: bool) -> bool {
        self.report.matches(bytes, live)
            && self
                .setup
                .is_none_or(|s| bytes.len() <= usize::from(word(&s, 6)))
    }
}

fn setup(
    interface: u8,
    allowed: &[Permit],
    endpoint: u8,
    mut data: Data,
    live: bool,
) -> Option<Pending> {
    let s = data.bytes.get(..8)?;
    if word(s, 4) != u16::from(interface) {
        return None;
    }
    let kind = match (endpoint, s[0], s[1], s[3]) {
        (0x80, 0xa1, 1, 1) => "input",
        (0x80, 0xa1, 1, 3) | (0, 0x21, 9, 3) => "feature",
        (0, 0x21, 9, 2) => "output",
        _ => return None,
    };
    let requested = usize::from(word(s, 6));
    let report = *allowed
        .iter()
        .find(|r| r.kind == kind && r.id == s[2] && r.accepts_length(requested, live))?;
    let setup = Some(s.try_into().ok()?);
    data.bytes.drain(..8);
    let payload = if data.bytes.is_empty() {
        None
    } else if endpoint == 0 && data.bytes.len() == requested && report.matches(&data.bytes, live) {
        Some(data)
    } else {
        return None;
    };
    Some(Pending {
        endpoint,
        setup,
        report,
        data: payload,
        legacy: false,
    })
}

struct Transfer {
    data: Data,
    report: Permit,
    incoming: bool,
    setup: Option<[u8; 8]>,
}

struct Decoder {
    live: bool,
    interface: Interface,
    // All pending transfers refer to one bus and address. The numeric IRP
    // may be reused after completion, including by another HID function.
    pending: HashMap<u64, Pending>,
    packets: Vec<Transfer>,
}

impl Decoder {
    fn transfer(&mut self, raw: &[u8], time: u64, order: usize, allowed: &[Permit]) {
        // The caller has already validated the common 27 byte header.
        let irp = u64::from_le_bytes(raw[2..10].try_into().unwrap());
        let pending = self.pending.remove(&irp);
        let completed = raw[16] == 1;
        let endpoint = raw[21];
        let incoming = endpoint & 0x80 != 0;
        let len = usize::from(word(raw, 0));
        let Some(bytes) = raw.get(len..) else { return };
        if irp == 0
            || raw[16] > 1
            || (completed && dword(raw, 10) != 0)
            || dword(raw, 23) as usize != bytes.len()
            || pending.as_ref().is_some_and(|p| p.endpoint != endpoint)
        {
            return;
        }
        let data = || Data {
            time,
            order,
            bytes: zeroize::Zeroizing::new(bytes.to_vec()),
        };
        let next = match (raw[22], len) {
            (1, 27) if self.interface.interrupt.contains(&endpoint) => {
                // Interrupt reads can already be queued when capture starts.
                // The endpoint and successful completion identify the Input.
                if incoming {
                    if completed
                        && let Some(r) = allowed
                            .iter()
                            .find(|r| r.kind == "input" && r.matches(bytes, self.live))
                    {
                        self.packets.push(Transfer {
                            data: data(),
                            report: *r,
                            incoming: true,
                            setup: None,
                        });
                    }
                    return;
                }
                if completed {
                    if bytes.is_empty()
                        && let Some(p) = pending
                        && let Some(sent) = p.data
                    {
                        self.packets.push(Transfer {
                            data: sent,
                            report: p.report,
                            incoming: false,
                            setup: p.setup,
                        });
                    }
                    return;
                }
                if pending.is_some() {
                    return;
                }
                allowed
                    .iter()
                    .find(|r| r.kind == "output" && r.matches(bytes, self.live))
                    .map(|&report| Pending {
                        endpoint,
                        report,
                        setup: None,
                        data: Some(data()),
                        legacy: false,
                    })
            }
            (2, 28) if matches!(endpoint, 0 | 0x80) => match (raw[27], completed, pending) {
                (0, false, None) => {
                    setup(self.interface.number, allowed, endpoint, data(), self.live)
                }
                // Before USBPcap 1.5 DATA was separate. Wait for STATUS
                // before exposing it, even when the DATA packet succeeded.
                (1, post, Some(mut p))
                    if post == incoming && p.data.is_none() && p.matches(bytes, self.live) =>
                {
                    p.data = Some(data());
                    p.legacy = true;
                    Some(p)
                }
                (2, true, Some(p)) if p.legacy && bytes.is_empty() => {
                    if let Some(sent) = p.data {
                        self.packets.push(Transfer {
                            data: sent,
                            report: p.report,
                            incoming,
                            setup: p.setup,
                        });
                    }
                    None
                }
                (3, true, Some(p)) if !p.legacy => {
                    if incoming && p.matches(bytes, self.live) {
                        self.packets.push(Transfer {
                            data: data(),
                            report: p.report,
                            incoming: true,
                            setup: p.setup,
                        });
                    } else if !incoming
                        && bytes.is_empty()
                        && let Some(sent) = p.data
                    {
                        self.packets.push(Transfer {
                            data: sent,
                            report: p.report,
                            incoming: false,
                            setup: p.setup,
                        });
                    }
                    None
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(p) = next
            && self.pending.len() < 256
        {
            self.pending.insert(irp, p);
        }
    }
}

pub(super) fn parse(
    pcap: &[u8],
    address: u16,
    config: &[u8],
    interface: u8,
    allowed: &[Permit],
) -> Result<Vec<Packet>, String> {
    if !(1..=127).contains(&address)
        || allowed.is_empty()
        || allowed.iter().any(|p| {
            !matches!(p.kind, "input" | "feature" | "output")
                || !(2..=256).contains(&p.length)
                || (p.id == 0 && allowed.iter().any(|r| r.kind == p.kind && r.id != 0))
        })
    {
        return Err(BOUNDS.into());
    }
    let mut stream = Stream::new(config, interface)?;
    let mut bytes = zeroize::Zeroizing::new(pcap.to_vec());
    stream.consume(&mut bytes, address, allowed, MAX_PACKETS)
}
#[derive(Default)]
pub(super) struct Stream {
    decoder: Option<Decoder>,
    bus: Option<u16>,
    start: Option<u64>,
    order: usize,
}
impl Stream {
    pub(super) fn new(config: &[u8], interface: u8) -> Result<Self, String> {
        Ok(Self {
            decoder: Some(Decoder {
                live: false,
                interface: interface_for(config, interface).ok_or(INTERFACE)?,
                pending: HashMap::new(),
                packets: vec![],
            }),
            ..Default::default()
        })
    }
    // For the user-facing trace only, show successful short vendor transfers
    // without zero-filling them or treating them as complete battery samples.
    pub(super) fn live(config: &[u8], interface: u8) -> Result<Self, String> {
        let mut s = Self::new(config, interface)?;
        s.decoder.as_mut().ok_or(INTERFACE)?.live = true;
        Ok(s)
    }
    pub(super) fn consume(
        &mut self,
        pcap: &mut Vec<u8>,
        address: u16,
        allowed: &[Permit],
        limit: usize,
    ) -> Result<Vec<Packet>, String> {
        let decoder = self.decoder.as_mut().ok_or(INTERFACE)?;
        // The Windows driver emits little-endian PCAP v2.4, microsecond times,
        // LINKTYPE_USBPCAP (249). It may cut the last record at the read deadline.
        if pcap.len() < 24
            || dword(pcap, 0) != 0xa1b2c3d4
            || word(pcap, 4) != 2
            || word(pcap, 6) != 4
            || dword(pcap, 20) != 249
            || !(27..=TRACE_SNAPLEN).contains(&dword(pcap, 16))
        {
            return Err(INVALID.into());
        }
        let snaplen = dword(pcap, 16) as usize;
        let mut rest = &pcap[24..];
        let bus = &mut self.bus;
        let start = &mut self.start;
        while rest.len() >= 16 {
            let included = dword(rest, 8) as usize;
            let original = dword(rest, 12) as usize;
            if included < 27
                || included > snaplen
                || included > original
                || dword(rest, 4) >= 1_000_000
            {
                return Err(INVALID.into());
            }
            let time = u64::from(dword(rest, 0)) * 1_000_000 + u64::from(dword(rest, 4));
            let order = self.order;
            self.order = self.order.wrapping_add(1);
            let Some(raw) = rest[16..].get(..included) else {
                break;
            };
            rest = &rest[16 + included..];
            if word(raw, 19) != address {
                continue;
            }
            if bus
                .replace(word(raw, 17))
                .is_some_and(|n| n != word(raw, 17))
            {
                return Err(INVALID.into());
            }
            start.get_or_insert(time);
            if decoder.packets.len() < limit {
                // A shortened packet must never be combined with a later completion.
                // dataLength is checked against the captured bytes once more below.
                if original != included {
                    decoder
                        .pending
                        .remove(&u64::from_le_bytes(raw[2..10].try_into().unwrap()));
                } else {
                    decoder.transfer(raw, time, order, allowed);
                }
            }
        }

        // OUT traffic uses submission time, even if it completed after the
        // corresponding reply. IN traffic uses the time the data was received.
        let consumed = pcap.len() - rest.len();
        pcap.drain(24..consumed);
        decoder
            .packets
            .sort_unstable_by_key(|t| (t.data.time, t.data.order));
        let base = start.unwrap_or_default();
        Ok(decoder
            .packets
            .drain(..)
            .map(
                |Transfer {
                     mut data,
                     report,
                     incoming,
                     setup,
                 }| {
                    // Only the rule engine consumes the Windows HID layout. The
                    // live trace keeps exactly the bytes captured by USBPcap.
                    let mut bytes = std::mem::take(&mut *data.bytes);
                    if !decoder.live && report.id == 0 {
                        bytes.insert(0, 0);
                    }
                    Packet {
                        id: report.id,
                        setup,
                        ms: (data.time.saturating_sub(base) / 1000).min(u64::from(u32::MAX)) as u32,
                        kind: report.kind,
                        incoming,
                        bytes,
                    }
                },
            )
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One vendor HID at interface 3 with one IN and one OUT endpoint.
    const CONFIG: [u8; 32] = [
        9, 2, 32, 0, 1, 1, 0, 0x80, 50, 9, 4, 3, 0, 2, 3, 0, 0, 0, 7, 5, 0x81, 3, 64, 0, 1, 7, 5,
        0x02, 3, 64, 0, 1,
    ];
    const INPUT: Permit = Permit {
        kind: "input",
        id: 0x55,
        length: 64,
    };
    const OUTPUT: Permit = Permit {
        kind: "output",
        ..INPUT
    };
    const FEATURE: Permit = Permit {
        kind: "feature",
        id: 5,
        length: 4,
    };
    const GET: [u8; 8] = [0xa1, 1, 5, 3, 3, 0, 4, 0];
    const SET: [u8; 8] = [0x21, 9, 5, 3, 3, 0, 4, 0];

    fn composite() -> Vec<u8> {
        let mut cfg = CONFIG.to_vec();
        // A boot keyboard, and an audio interface with two alternate settings.
        cfg.extend([9, 4, 1, 0, 1, 3, 1, 1, 0, 7, 5, 0x83, 3, 8, 0, 8]);
        cfg.extend([
            9, 4, 2, 0, 0, 1, 2, 0, 0, 9, 4, 2, 1, 1, 1, 2, 0, 0, 9, 5, 0x84, 1, 64, 0, 1, 0, 0,
        ]);
        cfg[2] = cfg.len() as u8;
        cfg[4] = 3;
        cfg
    }

    fn header() -> Vec<u8> {
        [0xa1b2c3d4u32, 0x00040002, 0, 0, 4096, 249]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect()
    }

    // Return a complete PCAP record, including its 16 byte timestamp/size header.
    fn record(irp: u64, ep: u8, post: bool, stage: Option<u8>, bytes: &[u8]) -> Vec<u8> {
        let h = if stage.is_some() { 28u16 } else { 27 };
        let size = bytes.len() as u32 + u32::from(h);
        let mut rec = vec![0; 8];
        rec.extend(size.to_le_bytes());
        rec.extend(size.to_le_bytes());
        rec.extend(h.to_le_bytes());
        rec.extend(irp.to_le_bytes());
        rec.extend([
            0,
            0,
            0,
            0,
            if stage.is_some() { 0x1b } else { 9 },
            0,
            u8::from(post),
            1,
            0,
            7,
            0,
            ep,
            if stage.is_some() { 2 } else { 1 },
        ]);
        rec.extend((bytes.len() as u32).to_le_bytes());
        rec.extend(stage);
        rec.extend(bytes);
        rec
    }

    fn trace(records: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
        let mut pcap = header();
        for (index, mut rec) in records.into_iter().enumerate() {
            rec[4..8].copy_from_slice(&(index as u32 * 1_000).to_le_bytes());
            pcap.extend(rec);
        }
        pcap
    }

    fn decode(pcap: &[u8]) -> Vec<Packet> {
        parse(pcap, 7, &composite(), 3, &[INPUT, OUTPUT, FEATURE]).unwrap()
    }

    #[test]
    fn interrupt_lark_submitted_before_reply_and_completed_after_it() {
        // The PC receiver uses interface 0, IN 0x82 and OUT 0x03. Neither
        // the audio nor the vendor bulk endpoints carry these HID reports.
        let mut hid = CONFIG;
        hid[11] = 0;
        hid[20] = 0x82;
        hid[27] = 3;
        let mut cfg = hid.to_vec();
        cfg.extend([
            9, 4, 1, 0, 0, 1, 1, 0, 0, 9, 4, 3, 0, 0, 1, 2, 0, 0, 9, 4, 3, 1, 1, 1, 2, 0, 0, 7, 5,
            0x81, 5, 32, 1, 1,
        ]);
        cfg.extend([
            9, 4, 7, 0, 2, 255, 240, 0, 6, 7, 5, 0x83, 2, 64, 0, 9, 7, 5, 2, 2, 64, 0, 9,
        ]);
        cfg[2] = cfg.len() as u8;
        cfg[4] = 4;
        let mut out = [0; 64];
        out[..5].copy_from_slice(&[0x55, 0xaa, 0xdd, 0x10, 0x40]);
        let mut reply = [0; 64];
        reply[..10].copy_from_slice(&[0x55, 0xbb, 0xdd, 0x10, 0x80, 0, 16, 1, 0, 96]);
        let pcap = trace([
            record(1, 3, false, None, &out),
            record(2, 0x82, true, None, &reply),
            record(1, 3, true, None, &[]),
        ]);
        assert_eq!(
            parse(&pcap, 7, &cfg, 0, &[INPUT, OUTPUT]).unwrap(),
            [
                Packet {
                    ms: 0,
                    kind: "output",
                    incoming: false,
                    id: 0x55,
                    setup: None,
                    bytes: out.to_vec()
                },
                Packet {
                    ms: 1,
                    kind: "input",
                    incoming: true,
                    id: 0x55,
                    setup: None,
                    bytes: reply.to_vec()
                },
            ]
        );
        assert_eq!(
            parse(&pcap, 7, &hid, 255, &[INPUT]).unwrap()[0].bytes,
            reply
        );
    }

    #[test]
    fn setup_out_and_get_report_share_default_pipe_but_not_irp() {
        let mut write = SET.to_vec();
        write.extend([5, 10, 22, 1]);
        let pcap = trace([
            record(1, 0, false, Some(0), &write),
            record(2, 0x80, false, Some(0), &GET),
            record(1, 0, true, Some(3), &[]),
            record(2, 0x80, true, Some(3), &[5, 10, 22, 97]),
        ]);
        assert_eq!(
            decode(&pcap),
            [
                Packet {
                    ms: 0,
                    kind: "feature",
                    incoming: false,
                    id: 5,
                    setup: Some(SET),
                    bytes: vec![5, 10, 22, 1]
                },
                Packet {
                    ms: 3,
                    kind: "feature",
                    incoming: true,
                    id: 5,
                    setup: Some(GET),
                    bytes: vec![5, 10, 22, 97]
                },
            ]
        );
    }

    #[test]
    fn legacy_data_waits_for_successful_status_in_both_directions() {
        for (ep, setup, post) in [(0x80, GET, true), (0, SET, false)] {
            let mut pcap = trace([
                record(7, ep, false, Some(0), &setup),
                record(7, ep, post, Some(1), &[5, 6, 7, 8]),
            ]);
            assert!(decode(&pcap).is_empty());
            let mut status = record(7, ep, true, Some(2), &[]);
            status[16 + 13] = 0xc0;
            let mut failed = pcap.clone();
            failed.extend(&status);
            assert!(decode(&failed).is_empty());
            status[16 + 13] = 0;
            pcap.extend(status);
            assert_eq!(
                decode(&pcap),
                [Packet {
                    ms: 1,
                    kind: "feature",
                    incoming: post,
                    id: 5,
                    setup: Some(setup),
                    bytes: vec![5, 6, 7, 8]
                }]
            );
        }
    }

    #[test]
    fn short_vendor_transfers_are_visible_but_never_fabricated() {
        let permit = Permit {
            kind: "input",
            id: 0,
            length: 33,
        };
        let mut buf = trace([
            record(1, 0x81, true, None, &[2, 65]),
            record(2, 0x81, true, None, &[]),
        ]);
        assert!(parse(&buf, 7, &CONFIG, 3, &[permit]).unwrap().is_empty());
        let mut stream = Stream::live(&CONFIG, 3).unwrap();
        let rows = stream.consume(&mut buf, 7, &[permit], 100).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].bytes, [2, 65]);
    }
    #[test]
    fn live_hid_bytes_survive_pcap_chunks_and_json_without_padding_or_trimming() {
        let output = Permit {
            kind: "output",
            id: 8,
            length: 17,
        };
        let input = Permit {
            kind: "input",
            ..output
        };
        let unnumbered = Permit {
            kind: "feature",
            id: 0,
            length: 5,
        };
        let sent = [8, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x4a];
        let reply = [8, 3, 0, 0, 0, 1, 1, 8, 0x66, 0x49, 0, 0, 0, 0, 0, 0, 0x91];
        let pcap = trace([
            record(1, 2, false, None, &sent),
            record(1, 2, true, None, &[]),
            record(2, 0x81, true, None, &reply),
            record(
                3,
                0,
                false,
                Some(0),
                &[0x21, 9, 0, 3, 3, 0, 4, 0, 0, 1, 0, 0],
            ),
            record(3, 0, true, Some(3), &[]),
            record(4, 0x80, false, Some(0), &[0xa1, 1, 0, 3, 3, 0, 4, 0]),
            record(4, 0x80, true, Some(3), &[0, 0]),
            record(5, 2, false, None, &[8, 4, 0]),
            record(5, 2, true, None, &[]),
            record(6, 0x81, true, None, &[9, 1, 2]),
        ]);
        let permits = [input, output, unnumbered];
        assert_eq!(parse(&pcap, 7, &CONFIG, 3, &permits).unwrap().len(), 3);
        let mut stream = Stream::live(&CONFIG, 3).unwrap();
        let mut buf = Vec::new();
        let mut rows = Vec::new();
        for chunk in pcap.chunks(29) {
            buf.extend(chunk);
            rows.extend(
                stream
                    .consume(&mut buf, 7, &permits, usize::MAX)
                    .unwrap()
                    .into_iter()
                    .map(|p| super::super::trace_event(3, p)),
            );
        }
        assert_eq!(rows.len(), 5);
        for (row, bytes) in
            rows.iter()
                .zip([&sent[..], &reply[..], &[0, 1, 0, 0], &[0, 0], &[8, 4, 0]])
        {
            assert_eq!(row["byteLength"], bytes.len());
            assert_eq!(
                row["hex"]
                    .as_str()
                    .unwrap()
                    .split_whitespace()
                    .map(|b| u8::from_str_radix(b, 16).unwrap())
                    .collect::<Vec<_>>(),
                bytes
            );
        }
        assert!(rows[0]["setup"].is_null());
        assert_eq!(rows[2]["setup"], "21 09 00 03 03 00 04 00");
        assert_eq!(rows[3]["setup"], "A1 01 00 03 03 00 04 00");
        assert_eq!(rows[2]["reportId"], 0);
        assert_eq!(rows[0]["reportId"], 8);
    }

    #[test]
    fn large_manual_reports_are_not_limited_by_analysis_or_old_snaplen() {
        let permit = Permit {
            kind: "input",
            id: 12,
            length: u16::MAX,
        };
        let mut frame = vec![0; usize::from(permit.length)];
        frame[0] = 12;
        frame[65534] = 99;
        let mut pc = trace([record(1, 0x81, true, None, &frame)]);
        pc[16..20].copy_from_slice(&TRACE_SNAPLEN.to_le_bytes());
        let rows = Stream::live(&CONFIG, 3)
            .unwrap()
            .consume(&mut pc, 7, &[permit], usize::MAX)
            .unwrap();
        assert_eq!(rows[0].bytes, frame);
    }

    #[test]
    fn stream_keeps_pending_transfers_across_ticks_and_long_sessions() {
        let input = Permit {
            kind: "input",
            id: 0,
            length: 3,
        };
        let output = Permit {
            kind: "output",
            ..input
        };
        let records = trace(
            [
                record(
                    7,
                    0,
                    false,
                    Some(0),
                    &[0x21, 9, 0, 2, 3, 0, 2, 0, 0x11, 0x23],
                ),
                record(7, 0, true, Some(3), &[]),
            ]
            .into_iter()
            .chain((0..300).map(|i| record(20 + i, 0x81, true, None, &[0x15, 88]))),
        );
        let mut stream = Stream::new(&CONFIG, 3).unwrap();
        let mut buf = vec![];
        let mut all = vec![];
        for bytes in records.chunks(31) {
            buf.extend_from_slice(bytes);
            all.extend(
                stream
                    .consume(&mut buf, 7, &[input, output], usize::MAX)
                    .unwrap(),
            );
            assert!(buf.len() < 100);
        }
        assert_eq!(all.len(), 301);
        assert_eq!(buf.len(), 24);
        assert!(!all[0].incoming);
        assert!(
            all[1..]
                .iter()
                .all(|p| p.incoming && p.bytes == [0, 21, 88])
        );
    }

    #[test]
    fn restore_only_the_windows_unnumbered_report_byte() {
        let input = Permit {
            kind: "input",
            id: 0,
            length: 3,
        };
        let out = Permit {
            kind: "output",
            ..input
        };
        let pcap = trace([
            record(
                7,
                0,
                false,
                Some(0),
                &[0x21, 9, 0, 2, 3, 0, 2, 0, 0x11, 0x23],
            ),
            record(7, 0, true, Some(3), &[]),
            record(8, 0x81, true, None, &[0, 17, 35]),
            record(9, 0x81, true, None, &[0x7b]),
            record(10, 0x80, false, Some(0), &[0xa1, 1, 0, 1, 3, 0, 2, 0]),
            record(10, 0x80, true, Some(3), &[0x22, 0]),
            record(11, 0x81, true, None, &[0x15, 88]),
        ]);
        let packets = parse(&pcap, 7, &CONFIG, 3, &[input, out]).unwrap();
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].bytes, [0, 0x11, 0x23]);
        assert_eq!(packets[1].bytes, [0, 0x22, 0]);
        assert_eq!(packets[2].bytes, [0, 0x15, 88]);
        assert!(parse(&pcap, 7, &CONFIG, 3, &[input, INPUT]).is_err());
    }

    #[test]
    fn isolate_composite_interfaces_and_reject_ambiguous_endpoints() {
        let packet = [0x55; 64];
        let mut audio = record(4, 0x84, true, None, &packet);
        audio[16 + 22] = 0;
        let mut bulk = record(5, 0x81, true, None, &packet);
        bulk[16 + 22] = 3;
        let mut other = record(3, 0x81, true, None, &packet);
        other[16 + 19] = 8;
        let pcap = trace([
            record(1, 0x83, true, None, &packet),
            other,
            audio,
            bulk,
            record(2, 0x81, true, None, &packet),
        ]);
        assert_eq!(decode(&pcap).len(), 1);
        let cfg = composite();
        for selected in [255, 1, 2, 4] {
            assert!(parse(&pcap, 7, &cfg, selected, &[INPUT]).is_err());
        }
        for (index, value) in [
            (32 + 9 + 2, 0x81),
            (18 + 2, 0x83),
            (25 + 2, 0x81),
            (9 + 3, 1),
            (9 + 4, 3),
            (18 + 3, 2),
        ] {
            let mut bad = cfg.clone();
            bad[index] = value;
            assert!(parse(&pcap, 7, &bad, 3, &[INPUT]).is_err());
        }
        let mut mixed = record(2, 0x81, true, None, &packet);
        mixed[16 + 17] = 2;
        assert!(parse(&[pcap, mixed].concat(), 7, &cfg, 3, &[INPUT]).is_err());
    }

    #[test]
    fn ignore_failed_short_unapproved_or_unfinished_transactions() {
        let data = [0x55; 64];
        let mut failed = record(1, 2, true, None, &[]);
        failed[16 + 10] = 1;
        let mut bad_input = record(7, 0x81, true, None, &data);
        bad_input[16 + 13] = 0xc0;
        let mut truncated = record(12, 0x81, true, None, &data);
        truncated[12] += 1;
        let mut wrong_length = record(13, 0x81, true, None, &data);
        wrong_length[16 + 23] -= 1;
        let pcap = trace([
            record(1, 2, false, None, &data),
            failed,
            record(2, 2, false, None, &data),
            record(3, 2, true, None, &[]),
            record(4, 0x81, true, None, &[0x54; 64]),
            record(5, 0x81, true, None, &[0x55; 63]),
            record(6, 0x81, false, None, &data),
            bad_input,
            record(8, 0x80, true, Some(3), &[5, 1, 2, 3]),
            record(9, 0x80, false, Some(0), &GET),
            record(9, 0x80, true, Some(3), &[6, 1, 2, 3]),
            record(10, 0x80, false, Some(0), &GET),
            record(10, 0x80, true, Some(3), &[5, 1, 2]),
            truncated,
            wrong_length,
        ]);
        assert!(decode(&pcap).is_empty());
        for (index, value) in [
            (0, 0x21),
            (1, 2),
            (2, 6),
            (3, 2),
            (4, 1),
            (5, 1),
            (6, 5),
            (7, 1),
        ] {
            let mut bad = GET;
            bad[index] = value;
            let pcap = trace([
                record(7, 0x80, false, Some(0), &bad),
                record(7, 0x80, true, Some(3), &[5, 1, 2, 3]),
            ]);
            assert!(decode(&pcap).is_empty());
        }
    }

    #[test]
    fn malformed_headers_and_partial_records_never_produce_partial_reports() {
        let pcap = trace([
            record(1, 0x80, false, Some(0), &GET),
            record(1, 0x80, true, Some(3), &[5, 1, 2, 3]),
        ]);
        for i in 0..pcap.len() {
            assert!(
                parse(&pcap[..i], 7, &CONFIG, 3, &[FEATURE])
                    .unwrap_or_default()
                    .is_empty()
            );
        }
        for i in 0..CONFIG.len() {
            assert!(parse(&pcap, 7, &CONFIG[..i], 3, &[FEATURE]).is_err());
        }
        for i in [0, 4, 6, 17, 20, 24 + 8, 24 + 12] {
            let mut bad = pcap.clone();
            bad[i] = 0;
            assert!(parse(&bad, 7, &CONFIG, 3, &[FEATURE]).is_err());
        }
        let mut many = trace((1..=130).map(|id| record(id, 0x81, true, None, &[0x55; 64])));
        many.extend([1, 2, 3]);
        assert_eq!(decode(&many).len(), 128);
    }
}
