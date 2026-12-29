//! WinRT GATT reads and cancellable notification subscriptions. Vendor write paths permit only the two
//! read-only information requests recognized below. No firmware service discovery.
use super::earbuds::{Level, Parts, bytes};
use super::sessions::Feed;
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

fn wait_ready(
    deadline: Instant,
    stopped: impl Fn() -> bool,
    status: impl Fn() -> Option<AsyncStatus>,
    cancel: impl FnOnce(),
) -> Option<()> {
    loop {
        match status()? {
            AsyncStatus::Completed => return Some(()),
            AsyncStatus::Started if !stopped() && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10))
            }
            AsyncStatus::Started => {
                cancel();
                return None;
            }
            _ => return None,
        }
    }
}

fn wait<T: RuntimeType + 'static>(
    begin: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
    deadline: Instant,
    feed: Option<&Feed>,
) -> Option<T> {
    wait_with_grace(begin, deadline, feed, Duration::ZERO)
}

const DESCRIPTOR_GRACE: Duration = Duration::from_millis(800);

fn wait_with_grace<T: RuntimeType + 'static>(
    begin: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
    deadline: Instant,
    feed: Option<&Feed>,
    grace: Duration,
) -> Option<T> {
    let stopped = || feed.is_some_and(Feed::stopped);
    if stopped() || Instant::now() >= deadline {
        return None;
    }
    let op = begin().ok()?;
    // An in-flight descriptor enable may already have reached the device.
    // Give only that started operation a short chance to acknowledge so
    // teardown can undo our change. Never start new work after a stop.
    let stopping = std::cell::OnceCell::new();
    wait_ready(
        deadline,
        || stopped() && stopping.get_or_init(Instant::now).elapsed() >= grace,
        || op.Status().ok(),
        || {
            let _ = op.Cancel();
        },
    )?;
    op.GetResults().ok()
}
#[derive(Clone, Copy)]
struct Address {
    number: u64,
    ty: Option<AddressType>,
}
impl Address {
    fn explicit_type(self) -> Option<AddressType> {
        self.ty
            .filter(|t| *t == AddressType::Public || *t == AddressType::Random)
    }
    fn device(self, end: Instant, feed: &Feed) -> Option<Le> {
        wait(
            || match self.explicit_type() {
                Some(t) => Le::FromBluetoothAddressWithBluetoothAddressTypeAsync(self.number, t),
                None => Le::FromBluetoothAddressAsync(self.number),
            },
            end,
            Some(feed),
        )
    }
}
fn uuid(short: u16) -> GUID {
    GUID::from_u128((u128::from(short) << 96) | 0x00000000_0000_1000_8000_00805f9b34fb)
}
fn service(dev: &Le, id: GUID, end: Instant, feed: &Feed) -> Option<Service> {
    let result = wait(
        || dev.GetGattServicesForUuidWithCacheModeAsync(id, Cache::Uncached),
        end,
        Some(feed),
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
fn characteristic(svc: &Service, id: GUID, end: Instant, feed: &Feed) -> Option<Characteristic> {
    let result = wait(
        || svc.GetCharacteristicsForUuidWithCacheModeAsync(id, Cache::Uncached),
        end,
        Some(feed),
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
// Only discovery may fall back to the untyped address. A failed or malformed
// battery response must not send another GET to the same peripheral.
fn scan_read<T>(
    address: Address,
    mut discover: impl FnMut(Address) -> Option<T>,
    read: impl FnOnce(T) -> Option<u8>,
) -> Option<u8> {
    let endpoint = discover(address).or_else(|| {
        address.explicit_type()?;
        discover(Address {
            ty: None,
            ..address
        })
    })?;
    read(endpoint)
}
type BatteryEndpoint = (Le, Service, Characteristic);
fn battery_endpoint(
    address: Address,
    end: Instant,
    params: &[u32],
    feed: &Feed,
) -> Option<BatteryEndpoint> {
    if !feed.can_attempt() || Instant::now() >= end {
        return None;
    }
    let dev = address.device(end, feed)?;
    let svc = service(&dev, uuid((*params.first()?).try_into().ok()?), end, feed)?;
    let ch = characteristic(&svc, uuid((*params.get(1)?).try_into().ok()?), end, feed)?;
    Some((dev, svc, ch))
}
fn read_battery(
    (_dev, _svc, ch): BatteryEndpoint,
    end: Instant,
    reread: Option<u32>,
    feed: &Feed,
) -> Option<u8> {
    let read = || {
        if Instant::now() >= end {
            return None;
        }
        feed.query(false)?;
        let reply = wait(
            || ch.ReadValueWithCacheModeAsync(Cache::Uncached),
            end,
            Some(feed),
        )?;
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
        let wake = Instant::now() + pause;
        while let Some(left) = wake.checked_duration_since(Instant::now()) {
            if feed.stopped() {
                return None;
            }
            thread::sleep(left.min(Duration::from_millis(100)));
        }
        read()
    } else {
        Some(first)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Subscription {
    Existing,
    Temporary(Config),
}

// Keep an existing subscription intact. Some battery endpoints only
// acknowledge indications. Prefer notifications when both are available.
fn subscription(
    initial: Option<Config>,
    props: Props,
    admit: impl FnOnce() -> Option<()>,
) -> Option<Subscription> {
    let plan = match initial? {
        Config::None if props.contains(Props::Notify) => Subscription::Temporary(Config::Notify),
        Config::None if props.contains(Props::Indicate) => {
            Subscription::Temporary(Config::Indicate)
        }
        Config::Notify if props.contains(Props::Notify) => Subscription::Existing,
        Config::Indicate if props.contains(Props::Indicate) => Subscription::Existing,
        _ => return None,
    };
    // A rejected query must never touch the remote descriptor.
    admit()?;
    Some(plan)
}

fn while_subscribed<T>(
    plan: Option<Subscription>,
    mut configure: impl FnMut(Config) -> bool,
    receive: impl FnOnce() -> Option<T>,
    detach: impl FnOnce(),
) -> Option<T> {
    let owned = match plan {
        Some(Subscription::Existing) => false,
        Some(Subscription::Temporary(value)) if configure(value) => true,
        _ => {
            detach();
            return None;
        }
    };
    let result = receive();
    detach();
    if owned {
        configure(Config::None);
    }
    result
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
    let rx_props = rx.CharacteristicProperties().ok()?;
    if !rx_props.contains(Props::Notify) && !rx_props.contains(Props::Indicate) {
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
    let initial = wait(
        || rx.ReadClientCharacteristicConfigurationDescriptorAsync(),
        end,
        Some(stream.0),
    )
    .filter(|r| r.Status() == Ok(Status::Success))
    .and_then(|r| r.ClientCharacteristicConfigurationDescriptor().ok());
    let plan = subscription(initial, rx_props, || {
        (Instant::now() < end).then_some(())?;
        stream.0.query(true)
    });
    let feed = stream.0;
    let configure = |config| {
        let write = || rx.WriteClientCharacteristicConfigurationDescriptorAsync(config);
        let ack = if config == Config::None {
            wait(write, Instant::now() + DESCRIPTOR_GRACE, None)
        } else {
            wait_with_grace(write, end, Some(feed), DESCRIPTOR_GRACE)
        };
        ack == Some(Status::Success)
    };
    let receive = || {
        if stream.0.stopped() || Instant::now() >= end {
            return None;
        }
        if wait(
            || tx.WriteValueWithOptionAsync(&payload, mode),
            end,
            Some(stream.0),
        )? != Status::Success
        {
            return None;
        }
        let mut buffer = Vec::new();
        let (feed, publish) = stream;
        let mut until = end;
        while let Some(msg) = super::receive_until(&recv, until, || feed.stopped()) {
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
    };
    while_subscribed(plan, configure, receive, || {
        let _ = rx.RemoveValueChanged(token);
    })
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
    let end = Instant::now() + Duration::from_secs(10);
    let service_id = uuid((*cfg.values.first()?).try_into().ok()?);
    let char_id = uuid((*cfg.values.get(1)?).try_into().ok()?);
    let (dev, svc, ch) = if address == 0 {
        if rule != "gamesir-g8" || cfg.prefix != "gamesir-g8+" {
            return None;
        }
        let addr = scan(
            Filter::Prefix(cfg.prefix.to_ascii_uppercase()),
            Instant::now() + Duration::from_millis(2500),
            feed,
        )?;
        let dev = addr
            .device(end, feed)
            .or_else(|| Address { ty: None, ..addr }.device(end, feed))?;
        let name = dev.Name().ok()?.to_string_lossy().to_ascii_lowercase();
        if !name.is_empty() && !name.starts_with(&cfg.prefix) {
            return None;
        }
        // G8+ returns no results on a direct uncached UUID query. Populate
        // WinRT's service table, then select exactly one service and endpoint.
        let result = wait(
            || dev.GetGattServicesWithCacheModeAsync(Cache::Uncached),
            end,
            Some(feed),
        )?;
        if result.Status().ok()? != Status::Success {
            return None;
        }
        let mut services = result
            .Services()
            .ok()?
            .into_iter()
            .filter(|s| s.Uuid() == Ok(service_id));
        let svc = services.next()?;
        if services.next().is_some() {
            return None;
        }
        let result = wait(
            || svc.GetCharacteristicsForUuidWithCacheModeAsync(char_id, Cache::Cached),
            end,
            Some(feed),
        )?;
        if result.Status().ok()? != Status::Success {
            return None;
        }
        let list = result.Characteristics().ok()?;
        if list.Size().ok()? != 1 {
            return None;
        }
        (dev, svc, list.GetAt(0).ok()?)
    } else {
        let dev = Address {
            number: address,
            ty: None,
        }
        .device(end, feed)?;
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
        let svc = service(&dev, service_id, end, feed)?;
        let ch = characteristic(&svc, char_id, end, feed)?;
        (dev, svc, ch)
    };
    let _keep_alive = (dev, svc);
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
fn scan(filter: Filter, until: Instant, feed: &super::sessions::Feed) -> Option<Address> {
    if !feed.can_attempt() || Instant::now() >= until {
        return None;
    }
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
        while let Some(c) = super::receive_until(&rx, until, || feed.stopped()) {
            matches.insert(c.number, c);
            if matches.len() > 1 || exact {
                break;
            }
        }
        let _ = watcher.Stop();
    }
    let _ = watcher.RemoveReceived(token);
    // Multiple indistinguishable nearby devices must not receive a query.
    if matches.len() != 1 || feed.stopped() {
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
        feed,
    )?;
    let end = Instant::now() + Duration::from_secs(7);
    scan_read(
        addr,
        |a| battery_endpoint(a, end, &p, feed),
        |endpoint| read_battery(endpoint, end, None, feed),
    )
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
        feed,
    );
    let endpoint = battery_endpoint(
        Address {
            number: address,
            ty: Some(AddressType::Random),
        },
        end,
        p.get(1..)?,
        feed,
    )?;
    let pct = read_battery(endpoint, end, Some(*p.get(4)?), feed)?;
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
        feed,
    )?;
    if !super::rfcomm::paired(expected) {
        return None;
    }
    let dev = addr.device(end, feed)?;
    let id = u128::from_str_radix(cfg.services.first()?, 16).ok()?;
    let svc = service(&dev, GUID::from_u128(id), end, feed)?;
    let rx = characteristic(
        &svc,
        GUID::from_u128(id.checked_add((*cfg.values.get(4)?).into())?),
        end,
        feed,
    )?;
    let tx = characteristic(
        &svc,
        GUID::from_u128(id.checked_add((*cfg.values.get(5)?).into())?),
        end,
        feed,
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
    fn gatt_scan_only_retries_typed_discovery_and_never_a_failed_read() {
        for ty in [
            None,
            Some(AddressType::Unspecified),
            Some(AddressType::Public),
            Some(AddressType::Random),
        ] {
            let address = Address { number: 42, ty };
            let mut tried = vec![];
            let result = scan_read(
                address,
                |a| {
                    assert_eq!(a.number, address.number);
                    tried.push(a.ty);
                    (tried.len() == 2).then_some(63)
                },
                Some,
            );
            if matches!(ty, Some(AddressType::Public | AddressType::Random)) {
                assert_eq!(tried, [ty, None]);
                assert_eq!(result, Some(63));
            } else {
                assert_eq!(tried, [ty]);
                assert_eq!(result, None);
            }
            tried.clear();
            let mut reads = 0;
            let malformed = scan_read(
                address,
                |a| {
                    tried.push(a.ty);
                    Some(())
                },
                |()| {
                    reads += 1;
                    None
                },
            );
            assert_eq!(malformed, None);
            assert_eq!(tried, [ty]);
            assert_eq!(reads, 1);
        }
    }
    #[test]
    fn gatt_subscription_accepts_an_indication_only_receiver() {
        use Subscription::*;
        let admit = || Some(());
        let both = Props::Notify | Props::Indicate;
        for (flags, cfg) in [
            (Props::Indicate, Config::Indicate),
            (Props::Notify, Config::Notify),
            (both, Config::Notify),
        ] {
            assert_eq!(
                subscription(Some(Config::None), flags, admit),
                Some(Temporary(cfg))
            );
            assert_eq!(subscription(Some(Config::None), flags, || None), None);
            assert_eq!(subscription(Some(cfg), flags, admit), Some(Existing));
            assert_eq!(subscription(None, flags, || unreachable!()), None);
        }
        assert_eq!(
            subscription(Some(Config::Indicate), both, admit),
            Some(Existing)
        );
        assert_eq!(
            subscription(Some(Config::Notify), Props::Indicate, || unreachable!()),
            None
        );
        assert_eq!(
            subscription(Some(Config::Indicate), Props::Notify, || unreachable!()),
            None
        );
        assert_eq!(
            subscription(Some(Config::None), Props::Read, || unreachable!()),
            None
        );
    }

    #[test]
    fn gatt_subscription_only_writes_a_known_disabled_descriptor() {
        use Subscription::*;
        use std::cell::Cell;
        for plan in [
            None,
            Some(Existing),
            Some(Temporary(Config::Indicate)),
            Some(Temporary(Config::Notify)),
        ] {
            for accepted in [false, true] {
                for response in [None, Some(34)] {
                    let mut writes = vec![];
                    let detached = Cell::new(false);
                    let result = while_subscribed(
                        plan,
                        |config| {
                            assert_eq!(detached.get(), config == Config::None);
                            writes.push(config);
                            accepted
                        },
                        || {
                            assert!(!detached.get());
                            assert!(plan == Some(Existing) || plan.is_some() && accepted);
                            response
                        },
                        || detached.set(true),
                    );
                    assert!(detached.get());
                    let expected = match plan {
                        Some(Temporary(c)) if accepted => vec![c, Config::None],
                        Some(Temporary(c)) => vec![c],
                        _ => vec![],
                    };
                    assert_eq!(writes, expected);
                    let received = plan == Some(Existing) || plan.is_some() && accepted;
                    assert_eq!(result, if received { response } else { None });
                }
            }
        }
    }

    #[test]
    fn gatt_pending_operation_honors_stop_before_deadline_but_keeps_completed_cleanup() {
        use std::cell::Cell;
        let cancelled = Cell::new(0);
        let polls = Cell::new(0);
        let cancel = || cancelled.set(cancelled.get() + 1);
        let end = Instant::now() + Duration::from_secs(7);
        assert!(
            wait_ready(
                end,
                || polls.get() >= 2,
                || {
                    polls.set(polls.get() + 1);
                    Some(AsyncStatus::Started)
                },
                cancel
            )
            .is_none()
        );
        assert_eq!((polls.get(), cancelled.get()), (2, 1));
        assert!(wait_ready(end, || true, || Some(AsyncStatus::Completed), cancel).is_some());
        assert_eq!(cancelled.get(), 1);
        assert!(
            wait_ready(
                Instant::now(),
                || false,
                || Some(AsyncStatus::Started),
                cancel
            )
            .is_none()
        );
        assert_eq!(cancelled.get(), 2);
    }
    #[test]
    fn gamesir_only_accepts_base_info() {
        let mut buf = [0; 20];
        buf[19] = 81;
        assert_eq!(cyclone(&buf), None);
        buf[0] = 0xc9;
        assert_eq!(cyclone(&buf), Some((81, false)));
        let g8 =
            |b: &[u8]| crate::hid::system::decode("gamesir-g8", b).map(|d| (d.percent, d.charging));
        assert_eq!(g8(&buf), Some((81, false)));
        assert_eq!(g8(&buf[..18]), None);
        buf[1] = 0xc9;
        assert_eq!(cyclone(&buf[1..]), Some((81, false)));
        buf[19] = 255;
        assert_eq!(cyclone(&buf[1..]), Some((-1, true)));
        assert_eq!(g8(&buf[1..]), Some((-1, true)));
        buf[19] = 101;
        assert_eq!(g8(&buf), None);
        for offset in 0..=20 {
            assert_eq!(cyclone(&buf[offset..]), None)
        }
    }
}
