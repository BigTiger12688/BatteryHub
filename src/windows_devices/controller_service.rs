//! Read a connected controller's coarse status from an existing local service.
//! One bounded status request on the Windows worker, never a HID command.
//! Only the shipped Windows provider may specify a pipe or request.
use super::{Targets, opaque_id, spec::ControllerFeed};
use crate::{
    Device,
    hid::system::{Provider, provider},
};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::ClientOptions,
};

const MAX_FRAME: usize = 64 * 1024;

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = data.split_first()?;
        *data = rest;
        if shift == 63 && byte > 1 {
            return None;
        }
        n |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

#[derive(Clone, Copy)]
enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Other,
}

// Decode just the two wire types used for status. Unknown fixed-width
// fields are skipped. Never interpret a partial or ambiguous scalar.
struct Message<'a>(Vec<(u32, Value<'a>)>);
impl<'a> Message<'a> {
    fn parse(mut data: &'a [u8]) -> Option<Self> {
        let mut values = Vec::new();
        while !data.is_empty() {
            let tag = u32::try_from(varint(&mut data)?).ok()?;
            if tag < 8 || values.len() >= 128 {
                return None;
            }
            let value = match tag & 7 {
                0 => Value::Int(varint(&mut data)?),
                2 => {
                    let len = usize::try_from(varint(&mut data)?).ok()?;
                    let (part, rest) = data.split_at_checked(len)?;
                    data = rest;
                    Value::Bytes(part)
                }
                1 | 5 => {
                    data = data.get(if tag & 7 == 1 { 8.. } else { 4.. })?;
                    Value::Other
                }
                _ => return None,
            };
            values.push((tag >> 3, value));
        }
        Some(Self(values))
    }
    fn one(&self, key: u32) -> Option<Value<'a>> {
        let mut all = self.0.iter().filter(|(k, _)| *k == key);
        let value = all.next()?.1;
        all.next().is_none().then_some(value)
    }
    fn number(&self, key: u32) -> Option<u32> {
        let Value::Int(n) = self.one(key)? else {
            return None;
        };
        u32::try_from(n).ok()
    }
    fn string(&self, key: u32) -> Option<&'a str> {
        let Value::Bytes(bytes) = self.one(key)? else {
            return None;
        };
        let text = std::str::from_utf8(bytes).ok()?.trim();
        (!text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control))
            .then_some(text)
    }
}

fn decode(rule: &Provider, feed: &ControllerFeed, response: &[u8]) -> Option<Vec<Device>> {
    let envelope = Message::parse(response)?;
    if [feed.response, feed.success]
        .iter()
        .any(|&[k, v]| envelope.number(k) != Some(v))
    {
        return None;
    }
    let Value::Bytes(body) = envelope.one(feed.table[0])? else {
        return None;
    };
    let records = Message::parse(body)?;
    let mut result = Vec::new();
    let mut identities = std::collections::BTreeSet::new();
    for (index, field) in records.0 {
        if index != feed.table[1] {
            continue;
        }
        let Value::Bytes(data) = field else {
            return None;
        };
        let row = Message::parse(data)?;
        if !feed.require.iter().all(|&[k, v]| row.number(k) == Some(v)) {
            continue;
        }
        let (Some(uid), Some(name), Some(raw)) = (
            row.string(feed.identity),
            row.string(feed.name),
            row.number(feed.level),
        ) else {
            continue;
        };
        let key = format!("{}:{}", rule.id, opaque_id(uid));
        if !identities.insert(key.clone()) {
            return None;
        }
        let Ok(level) = u8::try_from(raw) else {
            continue;
        };
        if let Some(mut d) = rule.decode(&[level]) {
            d.key = key;
            d.name = name.to_owned();
            result.push(d);
        }
    }
    Some(result)
}

async fn exchange(rule: &Provider, feed: &ControllerFeed) -> Option<Vec<Device>> {
    // SECURITY_ANONYMOUS with SQOS_PRESENT: the server never gets the
    // caller's identity or an impersonation token, even when elevated.
    let mut pipe = ClientOptions::new()
        .security_qos_flags(0)
        .open(format!(r"\\.\pipe\{}", feed.pipe))
        .ok()?;
    let mut request = feed.marker.as_bytes().to_vec();
    request.extend_from_slice(&(feed.request.len() as u32).to_le_bytes());
    request.extend_from_slice(&feed.request);
    pipe.write_all(&request).await.ok()?;
    let mut header = vec![0; feed.marker.len()];
    // The service may interleave unsolicited change events with the reply.
    for _ in 0..6 {
        pipe.read_exact(&mut header).await.ok()?;
        if header != feed.marker.as_bytes() {
            return None;
        }
        let size = pipe.read_u32_le().await.ok()? as usize;
        if !(1..=MAX_FRAME).contains(&size) {
            return None;
        }
        let mut body = vec![0; size];
        pipe.read_exact(&mut body).await.ok()?;
        if let Some(samples) = decode(rule, feed, &body) {
            return Some(samples);
        }
    }
    None
}

fn read(rule: &Provider) -> Option<Vec<Device>> {
    let feed = rule.src.controller_feed.as_deref().filter(|f| f.valid())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .ok()?;
    rt.block_on(async {
        tokio::time::timeout(
            Duration::from_millis(feed.timeout_ms.into()),
            exchange(rule, feed),
        )
        .await
        .ok()?
    })
}

pub(super) fn append(devices: &mut Vec<Device>, targets: Option<&Targets>, unreported: usize) {
    if unreported == 0 || !super::requested(targets, "controllerService") {
        return;
    }
    if let Some(rule) = provider("controllerService").filter(Provider::enabled)
        && let Some(samples) = read(&rule)
        && samples.len() <= unreported
    {
        devices.extend(
            samples
                .into_iter()
                .filter(|d| targets.is_none_or(|keys| keys.contains_key(&d.key))),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ServerOptions;

    fn profile() -> Provider {
        let mut rule = provider("controllerService").unwrap();
        let f = rule.src.controller_feed.as_deref_mut().unwrap();
        assert!(f.valid());
        assert_eq!(f.pipe, "fcs.sock");
        f.pipe = format!(
            "batteryhub-{}-{}",
            std::process::id(),
            opaque_id(std::thread::current().name().unwrap())
        );
        rule
    }
    fn packet(bytes: &[u8]) -> Vec<u8> {
        let mut frame = b"FDG_PROTOCOL\n".to_vec();
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(bytes);
        frame
    }
    fn record(uid: u8, level: u8) -> Vec<u8> {
        let model = b"Controller (Flydigi Direwolf 4)";
        let mut row = vec![0x0a, model.len() as u8];
        row.extend_from_slice(model);
        row.extend_from_slice(&[
            0x10, 1, 0x18, 2, 0x3a, 1, uid, 0x40, 1, 0x48, level, 0x58, 0xde, 8, 0x60, 0x8e, 5,
        ]);
        row
    }
    fn payload(rows: &[Vec<u8>]) -> Vec<u8> {
        let mut table = vec![];
        for row in rows {
            table.extend([10, row.len() as u8]);
            table.extend(row);
        }
        assert!(table.len() < 128);
        let mut reply = vec![8, 129, 32, 16, 1, 42, table.len() as u8];
        reply.extend(table);
        reply
    }
    fn devices(rule: &Provider, rows: &[Vec<u8>]) -> Vec<Device> {
        decode(
            rule,
            rule.src.controller_feed.as_ref().unwrap(),
            &payload(rows),
        )
        .unwrap_or_default()
    }

    #[test]
    fn live_bars_and_charging_are_distinct() {
        let rule = profile();
        for raw in 1..=5 {
            let d = devices(&rule, &[record(b'a', raw)]).remove(0);
            assert_eq!(d.percent, i32::from(raw) * 20);
            assert_eq!(d.level, format!("{raw}/5"));
            assert!(!d.full && !d.full_signal && !d.charging);
            assert_eq!(d.library_id.as_deref(), Some("flydigi-station"));
            assert_eq!(d.via, "2.4 GHz");
            assert_eq!(d.name, "Controller (Flydigi Direwolf 4)");
        }
        let d = devices(&rule, &[record(b'b', 6)]).remove(0);
        assert!(d.charging && !d.full && d.percent == -1);
        for raw in [0, 7, 120] {
            assert!(devices(&rule, &[record(b'a', raw)]).is_empty());
        }
    }

    #[test]
    fn reject_wrong_or_ambiguous_records() {
        let rule = profile();
        let row = record(b'a', 4);
        for (back, value) in [
            (16, 2),
            (14, 3),
            (14, 1),
            (11, 0),
            (9, 0),
            (5, 0xdf),
            (2, 0x8d),
        ] {
            let mut other = row.clone();
            other[row.len() - back] = value;
            let ds = devices(&rule, &[other, record(b'b', 1)]);
            assert_eq!(ds.len(), 1, "changed field {back}");
            assert_eq!(ds[0].level, "1/5");
        }
        let mut duplicate = row.clone();
        duplicate.extend([0x48, 3]);
        assert!(devices(&rule, &[duplicate]).is_empty());
        assert!(devices(&rule, &[row.clone(), record(b'a', 2)]).is_empty());
        let pads = devices(&rule, &[row, record(b'b', 3)]);
        assert_eq!(pads.len(), 2);
        assert_ne!(pads[0].key, pads[1].key);
        assert_eq!(pads[1].key, devices(&rule, &[record(b'b', 4)])[0].key);
    }

    #[test]
    fn rejects_incomplete_or_invalid_messages() {
        let rule = profile();
        let feed = rule.src.controller_feed.as_ref().unwrap();
        let reply = payload(&[record(b'd', 3)]);
        for n in 0..reply.len() {
            assert!(decode(&rule, feed, &reply[..n]).is_none());
        }
        for i in [1, 4] {
            let mut bad = reply.clone();
            bad[i] ^= 1;
            assert!(decode(&rule, feed, &bad).is_none());
        }
        for bad in [
            vec![8, 0xff],
            vec![0],
            vec![0xff; 11],
            vec![9, 0, 0, 0],
            vec![10, 255, 8],
            [8, 1].repeat(129),
        ] {
            assert!(Message::parse(&bad).is_none());
        }
        for pipe in ["", r"\\remote\pipe\app", r"other\port", "..", "pipe:cmd"] {
            let mut spec = feed.clone();
            spec.pipe = pipe.into();
            assert!(!spec.valid());
        }
    }

    #[test]
    fn partial_reads_and_unrelated_frames_on_a_real_local_pipe() {
        let rule = profile();
        let f = rule.src.controller_feed.as_deref().unwrap();
        assert!(f.valid());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut server = ServerOptions::new()
                .first_pipe_instance(true)
                .create(format!(r"\\.\pipe\{}", f.pipe))
                .unwrap();
            let expected = packet(&[8, 129, 32, 26, 0]);
            let task = tokio::spawn(async move {
                server.connect().await.unwrap();
                let mut req = vec![0; expected.len()];
                server.read_exact(&mut req).await.unwrap();
                assert_eq!(req, expected);
                let mut bytes = packet(&[8, 130, 32, 16, 1]);
                bytes.extend(packet(&payload(&[record(b'x', 4)])));
                for chunk in bytes.chunks(7) {
                    server.write_all(chunk).await.unwrap();
                    tokio::task::yield_now().await;
                }
                server
            });
            let pads = tokio::time::timeout(Duration::from_secs(2), exchange(&rule, f))
                .await
                .unwrap()
                .unwrap();
            let _server = task.await.unwrap();
            assert_eq!(pads[0].level, "4/5");
        });
    }

    #[test]
    fn missing_and_unresponsive_server_do_not_block_the_worker() {
        let mut rule = profile();
        let f = rule.src.controller_feed.as_mut().unwrap();
        f.timeout_ms = 60;
        let name = format!(r"\\.\pipe\{}", f.pipe);
        assert!(read(&rule).is_none());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap();
        let _server = {
            let _guard = rt.enter();
            ServerOptions::new()
                .first_pipe_instance(true)
                .create(name)
                .unwrap()
        };
        let started = std::time::Instant::now();
        assert!(read(&rule).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
