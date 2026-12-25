//! WinRT GATT reads and cancellable notification subscriptions. Vendor write paths permit only the two
//! read-only information requests recognized below. No firmware service discovery.
use super::earbuds::{Level, Parts, bytes};
use std::{
    collections::BTreeMap,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Devices::Bluetooth::{
        Advertisement::{
            BluetoothLEAdvertisementReceivedEventArgs as Args,
            BluetoothLEAdvertisementWatcher as Watcher, BluetoothLEScanningMode,
        },
        BluetoothAddressType as AddressType, BluetoothCacheMode as Cache, BluetoothLEDevice as Le,
        GenericAttributeProfile::{
            GattCharacteristic as Characteristic, GattCharacteristicProperties as Props,
            GattClientCharacteristicConfigurationDescriptorValue as Config,
            GattCommunicationStatus as Status, GattDeviceService as Service,
            GattValueChangedEventArgs, GattWriteOption,
        },
    },
    Foundation::TypedEventHandler,
    Storage::Streams::DataWriter,
    core::{GUID, RuntimeType},
};
use windows_future::{AsyncStatus, IAsyncOperation};

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, deadline: Instant) -> Option<T> {
    loop {
        match op.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Started if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10))
            }
            AsyncStatus::Started => {
                let _ = op.Cancel();
                return None;
            }
            _ => return None,
        }
    }
}
#[derive(Clone, Copy)]
struct Address {
    number: u64,
    ty: Option<AddressType>,
}
impl Address {
    fn device(self, end: Instant) -> Option<Le> {
        let op = match self.ty {
            Some(t) if t == AddressType::Public || t == AddressType::Random => {
                Le::FromBluetoothAddressWithBluetoothAddressTypeAsync(self.number, t)
            }
            _ => Le::FromBluetoothAddressAsync(self.number),
        };
        wait(op.ok()?, end)
    }
}
fn uuid(short: u16) -> GUID {
    GUID::from_u128((u128::from(short) << 96) | 0x00000000_0000_1000_8000_00805f9b34fb)
}
fn service(dev: &Le, id: GUID, end: Instant) -> Option<Service> {
    let result = wait(
        dev.GetGattServicesForUuidWithCacheModeAsync(id, Cache::Uncached)
            .ok()?,
        end,
    )?;
    if result.Status().ok()? != Status::Success {
        return None;
    }
    let list = result.Services().ok()?;
    if list.Size().ok()? != 1 {
        return None;
    }
    list.GetAt(0).ok()
}
fn characteristic(svc: &Service, id: GUID, end: Instant) -> Option<Characteristic> {
    let result = wait(
        svc.GetCharacteristicsForUuidWithCacheModeAsync(id, Cache::Uncached)
            .ok()?,
        end,
    )?;
    if result.Status().ok()? != Status::Success {
        return None;
    }
    let list = result.Characteristics().ok()?;
    if list.Size().ok()? != 1 {
        return None;
    }
    list.GetAt(0).ok()
}
fn read_battery(
    address: Address,
    end: Instant,
    params: &[u32],
    reread: Option<u32>,
    feed: &super::sessions::Feed,
) -> Option<u8> {
    let dev = address.device(end)?;
    let svc = service(&dev, uuid((*params.first()?).try_into().ok()?), end)?;
    let ch = characteristic(&svc, uuid((*params.get(1)?).try_into().ok()?), end)?;
    let read = || {
        feed.query(false)?;
        let reply = wait(ch.ReadValueWithCacheModeAsync(Cache::Uncached).ok()?, end)?;
        if reply.Status().ok()? != Status::Success {
            return None;
        }
        let value = bytes(reply.Value().ok()?)?;
        (value.len() == 1 && value[0] <= 100).then_some(value[0])
    };
    let first = read()?;
    if let Some(delay) = reread {
        let pause = Duration::from_millis(delay.into());
        if end.saturating_duration_since(Instant::now()) <= pause {
            return None;
        }
        thread::sleep(pause);
        read()
    } else {
        Some(first)
    }
}

fn notifications<T>(
    rx: &Characteristic,
    tx: &Characteristic,
    rule: &str,
    accumulate: bool,
    end: Instant,
    parse: impl Fn(&[u8]) -> Option<T>,
    stream: (&super::sessions::Feed, impl Fn(T)),
) -> Option<T> {
    let props = tx.CharacteristicProperties().ok()?;
    if !rx.CharacteristicProperties().ok()?.contains(Props::Notify) {
        return None;
    }
    let mode = if props.contains(Props::Write) {
        GattWriteOption::WriteWithResponse
    } else if props.contains(Props::WriteWithoutResponse) {
        GattWriteOption::WriteWithoutResponse
    } else {
        return None;
    };
    let (request, _) = crate::hid::system::query(rule, 0)?;
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&request).ok()?;
    let payload = writer.DetachBuffer().ok()?;
    let (sender, recv) = mpsc::sync_channel(32);
    let cb = TypedEventHandler::<Characteristic, GattValueChangedEventArgs>::new(move |_, args| {
        if let Some(data) = args
            .as_ref()
            .and_then(|a| bytes(a.CharacteristicValue().ok()?))
        {
            let _ = sender.try_send(data);
        }
        Ok(())
    });
    let token = rx.ValueChanged(&cb).ok()?;
    // Preserve an existing notification subscription from a different app.
    let initial = rx
        .ReadClientCharacteristicConfigurationDescriptorAsync()
        .ok()
        .and_then(|op| wait(op, end))
        .filter(|r| r.Status() == Ok(Status::Success))
        .and_then(|r| r.ClientCharacteristicConfigurationDescriptor().ok());
    if stream.0.stopped() || (stream.0.listen && initial.is_none()) {
        let _ = rx.RemoveValueChanged(token);
        return None;
    }
    let change = initial != Some(Config::Notify);
    let mut modified = false;
    let reply = (|| {
        if change
            && wait(
                rx.WriteClientCharacteristicConfigurationDescriptorAsync(Config::Notify)
                    .ok()?,
                end,
            )? != Status::Success
        {
            return None;
        }
        modified = change;
        if stream.0.stopped() || Instant::now() >= end {
            return None;
        }
        stream.0.query(true)?;
        if wait(tx.WriteValueWithOptionAsync(&payload, mode).ok()?, end)? != Status::Success {
            return None;
        }
        let mut buffer = Vec::new();
        let (feed, publish) = stream;
        let mut until = end;
        while !feed.stopped() {
            let left = until.checked_duration_since(Instant::now())?;
            let msg = match recv.recv_timeout(left.min(Duration::from_millis(200))) {
                Ok(v) => v,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            if !accumulate {
                buffer.clear()
            }
            if buffer.len() + msg.len() > 8192 {
                return None;
            }
            buffer.extend(msg);
            if let Some(reading) = parse(&buffer) {
                if !feed.listen {
                    return Some(reading);
                }
                publish(reading);
                buffer.clear();
                until = Instant::now() + feed.idle;
            }
        }
        None
    })();
    let _ = rx.RemoveValueChanged(token);
    if modified
        && let Ok(op) = rx
            .WriteClientCharacteristicConfigurationDescriptorAsync(initial.unwrap_or(Config::None))
    {
        let _ = wait(op, Instant::now() + Duration::from_millis(800));
    }
    reply
}

#[cfg(test)]
fn cyclone(data: &[u8]) -> Option<(i32, bool)> {
    let d = crate::hid::system::decode("gamesir", data)?;
    Some((d.percent, d.charging))
}
pub fn paired_notify(
    rule: &str,
    address: u64,
    feed: &super::sessions::Feed,
) -> Option<crate::Device> {
    let cfg = crate::hid::system::source(rule)?;
    let end = Instant::now() + Duration::from_secs(7);
    let dev = Address {
        number: address,
        ty: None,
    }
    .device(end)?;
    if !dev
        .DeviceInformation()
        .ok()?
        .Pairing()
        .ok()?
        .IsPaired()
        .ok()?
        || !dev
            .Name()
            .ok()?
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(&cfg.prefix)
    {
        return None;
    }
    let svc = service(&dev, uuid((*cfg.values.first()?).try_into().ok()?), end)?;
    let ch = characteristic(&svc, uuid((*cfg.values.get(1)?).try_into().ok()?), end)?;
    notifications(
        &ch,
        &ch,
        rule,
        false,
        end,
        |r| crate::hid::system::decode(rule, r),
        (feed, |d| feed.whole(d, rule)),
    )
}

enum Filter {
    Manufacturer(u16, [u8; 2]),
    Prefix(String),
    Exact(u64),
}
fn candidate(args: &Args, filter: &Filter) -> Option<Address> {
    let number = args.BluetoothAddress().ok()?;
    if number == 0 {
        return None;
    }
    let matched = match filter {
        Filter::Manufacturer(company, prefix) => args
            .Advertisement()
            .ok()?
            .GetManufacturerDataByCompanyId(*company)
            .ok()?
            .into_iter()
            .any(|m| {
                m.Data()
                    .ok()
                    .and_then(bytes)
                    .is_some_and(|v| v.starts_with(prefix))
            }),
        Filter::Prefix(prefix) => args
            .Advertisement()
            .ok()?
            .LocalName()
            .ok()?
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with(prefix.as_str()),
        Filter::Exact(n) => number == *n,
    };
    matched.then_some(Address {
        number,
        ty: args.BluetoothAddressType().ok(),
    })
}
fn scan(filter: Filter, until: Instant) -> Option<Address> {
    let exact = matches!(filter, Filter::Exact(_));
    let watcher = Watcher::new().ok()?;
    watcher
        .SetScanningMode(if exact {
            BluetoothLEScanningMode::Passive
        } else {
            BluetoothLEScanningMode::Active
        })
        .ok()?;
    let (tx, rx) = mpsc::sync_channel(32);
    let callback = TypedEventHandler::<Watcher, Args>::new(move |_, args| {
        if let Some(addr) = args.as_ref().and_then(|a| candidate(a, &filter)) {
            let _ = tx.try_send(addr);
        }
        Ok(())
    });
    let token = watcher.Received(&callback).ok()?;
    let mut matches = BTreeMap::new();
    if watcher.Start().is_ok() {
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let Ok(c) = rx.recv_timeout(left) else { break };
            matches.insert(c.number, c);
            if matches.len() > 1 || exact {
                break;
            }
        }
        let _ = watcher.Stop();
    }
    let _ = watcher.RemoveReceived(token);
    // Multiple indistinguishable nearby devices must not receive a query.
    if matches.len() != 1 {
        return None;
    }
    matches.into_values().next()
}
pub fn scan_battery(rule: &str, feed: &super::sessions::Feed) -> Option<u8> {
    let cfg = crate::hid::system::source(rule)?;
    let p = cfg.values;
    let addr = scan(
        Filter::Prefix(cfg.prefix),
        Instant::now() + Duration::from_millis((*p.get(2)?).into()),
    )?;
    let end = Instant::now() + Duration::from_secs(7);
    read_battery(addr, end, &p, None, feed).or_else(|| {
        if !feed.can_attempt() {
            return None;
        }
        read_battery(
            Address {
                number: addr.number,
                ty: None,
            },
            end,
            &p,
            None,
            feed,
        )
    })
}
pub fn read_remote(
    address: u64,
    end: Instant,
    p: &[u32],
    feed: &super::sessions::Feed,
) -> Option<Parts> {
    let _ = scan(
        Filter::Exact(address),
        end.min(Instant::now() + Duration::from_millis((*p.get(3)?).into())),
    );
    let pct = read_battery(
        Address {
            number: address,
            ty: Some(AddressType::Random),
        },
        end,
        p.get(1..)?,
        Some(*p.get(4)?),
        feed,
    )?;
    Some(Parts::single(Level::new(pct, false)?, true))
}
pub fn addressed(
    rule: &str,
    cfg: &crate::hid::system::Source,
    expected: u64,
    end: Instant,
    feed: &super::sessions::Feed,
) -> Option<Parts> {
    let stream = cfg.audio.as_ref()?.stream.as_ref()?;
    let [company, hi, lo, ..] = cfg.values.as_slice() else {
        return None;
    };
    let addr = scan(
        Filter::Manufacturer(
            (*company).try_into().ok()?,
            [(*hi).try_into().ok()?, (*lo).try_into().ok()?],
        ),
        end.min(Instant::now() + Duration::from_millis((*cfg.values.get(3)?).into())),
    )?;
    if !super::rfcomm::paired(expected) {
        return None;
    }
    let dev = addr.device(end)?;
    let id = u128::from_str_radix(cfg.services.first()?, 16).ok()?;
    let svc = service(&dev, GUID::from_u128(id), end)?;
    let rx = characteristic(
        &svc,
        GUID::from_u128(id.checked_add((*cfg.values.get(4)?).into())?),
        end,
    )?;
    let tx = characteristic(
        &svc,
        GUID::from_u128(id.checked_add((*cfg.values.get(5)?).into())?),
        end,
    )?;
    notifications(
        &rx,
        &tx,
        rule,
        true,
        end,
        |p| stream.addressed(p, expected, addr.number),
        (feed, |p| feed.split(p)),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gamesir_only_accepts_base_info() {
        let mut buf = [0; 20];
        buf[19] = 81;
        assert_eq!(cyclone(&buf), None);
        buf[0] = 0xc9;
        assert_eq!(cyclone(&buf), Some((81, false)));
        buf[1] = 0xc9;
        assert_eq!(cyclone(&buf[1..]), Some((81, false)));
        buf[19] = 255;
        assert_eq!(cyclone(&buf[1..]), Some((-1, true)));
        buf[19] = 101;
        for offset in 0..=20 {
            assert_eq!(cyclone(&buf[offset..]), None)
        }
    }
}
