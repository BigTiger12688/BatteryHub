//! Short-lived evidence for spacing optional charging reads. It never changes
//! a gauge, supplies a charge flag or extends any reading's lifetime.
use super::{Device, Duration, GaugeKind};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Cell {
    name: String,
    percent: i32,
    charging: bool,
    full: Option<bool>,
    status: String,
    muted: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct State {
    source: GaugeKind,
    step: u8,
    pair: Option<(u16, u16)>,
    route: Option<u64>,
    identity: Option<String>,
    percent: i32,
    charging: bool,
    full: Option<bool>,
    // Ignore voltage ripple and packet order, but never confuse two cells
    // just because they produced the same minimum battery percentage.
    cells: Vec<Cell>,
}

#[derive(Clone)]
pub(super) struct Run {
    state: State,
    start: i64,
    last: i64,
    samples: u8,
}

fn complete(d: &Device) -> bool {
    d.current_battery_report()
        && !d.voltage_only
        && !d.receiver_only
        && !d.low_signal
        && d.pending_until.is_none()
        && d.level.is_empty()
        && (0..=100).contains(&d.percent)
        && d.reception
            .as_ref()
            .is_none_or(|r| !r.samples.iter().any(|s| s.repeated))
        && d.batteries
            .iter()
            .all(|p| !p.online || (p.reporting() && !p.low_signal && p.level.is_empty()))
}

pub(super) fn observe(
    run: &mut Option<Run>,
    d: &Device,
    source: GaugeKind,
    step: Option<u8>,
    t: i64,
    charging: bool,
) {
    if !charging
        || !complete(d)
        || !matches!(
            source,
            GaugeKind::Unknown | GaugeKind::Percentage | GaugeKind::FuelGauge
        )
    {
        *run = None;
        return;
    }
    let mut cells: Vec<_> = d
        .batteries
        .iter()
        .filter(|p| p.reporting())
        .map(|p| Cell {
            name: p.name.clone(),
            percent: p.percent,
            charging: p.charging,
            full: p.full_signal.then_some(p.full),
            status: p.status.clone(),
            muted: p.muted,
        })
        .collect();
    cells.sort_unstable();
    let state = State {
        source,
        step: d
            .reception
            .iter()
            .flat_map(|r| &r.samples)
            .filter_map(|s| s.step)
            .chain(step)
            .max()
            .unwrap_or(1),
        pair: d.input_id,
        route: d.hid_route,
        identity: d.battery_identity.clone(),
        percent: d.percent,
        charging: d.charging,
        full: d.full_signal.then_some(d.full),
        cells,
    };
    if let Some(prev) = run
        && prev.state == state
        && (0..=90).contains(&(t - prev.last))
    {
        // An echoed packet in the same timestamp second cannot count twice.
        if t > prev.last {
            prev.samples = prev.samples.saturating_add(1);
            prev.last = t;
        }
    } else {
        *run = Some(Run {
            state,
            start: t,
            last: t,
            samples: 1,
        });
    }
}

impl Run {
    pub(super) fn gap(&self, d: &Device, now: i64, low: i32, target: i32) -> Option<Duration> {
        let span = self.last - self.start;
        if self.samples < 3
            || span < 10
            || !(0..=90).contains(&(now - self.last))
            || !complete(d)
            || d.input_id != self.state.pair
            || d.hid_route != self.state.route
            || d.battery_identity != self.state.identity
            || d.charging != self.state.charging
        {
            return None;
        }
        // Check the reported level and the effective level separately. Neither
        // a voltage correction nor a changing minimum may obscure an alert.
        // A single coarse step can cross a charge target or a warning.
        let step = i32::from(self.state.step).clamp(2, 100);
        let near = |p| {
            p <= low + step || ((1..100).contains(&target) && (1..=step).contains(&(target - p)))
        };
        if near(d.percent)
            || near(self.state.percent)
            || d.batteries.iter().any(|p| p.reporting() && near(p.percent))
            || self.state.cells.iter().any(|p| near(p.percent))
        {
            return None;
        }
        // Only a confirmed 100% plateau can yield completely to inventory.
        // Limit partial charging to 15s near full or 30s otherwise.
        let ceiling = self.state.percent == 100
            && d.percent == 100
            && self.state.cells.iter().all(|p| p.percent == 100)
            && d.batteries
                .iter()
                .all(|p| !p.reporting() || p.percent == 100);
        let nearing_full = |p| (100 - step..100).contains(&p);
        let final_steps = nearing_full(d.percent)
            || nearing_full(self.state.percent)
            || self
                .state
                .cells
                .iter()
                .any(|p| p.charging && nearing_full(p.percent))
            || d.batteries
                .iter()
                .any(|p| p.reporting() && p.charging && nearing_full(p.percent));
        let secs = if ceiling && span >= 60 {
            60
        } else if !final_steps && span >= 30 {
            30
        } else {
            15
        };
        Some(Duration::from_secs(secs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy::{DAY, Event, Meter};
    fn device(pct: i32) -> Device {
        Device {
            key: "charging-test".into(),
            charging: true,
            percent: pct,
            ..Default::default()
        }
    }
    fn gap(m: &Meter, d: &Device, t: i64) -> u64 {
        m.trace
            .charge_run
            .as_ref()
            .and_then(|v| v.gap(d, DAY + t, 20, 80))
            .map_or(0, |dt| dt.as_secs())
    }
    fn observe_at(m: &mut Meter, d: &Device, t: i64) {
        m.observe_level(d, DAY + t, true, GaugeKind::Percentage);
    }
    #[test]
    fn stable_charge_uses_distinct_samples_real_time_and_both_edges() {
        let mut m = Meter::default();
        let mut d = device(100);
        d.charging = false;
        observe_at(&mut m, &d, 0);
        d.charging = true;
        for (sec, g) in [
            (1, 0),
            (1, 0),
            (11, 0),
            (12, 15),
            (30, 15),
            (31, 30),
            (61, 60),
            (122, 60),
        ] {
            d.millivolts = 4170 + (sec % 6) as i32;
            observe_at(&mut m, &d, sec);
            assert_eq!(gap(&m, &d, sec), g);
        }
        assert_eq!(m.trace.changed, Some(DAY + 1));
        assert!(!m.trace.changing(DAY + 122));
        d.charging = false;
        observe_at(&mut m, &d, 123);
        assert_eq!(gap(&m, &d, 123), 0);
        assert_eq!(m.trace.changed, Some(DAY + 123));
        assert!(m.trace.changing(DAY + 123));
        assert!(m.days.is_empty());
    }
    #[test]
    fn partial_charge_and_user_thresholds_bound_the_gap() {
        for (pct, expected) in [
            (8, 0),
            (22, 0),
            (23, 30),
            (65, 30),
            (78, 0),
            (79, 0),
            (80, 30),
            (98, 15),
            (99, 15),
            (100, 60),
        ] {
            let mut d = device(pct);
            let mut m = Meter::default();
            for t in [0, 30, 60] {
                observe_at(&mut m, &d, t);
            }
            assert_eq!(gap(&m, &d, 60), expected, "{pct}");
            d.percent = 21;
            assert_eq!(gap(&m, &d, 61), 0);
            d.percent = 66;
            observe_at(&mut m, &d, 62);
            assert_eq!(gap(&m, &d, 62), 0);
        }
    }
    #[test]
    fn coarse_gauges_keep_the_next_alert_or_full_step_in_view() {
        for (pct, step, expected) in [
            (75, 5, 0),
            (70, 10, 0),
            (75, 1, 30),
            (95, 5, 15),
            (90, 10, 15),
            (25, 5, 0),
            (100, 5, 60),
        ] {
            let d = device(pct);
            let mut m = Meter::default();
            for t in [0, 30, 60] {
                m.observe_report(&d, DAY + t, true, (GaugeKind::Percentage, Some(step)));
            }
            assert_eq!(gap(&m, &d, 60), expected, "{pct}/{step}");
        }
    }

    #[test]
    fn every_cell_matters_and_reordering_does_not_restart_the_run() {
        let mut m = Meter::default();
        let mut d = device(56);
        d.charging = false;
        d.batteries = vec![
            crate::Component {
                name: "a".into(),
                percent: 56,
                ..Default::default()
            },
            crate::Component {
                name: "b".into(),
                percent: 70,
                charging: true,
                ..Default::default()
            },
        ];
        for t in [0, 15, 30] {
            d.batteries.reverse();
            observe_at(&mut m, &d, t);
        }
        assert_eq!(gap(&m, &d, 30), 30);
        d.batteries[0].percent = 71;
        observe_at(&mut m, &d, 31);
        assert_eq!(gap(&m, &d, 31), 0);
        for t in [40, 70] {
            observe_at(&mut m, &d, t);
        }
        assert_eq!(gap(&m, &d, 70), 30);
        d.batteries[1].status = "unknown".into();
        observe_at(&mut m, &d, 71);
        assert_eq!(gap(&m, &d, 71), 0);
    }
    #[test]
    fn stale_partial_and_changed_sources_do_not_grant_an_allowance() {
        for why in [
            "offline",
            "sleep",
            "owner",
            "full",
            "pending",
            "incomplete",
            "source",
            "error",
            "clock",
            "stale",
            "cached",
            "low",
            "status",
            "deferred",
        ] {
            let mut d = device(100);
            let mut m = Meter::default();
            for t in [0, 15, 60] {
                observe_at(&mut m, &d, t);
            }
            assert_eq!(gap(&m, &d, 60), 60);
            let mut source = GaugeKind::Percentage;
            let mut t = 61;
            match why {
                "offline" => d.connected = false,
                "sleep" => d.asleep = true,
                "owner" => d.battery_identity = Some("replacement".into()),
                "full" => {
                    d.full_signal = true;
                    d.full = true;
                }
                "pending" => d.pending_until = Some(DAY + 80),
                "incomplete" => d.inventory_incomplete = true,
                "source" => source = GaugeKind::VoltageOnly,
                "error" => m.event(Event::Failed, DAY + t),
                "clock" => t = 59,
                "stale" => t = 151,
                "cached" => d.cached_at = Some(DAY),
                "low" => d.low_signal = true,
                "status" => {
                    d.reception = Some(serde_json::from_value(serde_json::json!({
                        "state": "received",
                        "samples": [{"name":"","source":"HID","at":DAY,"raw":100,"statusAt":DAY+61}]
                    })).unwrap());
                    // The reception layer marks replays in memory only.
                    d.reception.as_mut().unwrap().samples[0].repeated = true;
                    assert!(d.status_only());
                }
                "deferred" => d.poll_deferred = true,
                _ => unreachable!(),
            }
            m.observe_level(&d, DAY + t, true, source);
            assert_eq!(gap(&m, &d, t), 0, "{why}");
        }
    }
}
