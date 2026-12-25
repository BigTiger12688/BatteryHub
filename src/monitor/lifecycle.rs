//! Deterministic event injection at the same boundary as the desktop pollers.
//! No USB, radio, process-wide clock changes or access to user data.
use super::*;
use crate::Component;
use crate::windows_devices::{Reception, Sample};

const START: i64 = 1_791_234_500;
const KEYS: [&str; 3] = ["sim:alpha", "sim:beta", "custom:abcd1234"];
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
        ) {
            check(
                current.is_some_and(Device::live),
                "valid scan did not recover a live gauge",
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
fn generate(seed: u64, count: usize) -> Vec<Step> {
    let mut state = seed;
    let mut index = |n: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as usize) % n
    };
    (0..count)
        .map(|_| Step {
            slot: index(KEYS.len()),
            dt: DELTAS[index(DELTAS.len())],
            event: EVENTS[index(EVENTS.len())],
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
    let mut failures = BTreeMap::new();
    for offset in 0..count {
        let seed = start.wrapping_add(offset);
        let sequence = generate(seed, steps);
        if let Err((index, error)) = run(&sequence) {
            failures.entry(error).or_insert_with(|| {
                let trace = minimize(sequence[..=index].to_vec(), error);
                format!("seed={seed}, step={index}, {error}; reduced sequence: {trace:?}")
            });
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.into_values().collect::<Vec<_>>().join("\n")
    );
    println!("{count} seeds starting at {start}, {steps} events each");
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
        let [a, b, _] = KEYS;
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
