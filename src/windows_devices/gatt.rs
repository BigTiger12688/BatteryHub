//! Short, bounded WinRT GATT sessions. Vendor write paths permit only the two
//! read-only information requests recognized below. No firmware service discovery.
use super::{
    earbuds::{Level, Parts, bytes},
    protocols,
};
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
fn read_battery(address: Address, end: Instant, reread: bool) -> Option<u8> {
    let dev = address.device(end)?;
    let svc = service(&dev, uuid(0x180f), end)?;
    let ch = characteristic(&svc, uuid(0x2a19), end)?;
    let read = || {
        let reply = wait(ch.ReadValueWithCacheModeAsync(Cache::Uncached).ok()?, end)?;
        if reply.Status().ok()? != Status::Success {
            return None;
        }
        let value = bytes(reply.Value().ok()?)?;
        (value.len() == 1 && value[0] <= 100).then_some(value[0])
    };
    let first = read()?;
    if reread {
        // EMBERTON II may initially return a stale value. Never promote it.
        if end.saturating_duration_since(Instant::now()) <= Duration::from_millis(2500) {
            return None;
        }
        thread::sleep(Duration::from_millis(2500));
        read()
    } else {
        Some(first)
    }
}

enum Probe {
    GameSir,
    Jbl,
}
fn notifications<T>(
    rx: &Characteristic,
    tx: &Characteristic,
    probe: Probe,
    end: Instant,
    parse: impl Fn(&[u8]) -> Option<T>,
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
    let request: &[u8] = match probe {
        Probe::GameSir => &[1, 1],
        Probe::Jbl => &[0xaa, 0x11, 0],
    };
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(request).ok()?;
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
    let change = initial != Some(Config::Notify);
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
        if Instant::now() >= end
            || wait(tx.WriteValueWithOptionAsync(&payload, mode).ok()?, end)? != Status::Success
        {
            return None;
        }
        let mut buffer = Vec::new();
        loop {
            let msg = recv
                .recv_timeout(end.checked_duration_since(Instant::now())?)
                .ok()?;
            if matches!(probe, Probe::GameSir) {
                buffer.clear()
            }
            if buffer.len() + msg.len() > 8192 {
                return None;
            }
            buffer.extend(msg);
            if let Some(reading) = parse(&buffer) {
                return Some(reading);
            }
        }
    })();
    let _ = rx.RemoveValueChanged(token);
    if change
        && let Ok(op) = rx
            .WriteClientCharacteristicConfigurationDescriptorAsync(initial.unwrap_or(Config::None))
    {
        let _ = wait(op, Instant::now() + Duration::from_millis(800));
    }
    reply
}

fn cyclone(data: &[u8]) -> Option<(i32, bool)> {
    let value = match data {
        [0xc9, rest @ ..] if rest.len() == 19 => rest[18],
        _ if data.len() == 19 => data[18],
        _ => return None,
    };
    match value {
        0..=100 => Some((value.into(), false)),
        255 => Some((-1, true)),
        _ => None,
    }
}
pub fn gamesir(address: u64) -> Option<(i32, bool)> {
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
            .starts_with("gamesir-cyclone")
    {
        return None;
    }
    let svc = service(&dev, uuid(0x8650), end)?;
    let ch = characteristic(&svc, uuid(0x865f), end)?;
    notifications(&ch, &ch, Probe::GameSir, end, cyclone)
}

#[derive(Clone, Copy)]
enum Filter {
    Jbl,
    Armor,
    Exact(u64),
}
fn candidate(args: &Args, filter: Filter) -> Option<Address> {
    let number = args.BluetoothAddress().ok()?;
    if number == 0 {
        return None;
    }
    let matched = match filter {
        Filter::Jbl => args
            .Advertisement()
            .ok()?
            .GetManufacturerDataByCompanyId(0x57)
            .ok()?
            .into_iter()
            .any(|m| {
                m.Data()
                    .ok()
                    .and_then(bytes)
                    .is_some_and(|v| v.starts_with(&[0x07, 0x21]))
            }),
        Filter::Armor => args
            .Advertisement()
            .ok()?
            .LocalName()
            .ok()?
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("ARMOR-X"),
        Filter::Exact(n) => number == n,
    };
    matched.then_some(Address {
        number,
        ty: args.BluetoothAddressType().ok(),
    })
}
fn scan(filter: Filter, until: Instant) -> Option<Address> {
    let watcher = Watcher::new().ok()?;
    watcher
        .SetScanningMode(if matches!(filter, Filter::Exact(_)) {
            BluetoothLEScanningMode::Passive
        } else {
            BluetoothLEScanningMode::Active
        })
        .ok()?;
    let (tx, rx) = mpsc::sync_channel(32);
    let callback = TypedEventHandler::<Watcher, Args>::new(move |_, args| {
        if let Some(addr) = args.as_ref().and_then(|a| candidate(a, filter)) {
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
            if matches.len() > 1 || matches!(filter, Filter::Exact(_)) {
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
pub fn armor() -> Option<u8> {
    let addr = scan(Filter::Armor, Instant::now() + Duration::from_millis(2500))?;
    let end = Instant::now() + Duration::from_secs(7);
    read_battery(addr, end, false).or_else(|| {
        read_battery(
            Address {
                number: addr.number,
                ty: None,
            },
            end,
            false,
        )
    })
}
pub fn marshall(address: u64, end: Instant) -> Option<Parts> {
    let _ = scan(
        Filter::Exact(address),
        end.min(Instant::now() + Duration::from_millis(1200)),
    );
    let pct = read_battery(
        Address {
            number: address,
            ty: Some(AddressType::Random),
        },
        end,
        true,
    )?;
    Some(Parts::single(Level::new(pct, false)?, true))
}
pub fn jbl(expected: u64, end: Instant) -> Option<Parts> {
    let addr = scan(
        Filter::Jbl,
        end.min(Instant::now() + Duration::from_millis(2500)),
    )?;
    if !super::rfcomm::paired(expected) {
        return None;
    }
    let dev = addr.device(end)?;
    let id = 0x65786365_6c70_6f69_6e74_2e636f6d0000;
    let svc = service(&dev, GUID::from_u128(id), end)?;
    let rx = characteristic(&svc, GUID::from_u128(id + 1), end)?;
    let tx = characteristic(&svc, GUID::from_u128(id + 2), end)?;
    notifications(&rx, &tx, Probe::Jbl, end, |p| {
        protocols::jbl(p, expected, addr.number)
    })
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
        buf[19] = 255;
        assert_eq!(cyclone(&buf[1..]), Some((-1, true)));
        buf[19] = 101;
        for offset in 0..=20 {
            assert_eq!(cyclone(&buf[offset..]), None)
        }
    }
}
