//! Session evidence never survives a gap or restart. Persist only observations
//! from the raw gauge, never a projected percentage or a guessed full flag.
use super::{Sample, Stats};
use serde::{Deserialize, Serialize};

// A second report confirms the gauge value. Learning a charge interval also
// requires at least ten seconds per percentage point, including coarse steps.
pub(super) fn valid_step(points: i64, seconds: i64) -> bool {
    (1..=20).contains(&points) && seconds >= 10 * points
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase {
    #[default]
    Idle,
    Charging,
    Plateau,
    Settling,
    Likely,
    Confirmed,
}

#[derive(Default)]
pub(super) struct ChargeRun {
    since: i64,
    last_charging: i64,
    base: i32,
    advances: u8,
    top: Option<i64>,
    at_top: u16,
    stop: Option<i64>,
    after: u16,
    last_mv: i32,
    stable: Option<(i32, i64)>,
    pending: Option<(i32, i64)>,
}

impl Stats {
    pub(in crate::battery) fn observe_charge(
        &mut self,
        s: Sample,
        confirmed: bool,
        signal: bool,
        eligible: bool,
    ) -> Phase {
        use Phase::*;
        self.has_full_signal |= signal || confirmed;
        if confirmed {
            self.run = None;
            return Confirmed;
        }
        // A maximum rank or a voltage-derived endpoint cannot establish a
        // charge plateau. Missing, repeated and stale samples add no evidence.
        if !eligible || s.hardware_low {
            self.run = None;
            return if s.charging { Charging } else { Idle };
        }
        let cadence = self.intervals.median(5).unwrap_or(15).clamp(1, 300);
        let limit = (cadence * 4).clamp(90, 600);
        if let Some(old) = self.previous {
            if s.time == old.time && s.charging == old.charging && s.raw == old.raw {
                // A corrected status can withdraw a hardware indication or
                // identify a dedicated sensor after a provisional estimate.
                if old.phase == Confirmed
                    || (self.has_full_signal && matches!(old.phase, Settling | Likely))
                {
                    self.run = None;
                    return if s.charging { Charging } else { Idle };
                }
                return old.phase;
            }
            if self.asleep || !(1..=limit).contains(&s.time.saturating_sub(old.time)) {
                self.run = None;
            }
        }
        let plateau = self.plateau_secs();
        if s.charging {
            if self.run.as_ref().is_some_and(|r| r.stop.is_some()) {
                self.run = None;
            }
            let run = self.run.get_or_insert_with(|| ChargeRun {
                since: s.time,
                base: s.raw,
                stable: Some((s.raw, s.time)),
                ..Default::default()
            });
            run.last_charging = s.time;
            run.last_mv = s.mv;
            if s.raw == 100 {
                run.pending = None;
                run.top.get_or_insert(s.time);
                run.at_top = run.at_top.saturating_add(1);
                return Plateau;
            }
            if let Some(top) = run.top.take() {
                self.fallbacks = self.fallbacks.saturating_add(1);
                self.false_tops.push((s.time - top).clamp(1, 1800) as u16);
                run.at_top = 0;
            }
            // Count only advances backed by a second reading, excluding
            // plug transients, large discontinuities and the top code.
            if let Some((base, at)) = run.stable {
                if let Some((p, time)) = run.pending
                    && s.raw >= p
                    && time < s.time
                {
                    let step = p - base;
                    let elapsed = time.saturating_sub(at);
                    if valid_step(i64::from(step), elapsed) {
                        self.charge_steps.push(step as u16);
                        self.step_times
                            .push(elapsed.min(i64::from(u16::MAX)) as u16);
                        run.advances = run.advances.saturating_add(1);
                    } else if step > 1 {
                        // A confirmed discontinuity starts a new baseline.
                        // Earlier advances cannot corroborate this new level.
                        run.advances = 0;
                        run.since = time;
                        run.base = p;
                    }
                    run.stable = Some((p, time));
                }
                run.pending = run
                    .stable
                    .and_then(|(v, _)| (s.raw > v).then_some((s.raw, s.time)));
            }
            return Charging;
        }
        let Some(run) = self.run.as_mut() else {
            return Idle;
        };
        // Compare against this battery's noise and relative voltage scale,
        // never a fixed full-charge voltage shared by unrelated cells.
        let noise = self
            .voltage
            .charging
            .median(4)
            .or_else(|| self.voltage_changes.median(4))
            .unwrap_or(0)
            .clamp(0, 50) as i32;
        let drop_limit = (run.last_mv / 100).max(3 * noise).max(10);
        let voltage_drop = run.last_mv > 0 && s.mv > 0 && run.last_mv - s.mv > drop_limit;
        let stop = *run.stop.get_or_insert(s.time);
        let credible = !self.has_full_signal
            && s.raw == 100
            && s.candidate == 100
            && !voltage_drop
            && run.advances >= 2
            && run.base <= 95
            // The cable may have been removed immediately after the last
            // positive sample. Never count an unobserved gap as charging.
            && run.last_charging - run.since >= 300
            && run.stable.is_some_and(|(v, _)| v >= 90)
            && run.at_top >= 4
            && run.top.is_some_and(|at| run.last_charging - at >= plateau);
        if !credible {
            self.run = None;
            return Idle;
        }
        run.after = run.after.saturating_add(1);
        if run.after >= 3 && s.time - stop >= 60 {
            Likely
        } else {
            Settling
        }
    }

    pub(super) fn plateau_secs(&self) -> i64 {
        // Lengthen observation on devices that have previously backed off
        // from 100%. A time threshold alone can never confirm a full charge.
        self.false_tops
            .0
            .iter()
            .max()
            .map_or(180, |t| (i64::from(*t) + 60).clamp(180, 1860))
    }
}
