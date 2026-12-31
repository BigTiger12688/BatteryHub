//! Deterministic event injection at the same boundary as the desktop pollers.
//! No USB, radio, process-wide clock changes or access to user data.
use super::*;
use crate::Component;
use crate::windows_devices::{Reception, Sample};

const START: i64 = 1_791_234_500;
// The fourth key uses a registered scheduled prefix only for routing.
// All event payloads are synthetic and independent of the decoder.
const KEYS: [&str; 4] = ["sim:alpha", "sim:beta", "custom:abcd1234", "lark:a2:sim"];
const DELTAS: [i64; 13] = [0, 1, 2, 3, 5, 30, 59, 60, 61, 179, 180, 181, 3600];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Read(i32),
    Charge(i32),
    Low,
    Full,
    Bars,
    Invalid,
    Pending,
    Sleep,
    Silent,
    Offline,
    Missing,
    Replay,
    Deferred,
    Activity,
    Tick,
    ToggleHidden,
    Replace,
    Clear,
    Forget,
    Pair,
    Partial,
    OldPatch,
    Echo,
    Duplicates,
    Reorder,
    Power(i32),
    EmptyAndBusy,
    FreshAndBusy,
    ReportedZero,
    CaseAlone,
    CachedSystem,
    MixedCharge,
    PlugOnly(bool),
    Foreign,
    Rotated,
    ResetLearning,
}

#[derive(Clone, Copy, Debug)]
struct Step {
    slot: usize,
    dt: i64,
    event: Event,
}

fn row(key: &str, unit: u32, at: i64, raw: i32) -> Device {
    Device {
        key: key.into(),
        name: key.into(),
        kind: "keyboard".into(),
        battery_identity: Some(format!("sim:s={unit}")),
        grace_sec: 180,
        percent: raw,
        reception: Some(Reception {
            state: "received".into(),
            bridge: None,
            samples: vec![Sample {
                name: String::new(),
                raw,
                charging: false,
                repeated: false,
                source: "sim".into(),
                at,
                step: Some(1),
                status_at: None,
                status_source: None,
            }],
        }),
        ..Device::default()
    }
}
fn replay(key: &str) -> Device {
    Device {
        key: key.into(),
        replayed: true,
        ..Default::default()
    }
}
fn cells(d: &mut Device, values: &[i32]) {
    let r = d.reception.as_mut().unwrap();
    let template = r.samples.remove(0);
    for (i, &raw) in values.iter().enumerate() {
        let name = format!("part-{i}");
        d.batteries.push(Component {
            name: name.clone(),
            percent: raw,
            online: raw >= 0,
            ..Default::default()
        });
        if (0..=100).contains(&raw) {
            r.samples.push(Sample {
                name,
                raw,
                ..template.clone()
            });
        }
    }
    d.summarize_batteries();
}

#[derive(Default)]
struct World {
    monitor: Monitor,
    units: [u32; KEYS.len()],
    elapsed: i64,
    // Independent wire observations, never copies of calibrated monitor rows.
    packets: [Option<Device>; KEYS.len()],
}

type Check = Result<(), &'static str>;
fn check(ok: bool, message: &'static str) -> Check {
    if ok { Ok(()) } else { Err(message) }
}

impl World {
    fn step(&mut self, Step { slot, dt, event }: Step) -> Check {
        use Event::*;
        self.elapsed += dt;
        let now = START + self.elapsed;
        let key = KEYS[slot];
        let feed = Feed::of(key);
        let m = &mut self.monitor;
        m.expire_sleep_holds(now);
        let ages = KEYS.map(|k| m.last.get(k).and_then(|l| l.time));
        let old = m.devices.iter().find(|d| d.key == key).cloned();
        let old_sample = m.history.last_sample(key).map(|p| (p.time, p.percent));
        let mut d = row(key, self.units[slot], now, 68);
        let mut batch = Vec::new();
        let mut patch = false;
        let mut scan = true;
        let mut send = true;
        match event {
            Read(v) | Charge(v) | Power(v) => {
                d.percent = v;
                d.charging = matches!(event, Charge(_));
                let s = &mut d.reception.as_mut().unwrap().samples[0];
                s.raw = v;
                s.charging = d.charging;
                patch = matches!(event, Power(_)) && feed == Feed::Standard;
            }
            Full => {
                d.percent = 100;
                d.full = true;
                d.full_signal = true;
                d.reception.as_mut().unwrap().samples[0].raw = 100;
            }
            Low => d.low_signal = true,
            Bars => {
                d.level = "2/3".into();
                d.reception.as_mut().unwrap().samples[0].step = Some(33);
            }
            EmptyAndBusy | FreshAndBusy => {
                batch.push(Device::deferred(key.into()));
                if event == EmptyAndBusy {
                    d.connected = false;
                    d.percent = -1;
                    d.reception = None;
                }
            }
            ReportedZero => {
                d.percent = 0;
                d.low_signal = true;
                d.reception.as_mut().unwrap().samples[0].raw = 0;
            }
            CachedSystem => {
                d.cached_property = true;
                d.connected = false;
                d.reception = None;
            }
            MixedCharge => {
                cells(&mut d, &[43, 71, 90]);
                stamp(&mut d, 0, now, true);
            }
            CaseAlone => {
                cells(&mut d, &[-1, -1, 51]);
                d.battery_summary = crate::BatterySummary::DischargingBuds;
                d.batteries[2].name = "Case".into();
                d.reception.as_mut().unwrap().samples[0].name = "Case".into();
                d.summarize_batteries();
            }
            Rotated => {
                cells(&mut d, &[67, 28, 49]);
                d.batteries.rotate_left(1);
                d.summarize_batteries();
            }
            Foreign => {
                let wrong = if feed == Feed::Standard {
                    Feed::Custom
                } else {
                    Feed::Standard
                };
                let rows = m
                    .devices
                    .iter()
                    .filter(|x| Feed::of(&x.key) == wrong)
                    .map(|x| replay(&x.key))
                    .chain(std::iter::once(d.clone()))
                    .collect();
                check(
                    m.receive(wrong, rows, now).is_empty(),
                    "another worker raised an alert",
                )?;
                scan = false;
            }
            PlugOnly(charging) => {
                if let Some(saved) = self.packets[slot].clone().filter(|p| {
                    p.batteries.is_empty()
                        && p.battery_identity == d.battery_identity
                        && old.as_ref().is_some_and(|o| {
                            o.live()
                                && o.batteries.is_empty()
                                && o.reception.as_ref().is_some_and(|r| {
                                    p.reception.as_ref().unwrap().no_new_gauge(&r.samples)
                                })
                        })
                }) {
                    d = saved;
                    stamp(&mut d, 0, now, charging);
                    patch = feed == Feed::Standard;
                } else {
                    scan = false;
                }
            }
            ResetLearning => {
                m.reset_learning(key);
                scan = false;
            }
            Pair => cells(&mut d, &[73, 12, 88]),
            Partial => cells(&mut d, &[-1, 0, 44]),
            Duplicates | Reorder => {
                batch.push(row(key, self.units[slot], now - 1, 1));
            }
            Invalid | Pending | Offline | Sleep | Silent | Replace => {
                d.percent = if event == Invalid { 255 } else { -1 };
                d.reception = None;
                d.connected = !matches!(event, Offline | Silent | Replace);
                d.asleep = event == Sleep;
                d.radio_silent = event == Silent;
                if event == Replace {
                    self.units[slot] += 1;
                    d.battery_identity = Some(format!("sim:s={}", self.units[slot]));
                }
            }
            Replay => d = replay(key),
            Deferred => d = Device::deferred(key.into()),
            Missing => send = false,
            OldPatch | Echo => {
                if let Some(saved) = self.packets[slot].clone() {
                    d = saved;
                    patch = feed == Feed::Standard;
                    d.replayed = !patch;
                    if event == OldPatch {
                        for s in &mut d.reception.as_mut().unwrap().samples {
                            s.at -= 1;
                        }
                    }
                } else {
                    scan = false;
                }
            }
            Activity | Tick | Clear | Forget | ToggleHidden => {
                scan = false;
                match event {
                    Activity => {
                        m.apply_activity(&HashSet::from([key.into()]));
                    }
                    Clear => m.clear(Some(key)),
                    Forget => {
                        m.forget(key);
                    }
                    ToggleHidden => {
                        let p = m.settings.devices.entry(key.into()).or_default();
                        p.hidden = !p.hidden;
                    }
                    _ => {}
                }
            }
        }
        let mut alerts = vec![];
        if scan {
            if send {
                if !matches!(event, OldPatch | Echo)
                    && d.reception.is_some()
                    && (!patch || old.is_some())
                {
                    self.packets[slot] = Some(d.clone());
                }
                batch.push(d);
                if event == Reorder {
                    batch.reverse();
                }
            }
            if patch {
                alerts = m.receive_power(batch, now);
            } else {
                // A targeted scan explicitly preserves unrelated rows.
                batch.extend(
                    m.devices
                        .iter()
                        .filter(|x| x.key != key && Feed::of(&x.key) == feed)
                        .map(|x| replay(&x.key)),
                );
                alerts = m.receive(feed, batch, now);
            }
        }
        for (i, k) in KEYS.iter().enumerate() {
            if i != slot {
                check(
                    ages[i] == m.last.get(*k).and_then(|l| l.time),
                    "unrelated observation time changed",
                )?;
            }
        }
        let current = m.devices.iter().find(|d| d.key == key);
        if matches!(
            event,
            Activity
                | ResetLearning
                | Foreign
                | EmptyAndBusy
                | CachedSystem
                | Replay
                | Deferred
                | Tick
                | ToggleHidden
                | Sleep
                | Silent
                | Pending
                | Offline
                | Invalid
        ) {
            check(alerts.is_empty(), "non-measurement raised a notification")?;
            check(
                ages[slot] == m.last.get(key).and_then(|l| l.time),
                "non-measurement renewed a level",
            )?;
            check(
                // Pausing may flush the most recent unsaved observation.
                m.history.last_sample(key).is_none_or(|p| {
                    Some((p.time, p.percent)) == old_sample
                        || ages[slot].is_some_and(|at| p.time <= at)
                }),
                "non-measurement added history",
            )?;
        }
        if event == Replace {
            check(
                !m.last.contains_key(key) && current.is_none_or(|d| d.percent < 0),
                "replaced unit inherited a gauge",
            )?;
        }
        if event == Missing && feed == Feed::Custom {
            check(
                current.is_none() && !m.last.contains_key(key),
                "removed rule survived a complete inventory",
            )?;
        }
        if matches!(event, Echo | OldPatch) && patch && dt > 0 {
            check(
                m.last.get(key).and_then(|l| l.time) != Some(now),
                "replayed notification advanced sample age",
            )?;
            check(alerts.is_empty(), "replayed notification fired an alert")?;
            if old.as_ref().is_some_and(|x| !x.live()) {
                check(
                    current.is_none_or(|x| !x.live()),
                    "replayed notification woke a stale gauge",
                )?;
            }
        }
        if matches!(
            event,
            Read(1..=100)
                | Charge(1..=100)
                | Full
                | Pair
                | Partial
                | Bars
                | Low
                | Duplicates
                | Reorder
                | FreshAndBusy
                | MixedCharge
                | CaseAlone
                | Rotated
        ) {
            check(
                current.is_some_and(Device::live),
                "valid scan did not recover a live gauge",
            )?;
        }
        if matches!(event, PlugOnly(_)) {
            check(
                ages[slot] == m.last.get(key).and_then(|l| l.time),
                "cable event renewed the gauge",
            )?;
        }
        if event == ReportedZero {
            check(
                current.is_some_and(|d| d.live() && d.percent == 0),
                "hardware low was masked",
            )?;
        }
        check(
            alerts.len() <= 1,
            "multiple notices for one device in one round",
        )?;
        for (subject, _) in alerts {
            check(
                current.is_some_and(|d| d.live() && m.settings.visible(d)) && subject.key == key,
                "hidden or non-live device notified",
            )?;
        }
        self.verify(now)
    }
    fn verify(&self, now: i64) -> Check {
        let m = &self.monitor;
        let mut keys = HashSet::new();
        let mut minimum = None;
        for d in &m.devices {
            check(keys.insert(&d.key), "duplicate device key")?;
            check((-1..=100).contains(&d.percent), "out-of-range percentage")?;
            if !d.connected || d.asleep {
                check(
                    !d.charging && !d.full && !d.low_signal && !d.full_signal,
                    "offline telemetry retained",
                )?;
                check(
                    !d.batteries
                        .iter()
                        .any(|c| c.reporting() || c.charging || c.muted),
                    "unavailable part reporting",
                )?;
            }
            if d.live() {
                check(
                    m.last.contains_key(&d.key),
                    "live reading has no last sample",
                )?;
            }
            for end in [d.sleep_hold_until, d.pending_until].into_iter().flatten() {
                check(
                    end > now && end <= now + SLEEP_HOLD_SEC && !d.live(),
                    "expired or live hold",
                )?;
            }
            let hidden = m.settings.devices.get(&d.key).is_some_and(|p| p.hidden);
            let eligible = d.connected
                && d.percent >= 0
                && ((!d.asleep && d.cached_at.is_none())
                    || (d.cached_at.is_some()
                        && d.sleep_hold_until.is_some_and(|until| until > now)));
            if !hidden && eligible {
                minimum = Some(minimum.map_or(d.percent, |n: i32| n.min(d.percent)));
            }
            if d.cached_at.is_some() {
                check(!d.live(), "cached device counted as live")?;
            }
        }
        check(m.minimum() == minimum, "tray minimum mismatch")?;
        Ok(())
    }
}

// No dependency on random library versions. A failing seed reproduces locally and on CI.
use Event::*;
const EVENTS: [Event; 33] = [
    Read(0),
    Read(1),
    Read(19),
    Read(72),
    Read(100),
    Charge(0),
    Charge(42),
    Charge(99),
    Low,
    Full,
    Bars,
    Invalid,
    Pending,
    Sleep,
    Silent,
    Offline,
    Missing,
    Replay,
    Deferred,
    Activity,
    Tick,
    ToggleHidden,
    Replace,
    Clear,
    Forget,
    Pair,
    Partial,
    OldPatch,
    Echo,
    Duplicates,
    Reorder,
    Power(13),
    Power(81),
];
// Burst profiles weight correlated transitions without replacing unrelated
// events. Zero preserves the original PRNG stream for archived reproductions.
const BURSTS: [&[Event]; 10] = [
    &[
        Offline,
        Deferred,
        EmptyAndBusy,
        FreshAndBusy,
        Missing,
        Pending,
    ],
    &[Silent, Sleep, Activity, Tick, Missing, Read(42)],
    &[Read(0), Charge(0), ReportedZero, Pending, Echo, Read(73)],
    &[Pair, Partial, Rotated, CaseAlone, MixedCharge, Read(67)],
    &[
        Read(51),
        PlugOnly(true),
        PlugOnly(false),
        Charge(47),
        Full,
        Deferred,
    ],
    &[Foreign, Replay, Deferred, Echo, Read(52), Power(48)],
    &[Offline, Forget, OldPatch, Echo, Replace, Read(75)],
    &[Bars, CachedSystem, Duplicates, Reorder, Read(21), OldPatch],
    &[Pending, Clear, ToggleHidden, ResetLearning, Low, Full],
    &[
        Replace,
        Read(56),
        OldPatch,
        FreshAndBusy,
        Activity,
        Deferred,
    ],
];

fn generate(seed: u64, count: usize, profile: usize) -> Vec<Step> {
    let mut state = seed;
    let mut index = |n: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as usize) % n
    };
    (0..count)
        .map(|_| {
            let slot = index(if profile == 0 { 3 } else { KEYS.len() });
            let dt = DELTAS[index(DELTAS.len())];
            let pool: &[Event] = if profile == 0 || index(3) == 0 {
                &EVENTS
            } else {
                BURSTS[profile - 1]
            };
            Step {
                slot,
                dt,
                event: pool[index(pool.len())],
            }
        })
        .collect()
}

fn run(steps: &[Step]) -> Result<(), (usize, &'static str)> {
    let mut w = World::default();
    for (i, s) in steps.iter().enumerate() {
        w.step(*s).map_err(|e| (i, e))?;
    }
    Ok(())
}

fn minimize(mut trace: Vec<Step>, error: &str) -> Vec<Step> {
    let mut size = trace.len() / 2;
    while size > 0 {
        let mut i = 0;
        while i + size <= trace.len() {
            let mut shorter = trace.clone();
            shorter.drain(i..i + size);
            if matches!(run(&shorter),Err((_,e)) if e==error) {
                trace = shorter;
            } else {
                i += 1;
            }
        }
        size /= 2;
    }
    trace
}

#[test]
fn generated_sequences() {
    fn var(name: &str, default: u64) -> u64 {
        std::env::var(name)
            .map(|v| v.parse().expect("unsigned lifecycle test setting"))
            .unwrap_or(default)
    }
    let start = var("BH_LIFECYCLE_SEED", 0);
    let count = var("BH_LIFECYCLE_RUNS", 48);
    let steps = var("BH_LIFECYCLE_STEPS", 96) as usize;
    assert!(steps > 0 && count > 0);
    let profile = var("BH_LIFECYCLE_PROFILE", 0) as usize;
    assert!(profile <= BURSTS.len());
    let mut failures = BTreeMap::new();
    for offset in 0..count {
        let seed = start.wrapping_add(offset);
        let sequence = generate(seed, steps, profile);
        if let Err((index, error)) = run(&sequence) {
            failures.entry(error).or_insert_with(|| {
                let trace = minimize(sequence[..=index].to_vec(), error);
                format!("profile={profile}, seed={seed}, step={index}, {error}; reduced sequence: {trace:?}")
            });
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.into_values().collect::<Vec<_>>().join("\n")
    );
    println!("{count} seeds starting at {start}, {steps} events each, profile {profile}");
}

// Pin minimized failures here even if the event generator changes.
#[test]
fn delayed_notifications_cannot_refresh_stale_gauges() {
    use Event::*;
    for first in [Bars, Low, Read(72), Charge(42), Full, Partial, Pair] {
        for interruption in [Deferred, Pending, Invalid, Sleep, Silent, Missing, Offline] {
            for delay in [1, 60, 180, 3600] {
                let mut world = World::default();
                for (dt, event) in [
                    (1, first),
                    (5, interruption),
                    (delay, OldPatch),
                    (1, Echo),
                    (1, Power(81)),
                ] {
                    world.step(Step { slot: 0, dt, event }).unwrap_or_else(|e| {
                        panic!("{first:?} -> {interruption:?} -> {event:?} (+{delay}): {e}")
                    });
                }
                assert!(world.monitor.devices[0].live());
                assert_eq!(
                    world.monitor.last[KEYS[0]].time,
                    Some(START + world.elapsed)
                );
            }
        }
    }
}

#[test]
fn zero_confirmation_requires_new_evidence_even_after_report_shape_change() {
    use Event::*;
    let mut w = World::default();
    for event in [Partial, Read(0), Invalid, OldPatch, Echo] {
        w.step(Step {
            slot: 0,
            dt: 3,
            event,
        })
        .unwrap();
    }
    assert_ne!(w.monitor.minimum(), Some(0));
    // Genuine low evidence in the same second should not be suppressed.
    let mut m = Monitor::default();
    let mut d = row(KEYS[0], 0, START, 0);
    assert!(m.accept(vec![d.clone()], START).is_empty());
    assert!(m.pending_gauge(KEYS[0]));
    d.low_signal = true;
    assert_eq!(m.receive_power(vec![d.clone()], START).len(), 1);
    assert_eq!(m.minimum(), Some(0));
    assert_eq!(m.last[KEYS[0]].time, Some(START));
    assert_eq!(m.history.last_sample(KEYS[0]).unwrap().percent, 0);
    assert!(m.receive_power(vec![d], START + 1).is_empty());
}

#[test]
fn forgotten_unit_cannot_be_recreated_by_a_queued_callback() {
    use Event::*;
    let mut w = World::default();
    for event in [Read(72), Offline, Offline, Forget, Invalid, Echo, OldPatch] {
        w.step(Step {
            slot: 0,
            dt: 5,
            event,
        })
        .unwrap();
    }
    assert_eq!(w.monitor.minimum(), None);
    w.step(Step {
        slot: 0,
        dt: 1,
        event: Power(81),
    })
    .unwrap();
    assert_eq!(w.monitor.minimum(), Some(81));
}

#[test]
fn removing_a_rule_closes_the_old_session_and_preserves_real_history() {
    let mut m = Monitor::default();
    let key = KEYS[2];
    for (t, raw) in [(0, 66), (360, 65)] {
        m.receive(Feed::Custom, vec![row(key, 0, START + t, raw)], START + t);
    }
    m.receive(Feed::Custom, vec![], START + 400);
    assert_eq!(m.history.last_sample(key).unwrap().time, START + 360);
    assert!(m.devices.is_empty());
    m.receive(
        Feed::Custom,
        vec![row(key, 0, START + 500, 46)],
        START + 500,
    );
    let sample = m.history.last_sample(key).unwrap();
    assert!(sample.gap && sample.time == START + 500);
}

#[test]
fn state_space_includes_all_ordered_pairs_of_transitions() {
    for first in EVENTS {
        for second in EVENTS {
            for dt in [0, 1, 61, 181] {
                for slot in [0, 2] {
                    let steps = [
                        Step {
                            slot,
                            dt: 0,
                            event: Event::Read(72),
                        },
                        Step {
                            slot,
                            dt: 5,
                            event: first,
                        },
                        Step {
                            slot,
                            dt,
                            event: second,
                        },
                    ];
                    if let Err(reason) = run(&steps) {
                        panic!("{steps:?}: {reason:?}");
                    }
                }
            }
        }
    }
    println!(
        "{} ordered scenarios across standard and personal feeds",
        EVENTS.len() * EVENTS.len() * 8
    );
}

#[test]
fn restart_and_clock_changes_never_promote_disk_cache_to_live() {
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-lifecycle-{:016x}",
        getrandom::u64().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let t = Utc::now().timestamp() - 900;
    let key = KEYS[0];
    // Windows battery notifications can have no HID identity. A physical
    // HID endpoint must instead be rediscovered by a complete inventory.
    let notification = |at, raw| Device {
        battery_identity: None,
        ..row(key, 0, at, raw)
    };
    {
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        m.accept(vec![notification(t, 44)], t);
        let mut sleeping = notification(t, -1);
        sleeping.reception = None;
        sleeping.asleep = true;
        m.accept(vec![sleeping], t + 1);
        assert!(m.expire_sleep_holds(t - 600));
        assert_eq!(m.minimum(), None);
        m.close();
    }
    let mut m = Monitor::from_dir(dir.clone()).unwrap();
    assert_eq!(m.minimum(), None);
    assert_eq!(m.devices[0].cached_at, Some(t));
    assert!(
        m.receive_power(vec![notification(t, 44)], t + 190)
            .is_empty()
    );
    assert_eq!(m.minimum(), None);
    m.receive_power(vec![notification(t + 200, 43)], t + 200);
    assert_eq!(m.minimum(), Some(43));
    m.close();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_batch_replay_cannot_leave_an_older_row_as_the_only_candidate() {
    for reverse in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        let latest = row(key, 0, START, 75);
        m.accept(vec![latest.clone()], START);
        let mut records = vec![latest, row(key, 0, START - 1, 1)];
        if reverse {
            records.reverse();
        }
        assert!(m.accept(records, START + 5).is_empty());
        assert_eq!(m.minimum(), Some(75));
        assert_eq!(m.last[key].time, Some(START));
    }
}

#[test]
fn all_component_presence_masks_and_loss_of_last_component() {
    for count in 1..=8 {
        let key = KEYS[0];
        let mut monitor = Monitor::default();
        for mask in 1..(1u16 << count) {
            let at = START + i64::from(mask);
            let mut d = row(key, 0, at, -1);
            let values: Vec<_> = (0..count)
                .map(|i| if mask & (1 << i) == 0 { -1 } else { 30 + 7 * i })
                .collect();
            cells(&mut d, &values);
            let expected = values.into_iter().filter(|v| *v >= 0).min();
            assert!(monitor.accept(vec![d.clone()], at).is_empty());
            assert_eq!(monitor.minimum(), expected, "count={count} mask={mask}");
            d.batteries.reverse();
            monitor.receive_power(vec![d], at + 1);
            assert_eq!(monitor.minimum(), expected);
            assert_eq!(monitor.last[key].time, Some(at));
        }
        let mut offline = row(key, 0, START + 3600, -1);
        cells(&mut offline, &vec![-1; count as usize]);
        offline.connected = false;
        for sec in [3600, 3603] {
            assert!(
                monitor
                    .accept(vec![offline.clone()], START + sec)
                    .is_empty()
            );
        }
        assert_eq!(monitor.minimum(), None);
        assert!(!monitor.devices[0].connected);
    }
}

#[test]
fn boot_requires_new_inventory_before_rebinding_hid_and_accepting_power() {
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-hid-lifecycle-{:016x}",
        getrandom::u64().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let t = Utc::now().timestamp() - 60;
    let hid = |unit, at, raw| Device {
        usb_id: Some((0xf00d, 0xfeed)),
        input_id: Some((0xf00d, 0xfeed)),
        ..row(KEYS[0], unit, at, raw)
    };
    let mut m = Monitor::from_dir(dir.clone()).unwrap();
    m.accept(vec![hid(1, t, 60)], t);
    m.close();
    let mut m = Monitor::from_dir(dir.clone()).unwrap();
    m.receive_power(vec![hid(1, t + 1, 59)], t + 1);
    assert_eq!(m.minimum(), None);
    m.accept(vec![hid(2, t + 2, 50)], t + 2);
    m.receive_power(vec![hid(1, t + 3, 4)], t + 3);
    assert_eq!(m.minimum(), Some(50));
    m.receive_power(vec![hid(2, t + 4, 49)], t + 4);
    assert_eq!(m.minimum(), Some(49));
    m.close();
    fs::remove_dir_all(dir).unwrap();
}

fn stamp(d: &mut Device, index: usize, status: i64, charging: bool) {
    let s = &mut d.reception.as_mut().unwrap().samples[index];
    s.status_at = Some(status);
    s.charging = charging;
    if d.batteries.is_empty() {
        d.charging = charging;
    } else {
        d.batteries[index].charging = charging;
        d.summarize_batteries();
    }
}

#[test]
fn full_scans_merge_independent_clocks_like_partial_events() {
    for patch in [false, true] {
        for stale_gauge in [false, true] {
            let mut m = Monitor::default();
            let mut first = row(KEYS[0], 0, START, 70);
            stamp(&mut first, 0, START, true);
            m.accept(vec![first], START);
            let mut next = row(
                KEYS[0],
                0,
                START + if stale_gauge { -1 } else { 1 },
                if stale_gauge { 3 } else { 69 },
            );
            stamp(
                &mut next,
                0,
                START + if stale_gauge { 1 } else { -1 },
                false,
            );
            if patch {
                m.receive_power(vec![next], START + 2);
            } else {
                m.accept(vec![next], START + 2);
            }
            let d = &m.devices[0];
            assert_eq!(
                (d.percent, d.charging),
                if stale_gauge { (70, false) } else { (69, true) }
            );
            assert_eq!(
                m.last[KEYS[0]].time,
                Some(if stale_gauge { START } else { START + 2 })
            );
        }
        let mut m = Monitor::default();
        let mut first = row(KEYS[0], 0, START, 70);
        cells(&mut first, &[70, 80]);
        m.accept(vec![first], START);
        let mut next = row(KEYS[0], 0, START + 1, 69);
        cells(&mut next, &[69, 1]);
        next.reception.as_mut().unwrap().samples[1].at = START - 2;
        if patch {
            m.receive_power(vec![next], START + 2);
        } else {
            m.accept(vec![next], START + 2);
        }
        assert_eq!(m.minimum(), Some(69));
        assert_eq!(m.devices[0].batteries[1].percent, 80);
    }
}

#[test]
fn same_batch_equal_clocks_cannot_hide_fresher_fields() {
    for (level_time, status_time) in [(0, 1), (1, 0), (1, 1)] {
        let mut old = row(KEYS[0], 0, START, 60);
        stamp(&mut old, 0, START, false);
        let mut next = row(KEYS[0], 0, START + level_time, 60 - level_time as i32);
        stamp(&mut next, 0, START + status_time, status_time > 0);
        for batch in [
            vec![old.clone(), next.clone()],
            vec![next.clone(), old.clone()],
        ] {
            let d = &normalize(batch)[0];
            assert_eq!((d.percent, d.charging), (next.percent, next.charging));
        }
    }
    let mut a = row(KEYS[0], 0, START, 70);
    cells(&mut a, &[70, 34]);
    let mut b = a.clone();
    b.reception.as_mut().unwrap().samples[1].at += 1;
    b.reception.as_mut().unwrap().samples[1].raw = 33;
    b.batteries[1].percent = 33;
    b.summarize_batteries();
    for batch in [vec![a.clone(), b.clone()], vec![b, a]] {
        assert_eq!(normalize(batch)[0].percent, 33);
    }
}

#[test]
fn delayed_inventory_cannot_reanimate_a_stale_or_forgotten_unit() {
    for forget in [false, true] {
        for offset in [-5, 0] {
            let mut m = Monitor::default();
            let key = KEYS[0];
            m.accept(vec![row(key, 0, START, 72)], START);
            for delay in [1, 4] {
                let mut down = row(key, 0, START + delay, -1);
                down.connected = false;
                down.reception = None;
                m.accept(vec![down], START + delay);
            }
            assert!(!m.devices[0].connected);
            if forget {
                assert!(m.forget(key));
            }
            let stale = row(key, 0, START + offset, if offset == 0 { 72 } else { 2 });
            assert!(m.accept(vec![stale], START + 50).is_empty());
            assert_eq!(m.minimum(), None);
            assert_eq!(m.devices.is_empty(), forget);
            m.accept(vec![row(key, 0, START + 51, 71)], START + 51);
            assert_eq!(m.minimum(), Some(71));
        }
    }
}

#[test]
fn first_zero_on_unstamped_profiles_requires_a_distinct_read() {
    for key in ["custom:no-meta", "lark:a2:sample", "sim:library"] {
        let feed = Feed::of(key);
        for confirmed in [false, true] {
            let mut m = Monitor::default();
            let d = Device {
                key: key.into(),
                library_id: Some("fixture".into()),
                percent: 0,
                low_signal: confirmed,
                ..Default::default()
            };
            let alerts = m.receive(feed, vec![d.clone()], START);
            assert_eq!(alerts.len(), usize::from(confirmed));
            assert_eq!(m.minimum(), confirmed.then_some(0));
            assert_eq!(m.history.last_sample(key).is_some(), confirmed);
            assert!(m.receive(feed, vec![d.clone()], START).is_empty());
            assert_eq!(m.minimum(), confirmed.then_some(0));
            let alerts = m.receive(feed, vec![d], START + 1);
            assert_eq!(alerts.len(), usize::from(!confirmed));
            assert_eq!(m.minimum(), Some(0));
        }
    }
}

#[test]
fn timer_expiry_reorders_sleepers_without_an_extra_read() {
    for rollback in [false, true] {
        let mut m = Monitor::default();
        let [a, b, ..] = KEYS;
        m.accept(vec![row(a, 0, START, 32), row(b, 0, START, 81)], START);
        for dt in [1, 5] {
            let mut sleeper = row(a, 0, START + dt, -1);
            sleeper.asleep = true;
            sleeper.reception = None;
            m.accept(vec![sleeper, replay(b)], START + dt);
        }
        assert!(m.devices[0].holding());
        assert_eq!(m.minimum(), Some(32));
        let rev = m.reading_revision();
        let at = if rollback { START - 100 } else { START + 61 };
        assert!(m.expire_sleep_holds(at));
        assert_eq!(m.devices[0].key, b);
        assert_eq!(m.minimum(), Some(81));
        assert_ne!(rev, m.reading_revision());
        let rev = m.reading_revision();
        assert!(!m.expire_sleep_holds(at + 1));
        assert_eq!(m.reading_revision(), rev);
        for k in [a, b] {
            assert_eq!(m.last[k].time, Some(START));
        }
    }
}

#[test]
fn larger_targeted_and_complete_inventories_keep_identical_ownership() {
    for n in [1, 8, 9, 128] {
        for (feed, prefix) in [(Feed::Custom, "custom:"), (Feed::Standard, "sim:")] {
            let mut m = Monitor::default();
            let keys = (0..n)
                .map(|i| format!("{prefix}{i:04}"))
                .collect::<Vec<_>>();
            let batch = keys.iter().rev().map(|k| row(k, 0, START, 75)).collect();
            m.receive(feed, batch, START);
            let batch = keys
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    if i % 2 == 0 {
                        replay(k)
                    } else {
                        row(k, 0, START + 1, 73)
                    }
                })
                .collect();
            m.receive(feed, batch, START + 1);
            assert_eq!(m.devices.len(), n);
            for (i, k) in keys.iter().enumerate() {
                assert_eq!(m.last[k].time, Some(START + (i % 2) as i64));
            }
            m.receive(feed, vec![row(&keys[0], 0, START + 2, 72)], START + 2);
            if feed == Feed::Custom {
                assert_eq!((m.devices.len(), m.last.len()), (1, 1));
            } else {
                assert_eq!(m.devices.len(), n);
            }
            assert_eq!(m.minimum(), Some(72));
        }
    }
}

// The event generator checks broad invariants. Here a separate two-clock
// oracle knows the exact last gauge and charging signal at every prefix.
// Deliver the same four packets in every order and on every mix of paths.
#[test]
fn independent_clocks_match_reference_for_all_delivery_permutations() {
    let reports = [(1, 4), (3, 1), (2, 3), (4, 2)];
    let key = KEYS[0];
    let mut runs = 0;
    for encoded in 0usize..256 {
        let order = [0, 2, 4, 6].map(|shift| (encoded >> shift) & 3);
        if order.iter().fold(0, |bits, n| bits | (1 << n)) != 15 {
            continue;
        }
        for paths in 0..16 {
            let mut m = Monitor::default();
            let mut first = row(key, 0, START, 78);
            stamp(&mut first, 0, START, false);
            m.accept(vec![first, row(KEYS[1], 0, START, 91)], START);
            let (mut gauge, mut status, mut last) = (0, 0, START);
            for (i, index) in order.into_iter().enumerate() {
                let (g, s) = reports[index];
                let now = START + 10 + i as i64;
                let mut d = row(key, 0, START + g, 78 - g as i32);
                stamp(&mut d, 0, START + s, s % 2 == 1);
                if g > gauge {
                    last = now;
                }
                gauge = gauge.max(g);
                status = status.max(s);
                let alerts = if paths & (1 << i) == 0 {
                    m.accept(vec![d, replay(KEYS[1])], now)
                } else {
                    m.receive_power(vec![d], now)
                };
                assert!(alerts.is_empty());
                let active = m.devices.iter().find(|x| x.key == key).unwrap();
                let sample = &active.reception.as_ref().unwrap().samples[0];
                assert_eq!(
                    (
                        sample.raw,
                        sample.at,
                        sample.status_at.unwrap_or(sample.at),
                        active.charging,
                        m.last[key].time
                    ),
                    (
                        78 - gauge as i32,
                        START + gauge,
                        START + status,
                        status % 2 == 1,
                        Some(last)
                    ),
                    "order={order:?} paths={paths:04b} step={i}"
                );
                assert_eq!(m.last[KEYS[1]].time, Some(START));
            }
            runs += 1;
        }
    }
    assert_eq!(runs, 384);
}

#[test]
fn unavailable_reports_have_no_active_telemetry_with_or_without_a_cache() {
    for key in [KEYS[0], KEYS[2]] {
        for prior in [false, true] {
            for asleep in [false, true] {
                for parts in [false, true] {
                    let mut m = Monitor::default();
                    let feed = Feed::of(key);
                    if prior {
                        m.receive(feed, vec![row(key, 0, START, 72)], START);
                    }
                    let mut d = row(key, 0, START + 1, 0);
                    if parts {
                        cells(&mut d, &[0, 100]);
                        for c in &mut d.batteries {
                            c.charging = true;
                            c.muted = true;
                            c.full_signal = true;
                            c.low_signal = true;
                            c.millivolts = 4300;
                        }
                    }
                    d.connected = asleep;
                    d.asleep = asleep;
                    d.charging = true;
                    d.low_signal = true;
                    d.full = true;
                    d.inferred_full = true;
                    d.full_signal = true;
                    d.millivolts = 4100;
                    for offset in [1, 5, 200] {
                        assert!(m.receive(feed, vec![d.clone()], START + offset).is_empty());
                        let current = &m.devices[0];
                        assert!(!current.live());
                        assert!(
                            !current.charging
                                && !current.full
                                && !current.inferred_full
                                && !current.low_signal
                                && !current.full_signal
                        );
                        assert_eq!(current.millivolts, 0);
                        assert!(current.batteries.iter().all(|c| !c.reporting()
                            && !c.charging
                            && !c.muted
                            && !c.full_signal
                            && !c.low_signal
                            && c.millivolts == 0));
                        assert_eq!(m.last.get(key).and_then(|t| t.time), prior.then_some(START));
                    }
                    m.receive(feed, vec![row(key, 0, START + 201, 71)], START + 201);
                    assert_eq!(m.minimum(), Some(71));
                }
            }
        }
    }
}

#[test]
fn undated_dormant_reports_do_not_seed_a_last_reading_before_or_after_restart() {
    for sleeping in [false, true] {
        for pct in [0, 75] {
            let dir = std::env::temp_dir().join(format!(
                "batteryhub-residue-{:016x}",
                getrandom::u64().unwrap()
            ));
            fs::create_dir(&dir).unwrap();
            let mut m = Monitor::from_dir(dir.clone()).unwrap();
            let key = KEYS[0];
            let mut unavailable = row(key, 0, START, pct);
            unavailable.connected = sleeping;
            unavailable.asleep = sleeping;
            unavailable.level = "unknown".into();
            m.accept(vec![unavailable], START);
            assert_eq!(m.devices[0].percent, -1);
            assert!(m.devices[0].level.is_empty());
            m.close();
            let m = Monitor::from_dir(dir.clone()).unwrap();
            assert!(!m.last.contains_key(key));
            assert_eq!(m.devices[0].percent, -1);
            fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn forget_blocks_late_callbacks_even_without_an_in_process_disconnect_transition() {
    for restart in [false, true] {
        for missing_clock in [false, true] {
            for passive in [false, true] {
                let dir = std::env::temp_dir().join(format!(
                    "batteryhub-retired-{:016x}",
                    getrandom::u64().unwrap()
                ));
                fs::create_dir(&dir).unwrap();
                let key = KEYS[0];
                let mut m = Monitor::from_dir(dir.clone()).unwrap();
                let reading = |time, pct| Device {
                    library_id: Some("synthetic".into()),
                    battery_identity: None,
                    ..row(key, 0, time, pct)
                };
                let mut dormant = reading(START, 67);
                dormant.connected = false;
                dormant.cached_at = Some(START);
                if missing_clock {
                    dormant.reception = None;
                }
                m.accept(vec![dormant], START);
                if restart {
                    m.close();
                    m = Monitor::from_dir(dir.clone()).unwrap();
                }
                assert!(m.forget(key));
                let deliver = |m: &mut Monitor, at, now, level| {
                    let rows = vec![reading(at, level)];
                    if passive {
                        m.receive_power(rows, now)
                    } else {
                        m.accept(rows, now)
                    }
                };
                assert!(deliver(&mut m, START, START, 67).is_empty());
                assert!(deliver(&mut m, START, START + 2, 67).is_empty());
                assert!(m.devices.is_empty(), "{restart} {missing_clock} {passive}");
                deliver(&mut m, START + 3, START + 3, 65);
                assert_eq!(m.minimum(), Some(65));
                fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}

#[test]
fn zero_confirmation_uses_the_same_route_and_same_scale() {
    for key in [KEYS[0], KEYS[2]] {
        let feed = Feed::of(key);
        for cell in [false, true] {
            for boundary in 0..5 {
                let mut m = Monitor::default();
                let frame = |time, pct| {
                    let mut d = row(key, 0, time, pct);
                    d.library_id = Some("sim:v1".into());
                    d.usb_id = Some((1, 2));
                    d.input_id = Some((1, 2));
                    if cell {
                        cells(&mut d, &[pct]);
                    }
                    d
                };
                let mut old = frame(START, if boundary < 3 { 0 } else { 10 });
                let mut next = frame(START + 5, 0);
                match boundary {
                    0 => next.library_id = Some("sim:v2".into()),
                    1 => next.usb_id = Some((1, 3)),
                    2 => next.input_id = Some((1, 4)),
                    3 => {
                        old.level = "1/5".into();
                        if cell {
                            old.batteries[0].level = "1/5".into();
                        }
                    }
                    _ => old.voltage_only = true,
                }
                m.receive(feed, vec![old], START);
                let warnings = m.receive(feed, vec![next.clone()], START + 5);
                assert!(warnings.is_empty(), "{key} {cell} {boundary}");
                assert_ne!(m.minimum(), Some(0), "{key} {cell} {boundary}");
                assert!(m.pending_gauge(key));
                next.reception.as_mut().unwrap().samples[0].at = START + 10;
                m.receive(feed, vec![next], START + 10);
                assert_eq!(m.minimum(), Some(0));
            }
        }
    }
}

#[test]
fn clock_rollback_rebases_unstamped_zeros_without_promoting_a_replay() {
    for key in [KEYS[0], KEYS[2]] {
        let feed = Feed::of(key);
        let mut m = Monitor::default();
        let mut d = row(key, 0, START, 0);
        d.reception = None;
        d.usb_id = Some((101, 102));
        for at in [START, START - 3600, START - 3600] {
            assert!(m.receive(feed, vec![d.clone()], at).is_empty());
            assert_eq!(m.minimum(), None);
        }
        m.receive(feed, vec![d], START - 3599);
        assert_eq!(m.minimum(), Some(0));
    }
}

#[test]
fn focused_inventory_cannot_refresh_unrelated_headsets_or_leak_rule_metadata() {
    let key = "hsc:1234:0100";
    let sibling = "hsc:1234:0101";
    let mut m = Monitor::default();
    let mut d = row(key, 1, START, 51);
    d.library_id = Some("private-rule".into());
    d.library_base = Some(("internal".into(), None));
    let exposed = d.external_reading();
    let mut focus = crate::FollowUp::default();
    focus.windows.insert(key.into(), None);
    focus.hid.untouched.insert(sibling.into());
    m.accept(vec![d.clone(), row(sibling, 2, START, 85)], START);
    let rows = focus.complete(vec![d, row(sibling, 2, START + 60, 3)]);
    assert!(m.accept(rows, START + 60).is_empty());
    assert_eq!(m.last[sibling].time, Some(START));
    assert_eq!(m.minimum(), Some(51));
    assert!(exposed.get("libraryBase").is_none() && exposed.get("libraryId").is_none());
}

#[test]
fn repeated_minimum_does_not_renew_last_reading_or_restart_grace() {
    for patch in [false, true] {
        for selected in 0..2 {
            let key = KEYS[0];
            let mut m = Monitor::default();
            let pair = |at: i64, sibling| {
                let mut d = row(key, 1, START, 31);
                let mut values = [sibling; 2];
                values[selected] = 31;
                cells(&mut d, &values);
                d.reception.as_mut().unwrap().samples[1 - selected].at = at;
                d
            };
            m.accept(vec![pair(START, 34)], START);
            for offset in [60, 120, 181] {
                let d = pair(START + offset, 32);
                if patch {
                    m.receive_power(vec![d], START + offset);
                } else {
                    m.accept(vec![d], START + offset);
                }
                assert_eq!(m.last[key].time, Some(START));
                assert_eq!(m.minimum(), Some(31));
                assert_eq!(
                    m.cache[0].0.get(key).map(|entry| entry.0),
                    (offset <= 180).then_some(START)
                );
            }
            m.accept(vec![pair(START + 182, 30)], START + 182);
            assert_eq!(m.last[key].time, Some(START + 182));
            assert_eq!(m.minimum(), Some(30));
        }
    }
}

#[test]
fn real_endpoint_state_beats_all_placeholders_before_and_after_normalization() {
    let key = KEYS[0];
    for (connected, asleep, level) in [
        (false, false, -1),
        (true, true, -1),
        (true, false, -1),
        (true, false, 63),
    ] {
        let mut d = row(key, 0, START, level);
        d.connected = connected;
        d.asleep = asleep;
        for marker in [
            replay(key),
            Device::deferred(key.into()),
            Device {
                replayed: true,
                ..row(key, 0, START - 5, 25)
            },
        ] {
            for batch in [
                vec![d.clone(), marker.clone()],
                vec![marker.clone(), d.clone()],
            ] {
                let normalized = normalize(batch);
                assert_eq!(normalized.len(), 1);
                assert!(!normalized[0].replayed);
                assert_eq!(normalized[0].percent, level);
                assert_eq!(normalized[0].connected, connected);
            }
        }
    }
}

#[test]
fn early_follow_up_does_not_consume_the_wrong_feed_or_publish_duplicate_devices() {
    let key = KEYS[2];
    let mut m = Monitor::default();
    m.receive(Feed::Custom, vec![row(key, 0, START, 87)], START);
    let other = row(KEYS[0], 0, START + 1, 58);
    assert!(
        m.accept(vec![row(key, 0, START + 1, 3), other], START + 1)
            .is_empty()
    );
    assert_eq!(m.devices.len(), 2);
    assert_eq!(m.last[key].time, Some(START));
    assert_eq!(m.minimum(), Some(58));
    m.receive(Feed::Custom, vec![replay(key)], START + 2);
    assert_eq!(m.status()["devices"].as_array().unwrap().len(), 2);
}

#[test]
fn cached_charge_only_updates_do_not_stitch_unplug_and_replug_eta() {
    let key = KEYS[0];
    for split in [false, true] {
        let mut m = Monitor::default();
        let read = |level, at, status, charging| {
            let mut d = row(key, 0, START + at, level);
            if split {
                cells(&mut d, &[level]);
            }
            stamp(&mut d, 0, START + status, charging);
            d
        };
        for (at, p) in [(0, 50), (300, 55), (600, 60)] {
            m.accept(vec![read(p, at, at, true)], START + at);
        }
        assert!(m.forecast(&m.devices[0], START + 600).to_full.is_some());
        for (at, on) in [(650, false), (700, true)] {
            m.receive_power(vec![read(60, 600, at, on)], START + at);
            assert_eq!(m.last[key].time, Some(START + 600));
            assert!(
                m.forecast(&m.devices[0], START + at).to_full.is_none(),
                "split={split}, at={at}"
            );
        }
        m.accept(vec![read(61, 750, 750, true)], START + 750);
        assert!(m.forecast(&m.devices[0], START + 750).to_full.is_none());
    }
}

#[test]
fn unavailable_windows_worker_expires_the_gauge_without_inventing_disconnects() {
    let mut m = Monitor::default();
    let key = KEYS[0];
    let mut wired = row("other-hid", 0, START, 45);
    wired.usb_id = Some((0x2323, 0x3434));
    let headset = row("hsc:1234:5678", 0, START, 77);
    m.accept(
        vec![row(key, 0, START, 38), wired.clone(), headset.clone()],
        START,
    );
    m.receive(Feed::Custom, vec![row(KEYS[2], 0, START, 86)], START);
    for i in [60, 121, 600] {
        let mut input = m.deferred_inventory(crate::InventorySource::Windows);
        assert_eq!(input.len(), 1);
        input.extend([wired.clone(), headset.clone()]);
        assert!(m.accept(input, START + i).is_empty());
        let d = m.devices.iter().find(|d| d.key == key).unwrap();
        assert!(d.connected && !d.asleep && !d.live());
        assert_eq!(d.cached_at, Some(START));
        assert_eq!(m.minimum(), Some(45));
        assert!(!m.needs_confirmation(Feed::Standard));
    }
    m.accept(
        vec![row(key, 0, START + 601, 37), wired, headset],
        START + 601,
    );
    assert_eq!(m.minimum(), Some(37));
}

#[test]
fn zero_corroboration_does_not_cross_source_resolution_or_missing_stamp() {
    for cell in [false, true] {
        for low in [false, true] {
            for boundary in 0..4 {
                let key = KEYS[0];
                let mut m = Monitor::default();
                let report = |t, p| {
                    let mut d = row(key, 1, t, p);
                    d.library_id = Some("sim-rule".into());
                    if cell {
                        cells(&mut d, &[p]);
                    }
                    d
                };
                let mut initial = report(START, if low { 4 } else { 0 });
                let mut next = report(START + 1, 0);
                match boundary {
                    0 => next.reception.as_mut().unwrap().samples[0].source = "fallback".into(),
                    1 => initial.reception.as_mut().unwrap().samples[0].step = Some(10),
                    2 => initial.reception = None,
                    _ => next.reception = None,
                }
                m.accept(vec![initial], START);
                let warnings = m.accept(vec![next.clone()], START + 1);
                assert!(
                    warnings.is_empty() && m.pending_gauge(key),
                    "boundary={boundary} cell={cell} low={low}"
                );
                assert_eq!(m.minimum(), None);
                if let Some(r) = &mut next.reception {
                    r.samples[0].at = START + 2;
                }
                m.accept(vec![next], START + 2);
                assert_eq!(m.minimum(), Some(0));
            }
        }
    }
}

#[test]
fn suspended_windows_worker_recovery_rejects_a_callback_from_before_deferral() {
    let key = KEYS[0];
    let mut m = Monitor::default();
    let mut old = row(key, 1, START, 57);
    old.library_id = Some("radio".into());
    m.accept(vec![old.clone()], START);
    m.accept(
        m.deferred_inventory(crate::InventorySource::Windows),
        START + 60,
    );
    old.reception.as_mut().unwrap().samples[0].status_at = Some(START + 61);
    m.receive_power(vec![old.clone()], START + 61);
    assert_eq!(m.minimum(), None);
    old.reception.as_mut().unwrap().samples[0].at = START + 62;
    m.receive_power(vec![old], START + 62);
    assert_eq!(m.minimum(), Some(57));
}

#[test]
fn idle_guarded_replays_keep_a_dated_level_without_polling_or_learning() {
    for key in [KEYS[0], KEYS[2]] {
        let feed = Feed::of(key);
        let mut m = Monitor::default();
        let packet = row(key, 1, START, 65);
        m.receive(feed, vec![packet.clone()], START);
        m.receive(feed, vec![replay(key)], START + 15);
        assert_eq!(m.minimum(), Some(65));
        let revision = m.reading_revision();
        for dt in [90, 3600, 7200] {
            let rows = match dt {
                90 => vec![replay(key)],
                3600 => vec![Device::deferred(key.into())],
                _ if feed == Feed::Standard => vec![],
                _ => vec![replay(key)],
            };
            assert!(
                m.receive_with_activity(feed, rows, START + dt, |_| HashSet::new(), |_| true)
                    .is_empty()
            );
            let d = &m.devices[0];
            assert!(d.idle_retained() && !d.live() && !d.current_battery_report());
            assert_eq!((d.percent, d.cached_at), (65, Some(START)));
            assert!(d.presentation().live());
            assert_eq!(d.presentation().percent, 65);
            assert!(d.presentation().retained_display.is_none());
            assert_eq!(m.reading_revision(), revision + 1);
            assert_eq!(m.minimum(), None);
            assert!(!m.needs_confirmation(feed));
            assert_eq!(m.history.last_sample(key).unwrap().time, START);
            assert_eq!(m.charge.study.report()["batteries"][0]["samples"], 1);
            let mut public = d.external_reading();
            m.describe_reading(d, START + dt, &mut public);
            assert_eq!(public["readingState"], "lastKnown");
            assert_eq!(public["readingReason"], "deferred");
            assert_eq!(public["lastReadingAt"], START);
            assert_eq!(public["readingAgeSeconds"], dt);
            assert!(public.get("idleGuarded").is_none());
            assert!(public.get("retainedDisplay").is_none());
        }
        assert!(m.cache[feed as usize].0.is_empty());
        if feed == Feed::Custom {
            m.receive_with_activity(feed, vec![], START + 7201, |_| HashSet::new(), |_| true);
            assert!(m.devices.is_empty() && !m.last.contains_key(key));
        } else {
            assert!(m.receive_power(vec![packet], START + 7201).is_empty());
            assert!(m.devices[0].idle_retained());
            let next = row(key, 1, START + 7202, 64);
            assert!(m.receive_power(vec![next], START + 7202).is_empty());
            assert!(!m.devices[0].idle_guarded && m.devices[0].live());
            assert!(m.devices[0].retained_display.is_none());
            assert_eq!(m.last[key].time, Some(START + 7202));
            assert_eq!(m.minimum(), Some(64));
        }
    }
}

#[test]
fn only_an_intentional_skip_can_preserve_an_existing_frame() {
    for key in [KEYS[0], KEYS[2]] {
        let feed = Feed::of(key);
        let mut m = Monitor::default();
        let mut d = row(key, 1, START, 74);
        d.detail = "last real observation".into();
        m.receive(feed, vec![d], START);
        let before = m.devices[0].clone();
        m.receive(feed, vec![Device::deferred(key.into())], START + 5);
        let skipped = &m.devices[0];
        assert_eq!(skipped.presentation(), &before);
        assert!(!skipped.live() && skipped.detail.is_empty());
        assert_eq!(skipped.cached_at, Some(START));
        let reject = |change: fn(&mut Device)| {
            let mut current = skipped.clone();
            change(&mut current);
            assert!(std::ptr::eq(&current, current.presentation()));
        };
        reject(|d| d.asleep = true);
        reject(|d| d.radio_silent = true);
        reject(|d| d.connected = false);
        reject(|d| d.no_response = true);
        reject(|d| d.input_id = Some((1, 1)));
        reject(|d| d.cached_at = None);
        reject(|d| d.percent = 60);
        reject(|d| d.retained_display = None);
        if feed == Feed::Standard {
            let mut batch = vec![Device::deferred(key.into())];
            m.devices[0].usb_id = Some((1, 1));
            m.include_detached(&mut batch, |_| crate::hid::Absence::Unavailable);
            assert!(batch[0].inventory_incomplete);
            m.devices[0].usb_id = None;
        }
        m.receive(feed, vec![Device::unavailable(key.into())], START + 6);
        m.receive(feed, vec![Device::deferred(key.into())], START + 7);
        let d = &m.devices[0];
        assert!(d.retained_display.is_none() && !d.presentation().live());
        assert_eq!(d.cached_at, Some(START));
        m.receive(feed, vec![row(key, 1, START + 8, 73)], START + 8);
        assert_eq!(m.devices[0].presentation().percent, 73);
        assert!(m.devices[0].live() && m.devices[0].retained_display.is_none());
    }
}

#[test]
fn idle_guarded_charge_signal_keeps_the_expired_gauge_and_checks_the_route() {
    for guarded in [false, true] {
        let key = KEYS[0];
        let mut m = Monitor::default();
        let mut packet = row(key, 1, START, 66);
        packet.usb_id = Some((1, 2));
        m.accept(vec![packet.clone()], START);
        m.receive_with_activity(
            Feed::Standard,
            vec![Device::deferred(key.into())],
            START + 3600,
            |_| HashSet::new(),
            if guarded { |_| true } else { |_| false },
        );
        assert!(m.cache[0].0.is_empty());
        let mut power = Device {
            charging: true,
            percent: -1,
            reception: None,
            usb_id: Some((1, 3)),
            ..packet.clone()
        };
        m.receive_power(vec![power.clone()], START + 3601);
        assert!(!m.devices[0].charging);
        power.usb_id = packet.usb_id;
        assert!(
            m.receive_power(vec![power.clone()], START + 3602)
                .is_empty()
        );
        assert!(m.receive_power(vec![power], START + 3603).is_empty());
        let d = &m.devices[0];
        assert_eq!(d.fresh_charge_only(), guarded);
        assert_eq!(d.charging, guarded);
        assert_eq!((d.percent, d.cached_at), (66, Some(START)));
        assert!(!d.live() && !d.idle_guarded);
        assert_eq!(m.minimum(), None);
        assert_eq!(m.history.last_sample(key).unwrap().time, START);
        assert_eq!(m.charge.study.report()["batteries"][0]["samples"], 1);
        assert!(m.receive_power(vec![packet], START + 3604).is_empty());
        assert_eq!(m.minimum(), None);
    }
}

#[test]
fn idle_guarded_custom_replays_retry_only_the_requested_route_twice() {
    let key = KEYS[2];
    let mut m = Monitor::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut d = row(key, 1, START, 70);
    d.usb_id = Some((1, 2));
    d.input_id = d.usb_id;
    let mut sibling = row("custom:abcd1235", 2, START, 78);
    sibling.usb_id = Some((1, 3));
    sibling.input_id = sibling.usb_id;
    m.receive(Feed::Custom, vec![d, sibling.clone()], START);
    m.queue_input_wake(key.into());
    assert_eq!(m.custom_input_wakes_at(at(0)), [(1, 2)].into());
    for (ms, marker) in [(2000, replay(key)), (7000, Device::deferred(key.into()))] {
        assert!(
            m.receive(Feed::Custom, vec![marker, replay(&sibling.key)], START + 1)
                .is_empty()
        );
        m.queue_input_wake(key.into());
        assert!(m.custom_input_wakes_at(at(ms - 1)).is_empty());
        assert_eq!(m.custom_input_wakes_at(at(ms)), [(1, 2)].into());
    }
    m.receive(
        Feed::Custom,
        vec![replay(key), replay(&sibling.key)],
        START + 8,
    );
    assert!(m.custom_input_wakes_at(at(60_000)).is_empty());
    assert!(m.custom_wakes.is_empty());
    assert_eq!(m.last[key].time, Some(START));
}

#[test]
fn idle_guarded_custom_retries_stop_on_ownership_or_link_changes() {
    let key = KEYS[2];
    for change in [
        "passive",
        "hidden",
        "removed",
        "disconnect",
        "sample",
        "disabled",
    ] {
        let mut m = Monitor::default();
        let start = Instant::now();
        let mut d = row(key, 1, START, 70);
        d.usb_id = Some((1, 2));
        d.input_id = d.usb_id;
        m.receive(Feed::Custom, vec![d.clone()], START);
        m.queue_input_wake(key.into());
        assert_eq!(m.custom_input_wakes_at(start), [(1, 2)].into());
        match change {
            "passive" => m.settings.edit(key).query_mode = crate::energy::Interaction::Passive,
            "hidden" => m.settings.edit(key).hidden = true,
            "disabled" => m.settings.adaptive_poll = false,
            "removed" => {
                m.receive(Feed::Custom, vec![], START + 1);
            }
            _ => {
                d.connected = change == "sample";
                d.reception.as_mut().unwrap().samples[0].at = START + 1;
                m.receive(Feed::Custom, vec![d], START + 1);
            }
        }
        assert!(
            m.custom_input_wakes_at(start + Duration::from_secs(2))
                .is_empty(),
            "{change}"
        );
        assert!(m.custom_wakes.is_empty(), "{change}");
    }
}

#[test]
fn idle_guarded_custom_wakes_are_coalesced_and_cancelled_by_real_reports() {
    let key = KEYS[2];
    let mut m = Monitor::default();
    let mut d = row(key, 1, START, 70);
    d.usb_id = Some((1, 2));
    d.input_id = d.usb_id;
    m.receive(Feed::Custom, vec![d.clone()], START);
    m.queue_input_wake(key.into());
    m.queue_input_wake(key.into());
    assert!(!m.needs_link_retry() && !m.take_link_wake());
    assert_eq!(m.take_custom_input_wakes(), [(1, 2)].into());
    assert!(m.take_custom_input_wakes().is_empty());
    m.queue_input_wake(key.into());
    m.settings.edit(key).query_mode = crate::energy::Interaction::Passive;
    assert!(m.take_custom_input_wakes().is_empty());
    m.settings.edit(key).query_mode = Default::default();
    m.queue_input_wake(key.into());
    d.reception.as_mut().unwrap().samples[0].at = START + 15;
    m.receive(Feed::Custom, vec![d], START + 15);
    assert!(m.take_custom_input_wakes().is_empty());
    m.queue_input_wake(key.into());
    m.receive(Feed::Custom, vec![], START + 20);
    assert!(m.take_custom_input_wakes().is_empty());
}

#[test]
fn real_unplug_overrules_a_deferred_query_in_the_same_inventory() {
    let key = KEYS[0];
    let mut m = Monitor::default();
    let mut d = row(key, 1, START, 46);
    d.usb_id = Some((0x1234, 0x3210));
    d.grace_sec = 300;
    m.accept(vec![d], START);
    for t in [1, 5] {
        let mut batch = vec![Device::deferred(key.to_owned())];
        m.include_detached(&mut batch, |_| crate::hid::Absence::Removed);
        m.accept(batch, START + t);
    }
    assert!(!m.devices[0].connected && !m.devices[0].live());
    assert_eq!(m.devices[0].cached_at, Some(START));
    assert!(!m.needs_confirmation(Feed::Standard));
    assert!(m.cache[0].0.is_empty());
}

#[test]
fn deferred_gauges_break_eta_without_inventing_an_unplug() {
    for feed in [Feed::Standard, Feed::Custom] {
        let mut m = Monitor::default();
        let key = if feed == Feed::Custom {
            KEYS[2]
        } else {
            KEYS[0]
        };
        for (offset, p) in [(0, 50), (300, 55), (600, 60)] {
            let mut d = row(key, 1, START + offset, p);
            stamp(&mut d, 0, START + offset, true);
            m.receive(feed, vec![d], START + offset);
        }
        assert!(m.forecast(&m.devices[0], START + 600).to_full.is_some());
        m.receive(feed, vec![Device::deferred(key.into())], START + 700);
        assert_eq!(m.minimum(), None);
        let mut d = row(key, 1, START + 900, 65);
        stamp(&mut d, 0, START + 900, true);
        m.receive(feed, vec![d], START + 900);
        assert!(m.forecast(&m.devices[0], START + 900).to_full.is_none());
        let summary = m.history.summary(&m.devices[0], START + 900, 1);
        assert_eq!(summary.sessions.len(), 1);
        assert!(summary.sessions[0].active && summary.sessions[0].start == START);
    }
}

#[test]
fn watch_and_desktop_agree_on_zero_across_duplicate_reconnect_and_receiver_changes() {
    for split in [false, true] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        let mut m = Monitor::default();
        let key = KEYS[0];
        for (at, id, raw, expected) in [
            (0, 1, 0, None),
            (0, 1, 0, None),
            (1, 1, 0, Some(0)),
            (2, 2, 0, None),
            (3, 2, 66, Some(66)),
            (4, 2, -1, None),
            (7, 2, -1, None),
            (8, 2, 0, None),
            (9, 2, 65, Some(65)),
        ] {
            let mut frame = row(key, id, START + at, raw);
            if split {
                cells(&mut frame, &[raw]);
            }
            if raw < 0 {
                frame.connected = false;
                frame.reception = None;
            }
            m.accept(vec![frame.clone()], START + at);
            watch.apply(std::slice::from_mut(&mut frame), START + at, &mut tracker);
            assert_eq!(
                frame.live().then_some(frame.percent),
                expected,
                "{split} at={at}"
            );
            assert_eq!(m.minimum(), expected, "desktop {split} at={at}");
        }
        watch.apply(&mut [], START + 10, &mut tracker);
        let mut d = row(key, 2, START + 11, 0);
        d.low_signal = true;
        watch.apply(std::slice::from_mut(&mut d), START + 11, &mut tracker);
        assert!(d.live() && d.percent == 0);
    }
}

#[test]
fn burst_profiles_exercise_all_three_feeds_and_report_the_first_broken_prefix() {
    assert_eq!(Feed::of(KEYS[3]), Feed::Scheduled);
    for profile in 1..=BURSTS.len() {
        for seed in 0..16 {
            let sequence = generate(seed, 128, profile);
            if let Err((index, error)) = run(&sequence) {
                panic!(
                    "profile={profile} seed={seed} {error}: {:?}",
                    minimize(sequence[..=index].to_vec(), error)
                );
            }
        }
    }
}

#[test]
fn simultaneous_real_duplicates_beat_deferrals_but_stale_replays_do_not() {
    for key in KEYS {
        for reverse in [false, true] {
            let mut m = Monitor::default();
            let feed = Feed::of(key);
            let d = row(key, 1, START, 64);
            m.receive(feed, vec![d.clone()], START);
            for dt in [0, 1] {
                let mut batch = vec![Device::deferred(key.to_string()), d.clone()];
                if reverse {
                    batch.reverse();
                }
                assert!(m.receive(feed, batch, START + dt).is_empty());
                assert_eq!(m.minimum(), (dt == 0).then_some(64));
                assert_eq!(m.last[key].time, Some(START));
                assert_eq!(m.history.last_sample(key).unwrap().time, START);
            }
        }
    }
}

#[test]
fn watch_replay_keeps_screened_components_without_republishing_startup_zero() {
    let mut watch = ScanGauges::default();
    let mut tracker = Default::default();
    for split in [false, true] {
        let mut d = row(KEYS[0], 1, START, 0);
        if split {
            cells(&mut d, &[0, 67]);
        }
        let mut raw = d.clone();
        watch.apply(std::slice::from_mut(&mut d), START, &mut tracker);
        raw.replayed = true;
        watch.apply(std::slice::from_mut(&mut raw), START + 10, &mut tracker);
        assert!(!raw.live() && raw.percent != 0);
        if split {
            assert_eq!(raw.percent, 67);
            assert_eq!(raw.batteries[0].percent, -1);
        }
        let mut next = row(KEYS[0], 1, START + 20, 0);
        if split {
            cells(&mut next, &[0, 66]);
        }
        watch.apply(std::slice::from_mut(&mut next), START + 20, &mut tracker);
        assert!(next.live() && next.percent == 0);
        watch.apply(&mut [], START + 21, &mut tracker);
    }
}

#[test]
fn same_percentage_changing_contributor_uses_its_own_measurement_time() {
    let key = KEYS[0];
    let mut m = Monitor::default();
    let mut pair = row(key, 1, START, 34);
    cells(&mut pair, &[34, 34]);
    m.accept(vec![pair.clone()], START);
    pair.reception.as_mut().unwrap().samples[0].at = START + 100;
    m.receive_power(vec![pair.clone()], START + 100);
    assert_eq!(m.last[key].time, Some(START + 100));
    stamp(&mut pair, 0, START + 110, true);
    m.receive_power(vec![pair], START + 110);
    assert!(!m.devices[0].charging && m.devices[0].batteries[0].charging);
    assert_eq!(m.last[key].time, Some(START));
    assert_eq!(m.cache[0].0[key].0, START);
}

#[test]
fn cable_only_transition_flushes_the_last_real_discharge_before_interrupting() {
    for split in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        for (at, pct, plugged) in [(0, 70, false), (360, 69, false), (370, 69, true)] {
            let mut d = row(key, 0, START + at.min(360), pct);
            if split {
                cells(&mut d, &[pct]);
            }
            stamp(&mut d, 0, START + at, plugged);
            m.accept(vec![d], START + at);
        }
        let end = m.history.last_sample(key).unwrap();
        assert_eq!(
            (end.percent, end.time, end.charging),
            (69, START + 360, false)
        );
        assert_eq!(m.last[key].time, Some(START + 360));
    }
}

#[test]
fn worker_recovery_with_one_fresh_sibling_does_not_refresh_the_older_cell() {
    for partial in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        let mut d = row(key, 1, START, 30);
        cells(&mut d, &[30, 50]);
        m.accept(vec![d.clone()], START);
        m.accept(
            m.deferred_inventory(crate::InventorySource::Windows),
            START + 60,
        );
        d.batteries[1].percent = 49;
        let b = &mut d.reception.as_mut().unwrap().samples[1];
        b.raw = 49;
        b.at = START + 70;
        if partial {
            m.receive_power(vec![d], START + 70);
        } else {
            m.accept(vec![d], START + 70);
        }
        assert_eq!(m.last[key].time, Some(START));
        assert_eq!(m.cache[0].0[key].0, START);
        assert_eq!(m.devices[0].batteries[1].percent, 49);
        assert!(m.devices[0].reception.as_ref().unwrap().repeated("part-0"));
    }
}

#[test]
fn unsuccessful_hid_scan_cannot_confirm_loss_from_previous_inventory() {
    let mut m = Monitor::default();
    let mut d = row(KEYS[0], 0, START, 42);
    d.usb_id = Some((0x2222, 0x5555));
    let other = row(KEYS[1], 0, START, 58);
    m.accept(vec![d.clone(), other.clone()], START);
    for i in [1, 60, 240] {
        let mut batch = m.deferred_inventory(crate::InventorySource::Hid);
        assert_eq!(batch.len(), 1);
        batch[0].inventory_incomplete = true;
        m.include_detached(&mut batch, |_| crate::hid::Absence::Removed);
        assert_eq!(batch.len(), 1);
        batch.push(replay(KEYS[1]));
        m.accept(batch, START + i);
        assert_eq!(m.minimum(), Some(58));
        assert!(!m.needs_confirmation(Feed::Standard));
        assert_eq!(m.last[KEYS[0]].time, Some(START));
    }
    for i in [241, 245] {
        let mut complete = vec![other.clone()];
        m.include_detached(&mut complete, |_| crate::hid::Absence::Removed);
        m.accept(complete, START + i);
    }
    assert!(
        !m.devices
            .iter()
            .find(|r| r.key == KEYS[0])
            .unwrap()
            .connected
    );
}

#[test]
fn watch_recovers_unchanged_cache_only_for_the_failed_worker() {
    use crate::InventorySource::*;
    for (source, key) in [
        (Windows, "sim:phone"),
        (Headset, "hsc:ear"),
        (Hid, "usb:pair"),
    ] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        let mut original = row(key, 1, START, 67);
        if source == Hid {
            original.usb_id = Some((1, 2));
        }
        let mut first = original.clone();
        watch.apply(std::slice::from_mut(&mut first), START, &mut tracker);
        assert!(first.live());
        for other in [Windows, Headset, Hid] {
            assert_eq!(
                watch.deferred_inventory(other).len(),
                usize::from(other == source)
            );
        }
        let mut failure = watch.deferred_inventory(source);
        watch.apply(&mut failure, START + 50, &mut tracker);
        assert!(!failure[0].live() && failure[0].poll_deferred);
        let mut cached = original.clone();
        cached.replayed = true;
        watch.apply(std::slice::from_mut(&mut cached), START + 70, &mut tracker);
        assert_eq!((cached.percent, cached.cached_at), (67, Some(START)));
        assert!(!cached.live() && !cached.poll_deferred);
        watch.apply(&mut [], START + 80, &mut tracker);
        original.replayed = true;
        watch.apply(
            std::slice::from_mut(&mut original),
            START + 90,
            &mut tracker,
        );
        assert_eq!(original.percent, -1);
    }
}

#[test]
fn watch_repeated_stamped_samples_never_renew_the_gauge_or_lose_cable_updates() {
    for split in [false, true] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        let mut packet = row(KEYS[0], 1, START, 46);
        if split {
            cells(&mut packet, &[46]);
        }
        for dt in [0, 10, 20, 30, 40, 50] {
            if dt == 30 {
                stamp(&mut packet, 0, START + dt, true);
            }
            if dt == 50 {
                packet.reception.as_mut().unwrap().samples[0].at = START + dt;
            }
            let mut d = packet.clone();
            watch.apply(std::slice::from_mut(&mut d), START + dt, &mut tracker);
            assert_eq!(d.charging, dt >= 30);
            assert_eq!(d.replayed, matches!(dt, 10 | 20 | 40));
            assert_eq!(d.cached_at, d.replayed.then_some(START));
            assert_eq!(d.percent, 46);
        }
    }
}

#[test]
fn equal_sibling_removal_cannot_transfer_its_newer_timestamp() {
    let mut d = row(KEYS[0], 1, START, 34);
    cells(&mut d, &[34, 34]);
    let mut m = Monitor::default();
    m.accept(vec![d.clone()], START);
    d.reception.as_mut().unwrap().samples[0].at = START + 100;
    m.accept(vec![d.clone()], START + 100);
    assert_eq!(m.last[KEYS[0]].time, Some(START + 100));
    d.batteries.remove(0);
    d.reception.as_mut().unwrap().samples.remove(0);
    d.summarize_batteries();
    m.accept(vec![d], START + 110);
    assert_eq!(m.last[KEYS[0]].time, Some(START));
    assert_eq!(m.cache[0].0[KEYS[0]].0, START);
}

#[test]
fn a_late_low_sibling_cannot_piggyback_on_a_fresh_recovery() {
    for partial in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        let mut packet = row(key, 1, START, 60);
        cells(&mut packet, &[60, 70]);
        m.accept(vec![packet], START);
        m.accept(vec![Device::deferred(key.into())], START + 30);
        for dt in [70, 80, 90] {
            let mut packet = row(key, 1, START + dt, 4);
            let late = dt < 90;
            cells(&mut packet, &[if late { 4 } else { 59 }, 69]);
            if late {
                packet.reception.as_mut().unwrap().samples[0].at = START - 10;
            }
            let alerts = if partial {
                m.receive_power(vec![packet], START + dt)
            } else {
                m.accept(vec![packet], START + dt)
            };
            assert!(alerts.is_empty());
            assert_eq!(m.minimum(), Some(if late { 69 } else { 59 }));
            assert_eq!(m.devices[0].batteries[0].reporting(), !late);
            assert!(m.history.last_sample(key).unwrap().percent > 4);
        }
    }
}

#[test]
fn same_second_cable_only_recovery_cannot_revive_a_deferred_low() {
    for partial in [false, true] {
        let mut m = Monitor::default();
        let mut packet = row(KEYS[0], 1, START, 4);
        stamp(&mut packet, 0, START, true);
        m.accept(vec![packet.clone()], START);
        m.accept(vec![Device::deferred(KEYS[0].into())], START);
        stamp(&mut packet, 0, START, false);
        let alerts = if partial {
            m.receive_power(vec![packet], START)
        } else {
            m.accept(vec![packet], START)
        };
        assert!(alerts.is_empty());
        assert_eq!(m.minimum(), None);
        m.accept(vec![row(KEYS[0], 1, START + 1, 4)], START + 1);
        assert_eq!(m.minimum(), Some(4));
    }
}

#[test]
fn deferred_read_breaks_unconfirmed_full_but_a_real_signal_wins() {
    for key in KEYS {
        let mut m = Monitor::default();
        let feed = Feed::of(key);
        for (dt, pct, full) in [
            (0, 80, false),
            (10, 100, false),
            (25, 100, false),
            (40, 100, false),
            (45, 100, true),
        ] {
            if dt == 40 {
                m.receive(feed, vec![Device::deferred(key.into())], START + 30);
            }
            let mut packet = row(key, 1, START + dt, pct);
            stamp(&mut packet, 0, START + dt, true);
            packet.full = full;
            packet.full_signal = full;
            m.receive(feed, vec![packet], START + dt);
            assert_eq!(
                m.devices[0].percent,
                if full { 100 } else { 80 },
                "{key} dt={dt}"
            );
        }
    }
}

#[test]
fn watch_bare_defer_does_not_erase_route_or_reactivate_a_cable_only_report() {
    for key in [KEYS[2], KEYS[3]] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        let mut packet = row(key, 1, START, 50);
        packet.usb_id = Some((1, 4));
        packet.library_id = Some("sim:binding".into());
        watch.apply(std::slice::from_mut(&mut packet), START, &mut tracker);
        let mut deferred = Device::deferred(key.into());
        watch.apply(
            std::slice::from_mut(&mut deferred),
            START + 10,
            &mut tracker,
        );
        assert_eq!((deferred.percent, deferred.cached_at), (50, Some(START)));
        assert!(!deferred.live());
        stamp(&mut packet, 0, START + 20, true);
        watch.apply(std::slice::from_mut(&mut packet), START + 20, &mut tracker);
        assert!(!packet.live());
    }
}

mod compound;
